//! Usage rules: a daily screen-time budget, an app blocklist (kill-on-sight), and per-app
//! daily time limits — enforced by a background loop alongside the curfew enforcer.
//!
//! Split like `curfew`: the [`RulesEnforcer::decide`] state machine is pure (it takes the
//! process list + an injected clock and returns [`RuleAction`]s), so it is exhaustively
//! unit-testable; [`run_rules_enforcer`] is the only part that reads the clock, persists the
//! running tally, and calls the OS.
//!
//! Interaction with curfew: both enforcers may independently request lock/shutdown — that's
//! safe because those ops are idempotent. `abort_shutdown` is not idempotent in the same way,
//! because there is a single OS pending-shutdown slot and either enforcer's abort would cancel
//! the other's countdown. Curfew is therefore **authoritative**: it aborts whenever it leaves its
//! window, without checking anything. This enforcer may abort only on the falling edge of "a
//! budget shutdown is wanted", and only while curfew is inactive.
//!
//! That rule lives in [`should_abort_budget_shutdown`] and its caller — read those, not this
//! paragraph, before changing anything about aborts. An earlier version of this comment claimed
//! only curfew ever aborts; the rules-side abort landed three days later and the claim went stale
//! for a month, which is why the invariant now points at the code that enforces it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, Timelike, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{Config, Language};
use crate::control::{ControlError, RunningProcess, SystemControl, notify_child};
use crate::countdown::Countdown;
use crate::curfew::{MAX_WARN_SECS, default_warn_secs};

/// How often the enforcer re-checks (matches the curfew enforcer).
const CHECK_INTERVAL: Duration = Duration::from_secs(30);

/// Largest minute value accepted for any limit — a week, so generous per-weekday budgets fit
/// while absurd values are refused with a message rather than silently clamped.
pub const MAX_BUDGET_MINS: u32 = 7 * 24 * 60;
/// Longest any single name inside a rule may be: a blocked app, a per-app limit's key, an app
/// group's name, or a member of one.
///
/// **Counted in characters, and checked at the door.** `validate` bounded how *many* entries a list
/// could hold and every minute value in it, and bounded the length of nothing — so any of those
/// four strings could be as long as a parent could paste and it would be stored in `config.json`
/// verbatim. Parent-supplied, so this is a file that grows rather than an attack, but "the parent
/// can make the config arbitrarily large" was a property nobody chose, and the dashboard's boxes had
/// no number to restate either (`O105`).
///
/// Sixty-four is generous against the thing being named: `ApplicationFrameHost.exe`, the longest
/// executable name this codebase mentions anywhere, is twenty-four.
pub const MAX_RULE_NAME: usize = 64;

/// Largest number of entries in the blocklist / per-app limits / app groups. Bounds the config
/// file and the per-tick matching work.
pub const MAX_RULE_ENTRIES: usize = 200;

/// What to do when the daily budget is exhausted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EnforceAction {
    /// Lock the screen (re-locking each tick while over budget). The gentle default.
    #[default]
    Lock,
    /// Power off with a warning countdown, like curfew.
    Shutdown,
    /// Record only — no enforcement (soft rollout / observation).
    Warn,
}

/// Serde/`Default` value for [`Rules::enabled`] — enforcement is on unless explicitly paused.
/// A free fn (not `Default`) so a legacy `config.json` with no `enabled` field upgrades to
/// *enabled*, never silently paused.
fn default_true() -> bool {
    true
}

/// A named set of apps that share one daily time pool.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppGroup {
    /// Display/label name, also the key the running tally is stored under.
    pub name: String,
    /// Member process names (case-insensitive), e.g. `["Minecraft.exe", "RobloxPlayerBeta.exe"]`.
    #[serde(default)]
    pub apps: Vec<String>,
    /// Words that widen the group: a program under the child's account whose name contains one,
    /// or a browser page in front whose title or address does, shares the pool. As typed, so the
    /// dashboard shows them back unchanged; [`crate::words::usable`] is what is matched. See
    /// `docs/WORDS-IN-GROUPS.md`.
    #[serde(default)]
    pub words: Vec<String>,
    /// Shared daily budget for the whole group, in minutes (`0` = no limit).
    #[serde(default)]
    pub limit_mins: u32,
}

impl AppGroup {
    /// Whether this group can actually enforce anything — a limit *and* someone to apply it to.
    ///
    /// One definition, because three places need the same answer ([`Rules::has_targets`],
    /// [`Targets::from_rules`], and `today_summary`) and a comment used to be the only thing
    /// keeping them equal. It wasn't enough once already: see the note on [`Rules::has_targets`].
    pub fn has_pool(&self) -> bool {
        // `any(non-blank)`, not `!is_empty()`. A group holding only blank rows has members in the
        // `Vec` sense and none in the sense that matters, and the difference was a live kill: the
        // blank normalises to the empty string, which matches any process whose name trims away.
        // Words get the same treatment through `is_usable`, the rule `usable` keeps — so a group of
        // only unusable words has no pool, rather than one that matches everything.
        self.limit_mins > 0
            && (self.apps.iter().any(|a| !a.trim().is_empty())
                || self.words.iter().any(|w| crate::words::is_usable(w)))
    }
}

/// Persisted rule settings (a `Config` field). All defaulted so legacy configs still load.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rules {
    /// Master switch: when `false`, the whole rules enforcer is paused (no budget, blocklist, or
    /// per-app limits) — a one-toggle "free evening". Curfew is separate and still applies.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Minutes of allowed use per day (`0` = no budget). The everyday default, used for all days
    /// unless `budget_by_weekday` overrides it.
    #[serde(default)]
    pub daily_budget_mins: u32,
    /// Optional per-weekday budgets `[Mon, Tue, Wed, Thu, Fri, Sat, Sun]` (minutes; `0` = no limit
    /// that day). When `Some`, it's authoritative and `daily_budget_mins` is ignored; when `None`
    /// (the default, and how legacy configs load), every day uses `daily_budget_mins`. A `Vec`
    /// (not a fixed `[u32; 7]`) on purpose: a wrong-length array in a hand-edited config then falls
    /// back gracefully per day instead of failing to parse and bricking service startup.
    #[serde(default)]
    pub budget_by_weekday: Option<Vec<u32>>,
    /// Process names killed on sight (case-insensitive, e.g. `"game.exe"`).
    ///
    /// Blank rows are dropped on the way in ([`de_blocklist`]), so this vector only ever holds
    /// strings that could name a process.
    #[serde(default, deserialize_with = "de_blocklist")]
    pub blocklist: Vec<String>,
    /// Per-app daily minute limits, keyed by process name.
    #[serde(default)]
    pub app_limits: BTreeMap<String, u32>,
    /// App groups with a **shared** daily pool: e.g. all games share 90 min. Time accrues to the
    /// group whenever any member is running; when the pool is spent, every running member is
    /// killed on sight (like a per-app limit, but pooled across the group).
    #[serde(default)]
    pub app_groups: Vec<AppGroup>,
    /// Grace/warning countdown before the budget action fires.
    #[serde(default = "default_warn_secs")]
    pub warn_secs: u32,
    /// What to do when the daily budget is spent.
    #[serde(default)]
    pub budget_action: EnforceAction,
}

/// Drop blocklist rows that cannot name a process.
///
/// An empty row is what a text input yields before anyone types in it, and it is not nothing: it
/// normalises to the empty string, and `norm` is `trim` + `to_lowercase`, so it would match any
/// process whose name trims away — a kill-on-sight rule nobody wrote. [`Targets::from_rules`]
/// filters at the point of use, which is the guard that actually protects (a `Rules` built in code
/// never passes through serde); this keeps such a row from being *stored* at all.
///
/// Deliberately lenient rather than an error. A parent who adds a row and saves before filling it
/// in has made no mistake worth a red banner, and `validate` rejecting the payload would lose the
/// rest of their edit along with it.
fn de_blocklist<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<String>::deserialize(deserializer)?;
    Ok(raw.into_iter().filter(|b| !b.trim().is_empty()).collect())
}

impl Default for Rules {
    /// A default `Rules` is **enabled** with nothing configured. Hand-written (rather than
    /// derived) so `enabled` defaults to `true`, not `bool`'s `false`.
    ///
    /// `warn_secs` must use [`default_warn_secs`] — the same value serde applies to a config
    /// that omits the field. Hardcoding 0 here meant a *fresh install* locked the child's screen
    /// with no warning at all, while an upgraded config warned for 60s.
    fn default() -> Self {
        Self {
            enabled: true,
            daily_budget_mins: 0,
            budget_by_weekday: None,
            blocklist: Vec::new(),
            app_limits: BTreeMap::new(),
            app_groups: Vec::new(),
            warn_secs: default_warn_secs(),
            budget_action: EnforceAction::Lock,
        }
    }
}

/// What [`run_rules_enforcer`] should do with one tick, from [`Rules::tick_mode`].
///
/// Three states, because the household that has configured nothing is not the household that
/// pressed **Pause**, and treating them alike is what made a fresh install report a confident
/// zero for a day nobody measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickMode {
    /// The parent pressed **Pause**. Measure nothing and enforce nothing.
    ///
    /// Measuring through a pause would be a change to what this product promises, not a bug fix:
    /// Pause is the one control that means "stop watching him", and a parent who presses it is
    /// entitled to a gap in the record rather than a quieter kind of surveillance.
    StandDown,
    /// Enabled, but nothing is configured yet. Count screen time; take no action.
    ///
    /// The process list is not read on this path. It exists only to match blocklist entries,
    /// per-app limits and group members, and by definition there are none — so the scan
    /// `has_targets` was introduced to avoid is still avoided, while the accrual it was
    /// accidentally suppressing now happens.
    Measure,
    /// Enabled with something to enforce: the full path, process scan included.
    Enforce,
}

impl Rules {
    /// The base daily budget (minutes, before any granted extra) for `weekday`: the per-weekday
    /// override if set, else the everyday `daily_budget_mins`. One home for the day-selection
    /// rule so the enforcer, its logging, and the dashboard summary can't drift.
    pub fn base_budget_for(&self, weekday: Weekday) -> u32 {
        match &self.budget_by_weekday {
            // `.get` (not index) so a short/malformed vec falls back per day rather than panicking.
            Some(days) => days
                .get(weekday.num_days_from_monday() as usize)
                .copied()
                .unwrap_or(self.daily_budget_mins),
            None => self.daily_budget_mins,
        }
    }

    /// The most minutes any one limit gains today when these rules replace `before`: the daily
    /// limit, an app's own limit, or a group's. `0` when none gains.
    ///
    /// A limit that is switched off or removed gains the whole day. One that was off to begin with
    /// gains nothing, whatever it becomes. Limits are paired by the name the parent gave them, so
    /// a renamed one reads as removed, which errs towards saying what still closes.
    pub fn minutes_gained(&self, before: &Rules, weekday: Weekday) -> u32 {
        const WHOLE_DAY: u32 = 24 * 60;
        let gain = |was: u32, now: u32| match (was, now) {
            (0, _) => 0,
            (_, 0) => WHOLE_DAY,
            _ => now.saturating_sub(was),
        };
        let daily = gain(
            before.base_budget_for(weekday),
            self.base_budget_for(weekday),
        );
        let apps = before
            .app_limits
            .iter()
            .map(|(name, &was)| gain(was, self.app_limits.get(name).copied().unwrap_or(0)));
        let groups = before.app_groups.iter().map(|g| {
            let now = self.app_groups.iter().find(|n| n.name == g.name);
            gain(g.limit_mins, now.map_or(0, |n| n.limit_mins))
        });
        apps.chain(groups).fold(daily, u32::max)
    }

    /// Whether any day has a budget at all (used to decide if the enforcer has work to do).
    fn has_any_budget(&self) -> bool {
        match &self.budget_by_weekday {
            Some(days) => days.iter().any(|&m| m > 0),
            None => self.daily_budget_mins > 0,
        }
    }

    /// Whether anything is configured that could *actually* enforce, ignoring the pause toggle.
    ///
    /// **Derived from [`Targets::from_rules`] rather than restated.** This used to be four hand-
    /// written predicates that had to agree with it, and a comment saying they "must match
    /// exactly". They did not, twice, and neither drift was visible from either side:
    ///
    /// * A non-empty `app_limits` counted here whatever the values were, while `Targets` dropped
    ///   the zeroes — so the enforcer woke and scanned the process table every 30s with nothing to
    ///   enforce, and `doctor` reported "rules active" for rules that could never fire. Fixed by
    ///   adding a fourth predicate, which is the shape of fix that invites the next drift.
    /// * The reverse, later: a blank-named per-app limit and a group whose only member was blank
    ///   were discounted by neither side, so both reached the enforcing path and were *measured*
    ///   killing a process whose name trimmed to nothing. A blocklist of blank rows was discounted
    ///   here and not by `decide`, which is the same bug in the other direction.
    ///
    /// Asking `Targets` costs a few small allocations once per tick, against a process-table scan
    /// it decides whether to perform. That is not a trade worth a second source of truth.
    pub fn has_targets(&self) -> bool {
        self.has_any_budget() || !Targets::from_rules(self).is_empty()
    }

    /// Whether any group that can enforce has a usable word, or a blocklist entry or per-app limit
    /// is written with a `*` — the rules that reach programs by the owner snapshot
    /// [`crate::control::SystemControl::child_processes`] takes. Through `Targets`, so it cannot
    /// disagree with what `decide` matches. (The loop also takes that snapshot whenever somebody is
    /// at the machine, for [`Usage::running_secs`].)
    pub fn has_words(&self) -> bool {
        Targets::from_rules(self).has_patterns()
    }

    /// What this tick should do about these rules.
    ///
    /// Pure, and beside [`has_targets`](Self::has_targets) rather than inline in the loop, for the
    /// reason [`should_abort_budget_shutdown`] is: it is a rule the loop applies, and a rule in
    /// that loop is worth pinning without standing an enforcer up.
    ///
    /// It replaced a single `any_configured()` (`enabled && has_targets()`) that collapsed three
    /// states into two. Both false answers stood the whole tick down — and standing down does not
    /// merely skip enforcement, it skips *measurement*: every accrual site in
    /// [`run_rules_enforcer`] sits below that branch's `continue`. So a fresh install, which is
    /// `enabled` with nothing configured, counted no screen time at all, while the dashboard card,
    /// its source comment and `doctor` each told the parent it was "counting screen time" /
    /// "tracking only". Three statements of a thing that was not happening, and nothing to catch
    /// them, because a household that has set no rules also has no expected number to compare
    /// against.
    pub fn tick_mode(&self) -> TickMode {
        match (self.enabled, self.has_targets()) {
            (false, _) => TickMode::StandDown,
            (true, false) => TickMode::Measure,
            (true, true) => TickMode::Enforce,
        }
    }

    /// Validate (at config load and on POST). Fail-open like curfew: only the warning bound.
    pub fn validate(&self) -> Result<(), String> {
        if self.warn_secs > MAX_WARN_SECS {
            return Err(format!("warning seconds must be <= {MAX_WARN_SECS}"));
        }
        // Bound every minute value and collection length. The arithmetic is saturating, so these
        // aren't load-bearing for safety — they exist so nonsense is rejected at the door with a
        // message, instead of being stored and quietly clamped later. A day is 1440 minutes; the
        // cap allows generous per-weekday values without admitting absurd ones.
        if self.daily_budget_mins > MAX_BUDGET_MINS {
            return Err(format!("daily limit must be <= {MAX_BUDGET_MINS} minutes"));
        }
        if let Some(days) = &self.budget_by_weekday
            && days.iter().any(|&m| m > MAX_BUDGET_MINS)
        {
            return Err(format!(
                "each day's limit must be <= {MAX_BUDGET_MINS} minutes"
            ));
        }
        if self.app_limits.values().any(|&m| m > MAX_BUDGET_MINS)
            || self
                .app_groups
                .iter()
                .any(|g| g.limit_mins > MAX_BUDGET_MINS)
        {
            return Err(format!("app limits must be <= {MAX_BUDGET_MINS} minutes"));
        }
        if self.blocklist.len() > MAX_RULE_ENTRIES
            || self.app_limits.len() > MAX_RULE_ENTRIES
            || self.app_groups.len() > MAX_RULE_ENTRIES
        {
            return Err(format!("at most {MAX_RULE_ENTRIES} entries per list"));
        }
        // Every *name* as well as every count. One closure over all four places they live, so a
        // fifth place to put a name cannot be bounded in three of them and missed in the fourth.
        let too_long = |name: &String| name.chars().count() > MAX_RULE_NAME;
        if self.blocklist.iter().any(too_long)
            || self.app_limits.keys().any(too_long)
            || self
                .app_groups
                .iter()
                .any(|group| too_long(&group.name) || group.apps.iter().any(too_long))
        {
            return Err(format!(
                "an app or group name must be at most {MAX_RULE_NAME} characters"
            ));
        }
        // Words, refused with the rule they broke. `Targets` drops the same ones, through
        // `words::usable`, for a config that skipped this.
        for group in &self.app_groups {
            crate::words::check(&group.words)?;
        }
        // And patterns in the two lists that take one (`words::app_name`): `*` or `*ro*` would reach
        // nearly everything the child runs, so they are refused here rather than dropped quietly.
        for name in self.blocklist.iter().chain(self.app_limits.keys()) {
            crate::words::app_name(name).map_err(|problem| problem.message(name.trim()))?;
        }
        Ok(())
    }

    /// The effective budget in minutes for `today`: that day's base budget (per-weekday override
    /// or the everyday default), held under any practice gate, plus any granted extra — or `0`
    /// when the day has **no** base budget and no gate (unlimited). Returning 0 in that case —
    /// rather than `extra` — keeps the dashboard card and the enforcer in agreement: granted extra
    /// on an unlimited day must not display a phantom budget the enforcer never applies. The
    /// single home for the "budget today" value so `decide`, its logging, and the summary can't
    /// drift.
    ///
    /// `gate_cap` comes from [`crate::config::Config::gate_cap_mins`] and is passed in for the
    /// same reason `extra` is: this type does not know what a provider is, and the property that
    /// the whole integration registry can be deleted without touching this file depends on it not
    /// finding out. It is a number, and this applies it.
    ///
    /// **Two orderings matter and both are deliberate.**
    ///
    /// The cap is applied to the **base**, and `extra` is added after it. So a parent granting
    /// half an hour to a gated child gives him half an hour — the grant is *their* decision about
    /// *their* limit and a plugin must not be able to swallow it. That is also what makes "unlock
    /// the PC and give him another round" work: the round is a grant, and the gate does not eat it.
    ///
    /// And a gate binds an **unlimited** day rather than being ignored on one. A household that
    /// sets no daily limit at all still means something by installing a gate, and the alternative
    /// reading — no base, so nothing to cap — would make the feature silently do nothing for
    /// exactly the households who expressed the rule only once.
    pub fn effective_budget_mins(&self, today: NaiveDate, adj: Adjustments) -> u32 {
        let Adjustments { extra, gate_cap } = adj;
        let base = self.base_budget_for(today.weekday());
        // Saturating: release builds don't check overflow, so a large `daily_budget_mins` in a
        // hand-edited config plus a granted minute would WRAP to a near-zero budget — enforcement
        // silently inverted, with no error anywhere. Same reasoning for every accumulator below.
        match (base, gate_cap) {
            (0, None) => 0,
            (0, Some(cap)) => cap.saturating_add(extra),
            (base, None) => base.saturating_add(extra),
            (base, Some(cap)) => base.min(cap).saturating_add(extra),
        }
    }

    /// How much screen time is left, for a parent who is about to push bedtime back by `minutes`
    /// — `None` when the budget will not cut that short, `Some(0)` when it is **already spent**.
    ///
    /// The mirror of [`crate::curfew::Curfew::cuts_grant_short_in`], and it exists for the mirror
    /// of its reason. Screen time and bedtime are independent limits, so moving bedtime cannot
    /// give the child a minute of screen time they do not have: nothing on the budget path reads
    /// the curfew, and `run_rules_enforcer` locks or shuts down on its own schedule regardless of
    /// what bedtime says.
    ///
    /// That asymmetry is what made this necessary. The bonus-time buttons already warn when a
    /// grant cannot beat bedtime; the bedtime button shipped without the opposite warning, so
    /// "Later bedtime tonight" reported success while the machine locked for the budget anyway.
    /// That is the same silent broken promise the curfew note was added to stop — on the control
    /// built to answer it, which is the one a parent burned by it once will reach for next.
    ///
    /// `None` while the rules are paused or set to **Warn**, because then nothing interrupts the
    /// child and there is nothing to warn about. `remaining_mins` returns `None` for a zero
    /// budget, which is "no limit configured" rather than "no minutes left" — the distinction
    /// this codebase keeps everywhere, and inverting it here would tell every parent without a
    /// budget that their child was out of time.
    pub fn budget_cuts_extension_short(
        &self,
        today: NaiveDate,
        adj: Adjustments,
        usage: &Usage,
        minutes: u32,
    ) -> Option<u32> {
        if !self.enabled || self.budget_action == EnforceAction::Warn {
            return None;
        }
        let remaining = usage.remaining_mins(self.effective_budget_mins(today, adj))?;
        (remaining < minutes).then_some(remaining)
    }

    /// Whether these rules count today as spent, for `usage`: enforced, limited, and at or past
    /// the limit — the condition under which `decide` stops counting down and starts acting.
    ///
    /// For a question asked *before* a change is made: `api::preview_rules` answers it for the rules
    /// in force and for the ones a parent is about to save, so the dashboard can say when saving
    /// will put today over the limit rather than let the lock be the first anyone hears of it.
    /// `>=` and seconds, like the enforcer, so the two cannot disagree about the boundary.
    pub fn spent_today(&self, today: NaiveDate, adj: Adjustments, usage: &Usage) -> bool {
        let budget = self.effective_budget_mins(today, adj);
        self.enabled && budget > 0 && usage.total_secs >= u64::from(budget) * 60
    }
}

/// The running daily tally, persisted to a sidecar so a mid-day reboot doesn't reset the budget.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Usage {
    /// The local date these totals belong to; a change resets them.
    pub day: Option<NaiveDate>,
    /// Seconds of use accrued today.
    pub total_secs: u64,
    /// Per-app seconds today, only for apps that have a limit: keyed by the program's normalised
    /// file name, or for a limit written with a `*` by the pattern's key (`*roblox*`).
    pub per_app_secs: BTreeMap<String, u64>,
    /// Per-group seconds today (only for groups with a limit), keyed by group name.
    #[serde(default)]
    pub per_group_secs: BTreeMap<String, u64>,
    /// The part of `per_group_secs` charged **because of a page**: the checks where a matching page
    /// was in front and no matching program was running. So a group's program time and web time
    /// add up to its total. Keyed by group name, which comes from the config rather than the child,
    /// so the map is bounded by [`MAX_RULE_ENTRIES`].
    #[serde(default)]
    pub per_group_web_secs: BTreeMap<String, u64>,
    /// The open apps each per-app limit will close, as the last check found them, keyed as
    /// `per_app_secs` is; a limit with none open has no entry.
    ///
    /// For the dashboard alone, which reads the enforcer's view from this tally: after a parent
    /// gives more time, it says which program another limit still closes. Only the enforcer can
    /// tell which those are, from the owner snapshot and the pages it was just handed.
    ///
    /// At most [`OPEN_NAMES`] names for one limit. Left out of the file when empty, so a tally
    /// with nothing open reads as it did before this existed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub per_app_open: BTreeMap<String, Vec<String>>,
    /// The same for app groups, keyed as `per_group_secs` is.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub per_group_open: BTreeMap<String, Vec<String>>,
    /// Per-app seconds **with focus** today, for every app seen — not just limited ones.
    ///
    /// Report-only, and deliberately so: it is fed by a watcher running as the child, which makes
    /// every number here attacker-chosen. Nothing in [`RulesEnforcer::decide`] may read it. See
    /// `docs/FOREGROUND-TRACKING.md` and `foreground_time_cannot_trigger_a_per_app_limit`.
    ///
    /// `#[serde(default)]` so a tally written before this field existed still parses — otherwise
    /// `load_or_default` would swallow the error and hand the child a zeroed budget on upgrade day.
    #[serde(default)]
    pub foreground_secs: BTreeMap<String, u64>,
    /// Seconds per **browser page title** today. Report-only, like `foreground_secs`, and bounded
    /// to [`crate::foreground::MAX_PAGES`] entries because the keys are attacker-chosen strings
    /// rather than a fixed set of installed programs.
    #[serde(default)]
    pub page_secs: BTreeMap<String, u64>,
    /// What this tool refused today. Report-only, like the two fields above, and for a stronger
    /// reason: nothing in [`RulesEnforcer::decide`] may read it, because a count the child can
    /// drive must never be able to change what is enforced.
    ///
    /// It lives on the tally rather than in a log because these are child-paced and unbounded —
    /// see [`crate::refusals`] for why that rules out appending a row per occurrence.
    ///
    /// `#[serde(default)]` so a tally written before this field existed still parses. The
    /// alternative is `load_or_default` swallowing the error and handing the child a zeroed budget
    /// on upgrade day, which is the same trap `foreground_secs` documents above.
    #[serde(default)]
    pub refused: crate::refusals::Refused,
    /// This day began while the rules were paused, and no tick has measured it since.
    ///
    /// The day turns whether or not the rules are paused (see [`RulesEnforcer::stand_down`]), but
    /// a paused tick measures nothing, so a day that is paused from start to end has an empty tally
    /// that is not a measured zero. Without this mark its rollover would write `minutes_used: 0`,
    /// and the report would show a paused Saturday as a Saturday nobody used the PC — the
    /// measured-versus-absent line this codebase keeps everywhere else. The first tick that
    /// measures clears it (`accrue`), so a day paused only in the evening keeps its row.
    ///
    /// Persisted because a pause can outlast a reboot, and written only when set so a tally from
    /// any day that was measured reads exactly as it did before this existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unmeasured: bool,
    /// Seconds each of the child's programs ran today, while somebody was at the machine, keyed by
    /// normalised file name — every program, not only the limited ones.
    ///
    /// What a limit or group starts from when it first appears in the day: the parent who sees
    /// 200 minutes of Roblox and then sets a 45-minute limit means 45 minutes a day, not 45 more,
    /// and before this a new limit counted from nothing. Measured by the service from the owner
    /// snapshot, the same Windows call that tells a word whose programs are whose, so unlike the
    /// watcher's maps above it is not the child's to choose: a program's name is, but renaming a
    /// program escapes every name-based rule anyway. Bounded like `foreground_secs`, because the
    /// child can start programs with any name.
    ///
    /// `#[serde(default)]`, so a tally from before this existed still parses; that day's limits
    /// then start from nothing, as they always did.
    #[serde(default)]
    pub running_secs: BTreeMap<String, u64>,
    /// Seconds of use in each hour of the day, local time on the trusted clock: `[0]` is midnight
    /// to one. Counted from the same `delta` as [`Usage::total_secs`], so the hours add up to the
    /// day. Report-only: the Activity card's Day chart reads it, and nothing that enforces does.
    ///
    /// `#[serde(default)]`, so a tally from before this existed still parses; failing would hand
    /// the child a zeroed budget on upgrade day, the trap `foreground_secs` documents.
    #[serde(default)]
    pub hour_secs: [u64; 24],
}

/// Rule-derived, normalized enforcement targets for one tick — built once by `decide` and shared
/// by accrual and the kill checks so the two can't disagree on what's tracked.
#[derive(Default)]
pub(crate) struct Targets {
    /// Programs killed on sight by exact file name, read by [`crate::words::app_name`]: normalised,
    /// with `.exe` added where it was left off (blank and refused rows dropped).
    blocked: BTreeSet<String>,
    /// Blocklist entries written with a `*`, each closing every program of the child's and every
    /// page it meets.
    blocked_patterns: Vec<crate::words::Pattern>,
    /// What `blocked_patterns` matched this tick, set by `decide` as a group's `matched` is.
    blocked_matched: crate::words::GroupMatch,
    /// Per-app limits (minutes) by exact file name, keyed as `blocked` is (zero-limit, blank and
    /// refused names dropped). Two names for one program keep the stricter limit.
    app_limits: BTreeMap<String, u32>,
    /// Per-app limits written with a `*`, one per pattern, the stricter limit kept likewise.
    pattern_limits: Vec<PatternLimit>,
    /// App groups with a shared pool. Only groups that pass [`AppGroup::has_pool`] are included.
    groups: Vec<GroupTarget>,
}

/// A per-app limit written with a `*`: a pool like a group's, for every program of the child's and
/// every page its pattern meets, counted in `per_app_secs` under the pattern's key.
pub(crate) struct PatternLimit {
    key: String,
    /// The limit as the parent wrote it, trimmed: what the child's warning calls it. The first
    /// spelling in the rules when two spellings make one pattern.
    name: String,
    /// The one pattern, as a slice because that is what [`crate::words::match_groups`] takes.
    pattern: Vec<crate::words::Pattern>,
    limit_mins: u32,
    /// What the pattern matched this tick, set by `decide` before anything reads it.
    matched: crate::words::GroupMatch,
}

/// One app group as the tick matches it.
pub(crate) struct GroupTarget {
    name: String,
    /// Listed apps, normalized (blank rows dropped). Matched machine-wide, as they always were.
    members: BTreeSet<String>,
    /// [`crate::words::usable`] words, each meaning "containing": blank and refused ones already
    /// dropped.
    words: Vec<crate::words::Pattern>,
    limit_mins: u32,
    /// What `words` matched this tick — set by `decide` before anything reads it, and nothing
    /// matched until then. Kept on the group itself so the two cannot fall out of step.
    matched: crate::words::GroupMatch,
}

/// Normalize process names and drop the ones that cannot name a process.
///
/// `norm` is `trim` + `to_lowercase`, so a blank row becomes the empty string — and the empty
/// string is a perfectly good key, matching any process whose own name trims away. Every
/// collection that is matched against a process list goes through here, so the rule is stated
/// once instead of being remembered three times.
fn matchable(names: impl IntoIterator<Item = impl AsRef<str>>) -> BTreeSet<String> {
    names
        .into_iter()
        .map(|n| norm(n.as_ref()))
        .filter(|n| !n.is_empty())
        .collect()
}

impl Targets {
    fn from_rules(rules: &Rules) -> Self {
        use crate::words::{AppName, app_name};
        let mut blocked = BTreeSet::new();
        let mut blocked_patterns = Vec::new();
        for raw in &rules.blocklist {
            match app_name(raw) {
                Ok(Some(AppName::Exact(key))) => {
                    blocked.insert(key);
                }
                // Kept as written: a pattern twice in the list matches what it matches once.
                Ok(Some(AppName::Pattern(p))) => blocked_patterns.push(p),
                _ => {}
            }
        }
        let mut app_limits = BTreeMap::new();
        let mut pattern_limits: Vec<PatternLimit> = Vec::new();
        for (raw, &mins) in rules.app_limits.iter().filter(|(_, m)| **m > 0) {
            match app_name(raw) {
                Ok(Some(AppName::Exact(key))) => {
                    let limit = app_limits.entry(key).or_insert(mins);
                    *limit = (*limit).min(mins);
                }
                Ok(Some(AppName::Pattern(p))) => {
                    let key = p.key();
                    match pattern_limits.iter_mut().find(|l| l.key == key) {
                        Some(l) => l.limit_mins = l.limit_mins.min(mins),
                        None => pattern_limits.push(PatternLimit {
                            key,
                            name: raw.trim().to_string(),
                            pattern: vec![p],
                            limit_mins: mins,
                            matched: Default::default(),
                        }),
                    }
                }
                _ => {}
            }
        }
        let groups = rules
            .app_groups
            .iter()
            .filter(|g| g.has_pool())
            .map(|g| GroupTarget {
                name: g.name.clone(),
                members: matchable(&g.apps),
                words: crate::words::usable(&g.words)
                    .into_iter()
                    .map(crate::words::Pattern::Contains)
                    .collect(),
                limit_mins: g.limit_mins,
                matched: Default::default(),
            })
            .collect();
        Self {
            blocked,
            blocked_patterns,
            blocked_matched: Default::default(),
            app_limits,
            pattern_limits,
            groups,
        }
    }

    /// Whether anything here could match a running process. The single definition of "is this
    /// household configured", so [`Rules::has_targets`] cannot drift from what `decide` acts on.
    fn is_empty(&self) -> bool {
        self.blocked.is_empty()
            && self.blocked_patterns.is_empty()
            && self.app_limits.is_empty()
            && self.pattern_limits.is_empty()
            && self.groups.is_empty()
    }

    /// Whether anything here matches by a word or a pattern, which needs the owner snapshot.
    fn has_patterns(&self) -> bool {
        !self.blocked_patterns.is_empty()
            || !self.pattern_limits.is_empty()
            || self.groups.iter().any(|g| !g.words.is_empty())
    }
}

impl Usage {
    /// Add `delta_secs` to the total, to each tracked app running, and to each group with a
    /// member running — resetting first if the local day changed. `running` and all `targets`
    /// keys are already normalized. Pure.
    ///
    /// Each group's `matched` is what its words matched this tick. A matching program counts as a
    /// running member. With no member running, a group is charged its matched page seconds instead,
    /// never more than `delta_secs` — so a program and a page in the same tick charge once, and an
    /// inactive tick, where `delta_secs` is zero, charges nothing for either.
    pub(crate) fn accrue(
        &mut self,
        today: NaiveDate,
        delta_secs: u64,
        running: &BTreeSet<String>,
        targets: &Targets,
    ) {
        if self.day != Some(today) {
            // `read_on`'s empty day, every field at once, so a field added later cannot be carried
            // into tomorrow by being forgotten here. Two of them rely on when this runs. The day's
            // focus figures (`foreground_secs`) belong to the day that just ended, and
            // `decide_after_snapshot` has already taken the copy the rollup row is built from. And
            // the tick drains `refusals` into `refused` *after* `decide_after_snapshot` has run, so
            // a refusal counted during the rollover tick lands on the new day rather than on the
            // one whose row has already been built. At most one tick of imprecision, once a day,
            // at midnight.
            *self = std::mem::take(self).read_on(today);
        }
        // Every tick that reaches here is measuring, active or not, so the day is no longer one
        // the rules were paused for throughout. See `unmeasured`.
        self.unmeasured = false;
        self.total_secs = self.total_secs.saturating_add(delta_secs);
        for name in running {
            if targets.app_limits.contains_key(name) {
                let slot = self.per_app_secs.entry(name.clone()).or_insert(0);
                *slot = slot.saturating_add(delta_secs);
            }
        }
        // A limit written with a `*` is charged as a group is: the interval when one of the child's
        // programs it meets is running, otherwise the seconds a page it meets was in front, never
        // more than the interval.
        for limit in &targets.pattern_limits {
            let secs = if limit.matched.programs.is_empty() {
                limit.matched.page_secs.min(delta_secs)
            } else {
                delta_secs
            };
            if secs > 0 {
                let slot = self.per_app_secs.entry(limit.key.clone()).or_insert(0);
                *slot = slot.saturating_add(secs);
            }
        }
        for group in &targets.groups {
            if running.iter().any(|r| group.members.contains(r))
                || !group.matched.programs.is_empty()
            {
                let slot = self.per_group_secs.entry(group.name.clone()).or_insert(0);
                *slot = slot.saturating_add(delta_secs);
                continue;
            }
            let web = group.matched.page_secs.min(delta_secs);
            if web > 0 {
                for tally in [&mut self.per_group_secs, &mut self.per_group_web_secs] {
                    let slot = tally.entry(group.name.clone()).or_insert(0);
                    *slot = slot.saturating_add(web);
                }
            }
        }
    }

    fn load_or_default(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Load the persisted tally for read-only display of *today's* usage (the enforcer owns the
    /// live copy). When the stored tally belongs to an earlier day it's treated as empty — but
    /// stamped with `today` — so the dashboard never shows yesterday's numbers before the first
    /// tick of the new day has run.
    pub fn load_for_today(today: NaiveDate) -> Self {
        Self::load_or_default(&usage_state_path()).read_on(today)
    }

    /// Add `delta_secs` to [`Usage::running_secs`] for each of the child's programs in the owner
    /// snapshot `child`, once per name however many copies run. Nothing when nobody is at the
    /// machine (`delta_secs` is 0) or the snapshot is unknown.
    pub(crate) fn count_running(&mut self, delta_secs: u64, child: Option<&BTreeMap<u32, String>>) {
        let Some(child) = child.filter(|_| delta_secs > 0) else {
            return;
        };
        let names: BTreeMap<String, u64> = child
            .values()
            .map(|name| norm(name))
            .filter(|key| !key.is_empty())
            .map(|key| (key, delta_secs))
            .collect();
        crate::foreground::accrue_capped(
            &mut self.running_secs,
            names,
            crate::foreground::MAX_APPS,
        );
    }

    /// Add `delta_secs` to the hour of the day `hour` names, `0..=23`. An hour past 23 is dropped
    /// rather than indexed: no clock gives one, and indexing with it would panic the enforcer.
    pub(crate) fn count_hour(&mut self, hour: u32, delta_secs: u64) {
        if let Some(slot) = self.hour_secs.get_mut(hour as usize) {
            *slot = slot.saturating_add(delta_secs);
        }
    }

    /// Seconds of today's running count spent in programs `reaches` accepts, summed, and never more
    /// than the day's screen time: two of them running together are one stretch of use, and the
    /// sum cannot tell, so the day's total is the most it can honestly claim.
    fn ran(&self, reaches: impl Fn(&str) -> bool) -> u64 {
        self.running_secs
            .iter()
            .filter(|(name, _)| reaches(name))
            .fold(0u64, |sum, (_, secs)| sum.saturating_add(*secs))
            .min(self.total_secs)
    }

    /// What the per-app limit on `name` has used today: its own count when it has one, otherwise
    /// what the programs it names ran before it existed. See [`Usage::running_secs`].
    fn app_limit_secs(&self, name: &crate::words::AppName, spared: &BTreeSet<String>) -> u64 {
        use crate::words::AppName;
        match name {
            AppName::Exact(key) => self
                .per_app_secs
                .get(key)
                .copied()
                .unwrap_or_else(|| self.ran(|n| n == key)),
            AppName::Pattern(p) => self
                .per_app_secs
                .get(&p.key())
                .copied()
                .unwrap_or_else(|| self.ran(|n| crate::words::program_meets(p, n, spared))),
        }
    }

    /// What a group's shared pool has used today, by the same rule as [`Usage::app_limit_secs`].
    fn group_secs(&self, group: &GroupTarget, spared: &BTreeSet<String>) -> u64 {
        self.per_group_secs
            .get(&group.name)
            .copied()
            .unwrap_or_else(|| {
                self.ran(|n| {
                    group.members.contains(n)
                        || group
                            .words
                            .iter()
                            .any(|p| crate::words::program_meets(p, n, spared))
                })
            })
    }

    /// Start each limit and group that has no count yet today from the day's running time of the
    /// programs it reaches, so a limit set after the play is a limit on the day and not on what is
    /// left of it. Only on a day already under way; a pool that has a count keeps it, and one that
    /// starts from nothing gets no entry until something charges it.
    ///
    /// Before [`Usage::accrue`] charges this tick and before [`Usage::count_running`] adds it to
    /// the running count, so the tick is counted once. Pages are not counted back: the day's page
    /// times come from the watcher, which runs as the child, and a limit is never started from a
    /// figure the child could have made up — `foreground_time_cannot_trigger_a_per_app_limit`.
    pub(crate) fn seed_pools(
        &mut self,
        today: NaiveDate,
        targets: &Targets,
        spared: &BTreeSet<String>,
    ) {
        use crate::words::AppName;
        if self.day != Some(today) {
            return;
        }
        let exact = targets.app_limits.keys().map(|k| {
            (
                k.clone(),
                self.app_limit_secs(&AppName::Exact(k.clone()), spared),
            )
        });
        let patterns = targets.pattern_limits.iter().map(|l| {
            (
                l.key.clone(),
                self.app_limit_secs(&AppName::Pattern(l.pattern[0].clone()), spared),
            )
        });
        let apps: Vec<(String, u64)> = exact.chain(patterns).collect();
        let groups: Vec<(String, u64)> = targets
            .groups
            .iter()
            .map(|g| (g.name.clone(), self.group_secs(g, spared)))
            .collect();
        for (map, seeds) in [
            (&mut self.per_app_secs, apps),
            (&mut self.per_group_secs, groups),
        ] {
            for (key, secs) in seeds {
                if secs > 0 {
                    map.entry(key).or_insert(secs);
                }
            }
        }
    }

    /// Keep which open apps each limit will close, in place of what the last check found.
    fn keep_open(&mut self, readings: &[LimitReading]) {
        self.per_app_open.clear();
        self.per_group_open.clear();
        for r in readings {
            let Some(warned) = &r.warned else { continue };
            let (map, key) = match &r.key {
                LimitKey::App(key) | LimitKey::Pattern(key) => (&mut self.per_app_open, key),
                LimitKey::Group(name, _) => (&mut self.per_group_open, name),
            };
            let names = map.entry(key.clone()).or_default();
            names.extend(warned.closes());
            names.truncate(OPEN_NAMES);
        }
    }

    /// This tally as it reads on `today`: itself when it is today's, otherwise an empty day
    /// stamped `today`. The one rule for a new day, used both when the tally is loaded
    /// ([`Usage::load_for_today`]) and when it accrues across midnight (`accrue`), and testable
    /// without a data directory — the stamp is what the today card shows as its date, and nothing
    /// else checked it.
    fn read_on(self, today: NaiveDate) -> Self {
        if self.day == Some(today) {
            self
        } else {
            Self {
                day: Some(today),
                ..Default::default()
            }
        }
    }

    /// The figures a day's row is built from, copied out of this tally. One copy for both the
    /// rollover and today's live row, so a field added to one cannot be missing from the other.
    fn pre_rollover(&self) -> PreRollover {
        PreRollover {
            day: self.day,
            total_secs: self.total_secs,
            per_app_secs: self.per_app_secs.clone(),
            foreground_secs: self.foreground_secs.clone(),
            page_secs: self.page_secs.clone(),
            per_group_secs: self.per_group_secs.clone(),
            refused: self.refused,
            unmeasured: self.unmeasured,
            hour_secs: self.hour_secs,
        }
    }

    /// Minutes used today: seconds over sixty, rounded down, clamped rather than wrapped.
    ///
    /// The one place the tally is narrowed to a `u32`, because that has a sharp edge: `as u32` on
    /// a corrupt or absurd tally wraps to a small number, which reads as "plenty of budget left"
    /// — enforcement inverted, silently. Clamp, never truncate. `child_status`, `preview_rules`
    /// and [`Usage::remaining_mins`] each spelled it out before, and the first had no test at all.
    pub fn used_mins(&self) -> u32 {
        u32::try_from(self.total_secs / 60).unwrap_or(u32::MAX)
    }

    /// Minutes left against `budget`, or `None` when no budget applies today.
    ///
    /// The one place this subtraction happens, over [`Usage::used_mins`] so that a corrupt tally
    /// clamps to nothing left rather than wrapping round to plenty.
    ///
    /// Deliberately **not** the same arithmetic as the enforcer's countdown, which floors over
    /// *seconds* to understate (see `decide`). This one is for display; a budget of 10 with 61s
    /// used reads 9 here and 8 there, and both are right for what they do.
    pub fn remaining_mins(&self, budget: u32) -> Option<u32> {
        (budget > 0).then(|| budget.saturating_sub(self.used_mins()))
    }

    /// This tally as JSON, for [`save_tally_if_changed`] to compare and persist.
    fn to_json(&self) -> Option<String> {
        serde_json::to_string(self)
            .inspect_err(|e| tracing::warn!(error = %e, "usage tally serialize failed"))
            .ok()
    }
}

/// Path to the persisted daily-tally sidecar. One home so the enforcer (writer) and the
/// read-only "today's usage" endpoint (reader) can't disagree on the location.
pub(crate) fn usage_state_path() -> std::path::PathBuf {
    crate::config::data_paths().dir.join("usage_state.json")
}

/// Build the read-only "today's usage" summary served at `GET /api/usage/today`: minutes
/// used/remaining against today's effective budget, plus per-app usage for apps that have a
/// limit. The handler supplies the config snapshot, the loaded tally, and the enforcer
/// heartbeat. `remaining_mins` is `null` when no budget is set.
///
/// Genuinely pure, which it previously only claimed to be: it used to call
/// [`crate::heartbeat::worst_age_secs`] itself, reading two process-global atomics and the
/// system clock. The visible symptom was that none of the tests below asserted on
/// `enforcer_age_secs` — the one field they could not pin without becoming order-dependent on
/// whatever else in the test binary had touched those globals. Taking it as an argument moves
/// the "is enforcement alive" read out to the edge, where the rest of the I/O already lives.
///
/// `enforcer_age_secs`: seconds since either background loop last reached a tick, or `None` if
/// neither has ever reported — which, once the service has been up more than a tick, is itself
/// the alarm.
pub fn today_summary(
    rules: &Rules,
    today: NaiveDate,
    adj: Adjustments,
    usage: &Usage,
    enforcer_age_secs: Option<i64>,
    cert_days_left: Option<u64>,
    active_routine: Option<&str>,
) -> serde_json::Value {
    let budget = rules.effective_budget_mins(today, adj);
    let used_mins = usage.total_secs / 60;
    let remaining_mins = usage.remaining_mins(budget);
    let per_app: Vec<serde_json::Value> = rules
        // The same two conditions `Targets::from_rules` applies, because this card is a claim
        // about what is being enforced. A zero limit is off; a blank-named one can never match a
        // process, so listing either would show a parent a limit that does nothing. The group
        // filter below needs no equivalent — `has_pool` is shared with `Targets` and already
        // answers this.
        .app_limits
        .iter()
        .filter(|(_, v)| **v > 0)
        .filter_map(|(name, &lim)| {
            // Keyed as `Targets` keys it, so a limit written as `*roblox*` reads the count kept
            // under that pattern; a name `Targets` drops is no row, as a zero limit is none.
            let key = match crate::words::app_name(name) {
                Ok(Some(crate::words::AppName::Exact(key))) => key,
                Ok(Some(crate::words::AppName::Pattern(p))) => p.key(),
                _ => return None,
            };
            let used = usage.per_app_secs.get(&key).copied().unwrap_or(0) / 60;
            let row = serde_json::json!({ "name": name, "used_mins": used, "limit_mins": lim });
            Some(with_open(row, usage.per_app_open.get(&key)))
        })
        .collect();
    let groups: Vec<serde_json::Value> = rules
        .app_groups
        .iter()
        .filter(|g| g.has_pool())
        .map(|g| {
            let used = usage.per_group_secs.get(&g.name).copied().unwrap_or(0) / 60;
            let web = usage.per_group_web_secs.get(&g.name).copied().unwrap_or(0) / 60;
            let row = serde_json::json!({
                "name": g.name,
                "used_mins": used,
                "web_mins": web,
                "limit_mins": g.limit_mins,
            });
            with_open(row, usage.per_group_open.get(&g.name))
        })
        .collect();
    serde_json::json!({
        "day": usage.day.map(|d| d.to_string()),
        // Seconds since an enforcer last reached a tick. The dashboard turns a large value into
        // "enforcement may not be running" — the only signal that distinguishes a dead enforcer
        // from a quiet day, since both otherwise show zero minutes used.
        "enforcer_age_secs": enforcer_age_secs,
        // Roughly how many days the TLS certificate has left, and whether that is inside the
        // renewal window. Both, because the client must not own the threshold: `RENEW_WARN_DAYS`
        // already has three readers (this, the startup log, `doctor`) and the phone app is a
        // fourth, reading it from `tests/golden/limits.json`. Sending the verdict as well as the
        // number means the dashboard adds no fifth copy.
        //
        // **Why the dashboard needs this at all.** Nothing renews the certificate — `ensure_cert`
        // returns early whenever the files exist — so an install left alone reaches 825 days and
        // browsers then hard-fail. The only two warnings were a `tracing::warn!` in a log the
        // parent never opens and `doctor`, which needs an elevated console on the child's PC. The
        // surface that could have carried the notice is the one that breaks, and it broke without
        // ever mentioning it was going to.
        //
        // `null` when the certificate cannot be read, never a number: an unreadable cert is not a
        // fresh one, and the client renders nothing rather than a reassuring figure it invented.
        "cert_days_left": cert_days_left,
        "cert_expiring": cert_days_left.is_some_and(crate::cert::renewal_due),
        "enabled": rules.enabled,
        // Which scheduled routine put these numbers in force, or `null` when the base rules did.
        //
        // Without it the card is a budget that changes at 16:00 for no stated reason, which reads
        // as a bug in exactly the way an unexplained number always does here. Named rather than
        // merely flagged, because "a routine is active" does not tell the parent *which* one when
        // they have Homework and Weekend both scheduled.
        "active_routine": active_routine,
        "budget_mins": budget,
        "used_mins": used_mins,
        "remaining_mins": remaining_mins,
        "extra_mins": adj.extra,
        "per_app": per_app,
        "groups": groups,
        // Today's focus figures, which until now were measured every thirty seconds, written to
        // `usage_state.json`, and shown to nobody until the next day's rollup. Report-only, like
        // everywhere else they appear: the watcher runs as the child, so nothing in `decide` may
        // read them (`foreground_time_cannot_trigger_a_per_app_limit`).
        //
        // Unlike `per_app` above, this is not filtered to apps that already have a limit — the
        // question it answers is "what has he actually been doing", which is precisely about the
        // apps nobody thought to configure.
        "focused": top_by_minutes(&usage.foreground_secs, TOP_TODAY),
        "pages": top_by_minutes(&usage.page_secs, TOP_TODAY),
        // Distinguishes "he focused nothing" from "nothing was watching" — the same distinction
        // `DayRow::measured` draws for completed days, which this card had no equivalent of. An
        // empty list on its own cannot tell them apart, and rendering silence as zero is the
        // failure this codebase has already fixed twice.
        "focus_missing": usage.total_secs >= FOCUS_EVIDENCE_SECS
            && usage.foreground_secs.is_empty(),
        // What this tool refused today.
        //
        // Sent as the counts rather than as a verdict, and always sent rather than only when
        // non-zero, because the two consumers want different things: the dashboard hides the card
        // when nothing was refused, and a test needs to see the zeros to know the field is being
        // reported at all. `refused_total` rides along so the client does not add a fourth place
        // that knows how to sum these — the same argument `cert_expiring` makes beside
        // `cert_days_left`.
        //
        // Deliberately **not** framed as tampering. Every count here is a fact about what this
        // service did — it declined a clock change, declined a second day reset, re-issued a
        // cancelled shutdown — and none of them requires guessing why. That is what makes the card
        // safe to show the child as well, which is the shape the research on monitoring says
        // actually survives contact with a teenager.
        "refused": usage.refused,
        "refused_total": usage.refused.total(),
    })
}

/// A limit's row on the Today card with the open apps it will close, as `open`. Only where there
/// are some, as [`crate::api`] does with today's raises: a row with none reads as it always did,
/// and the phone app's golden files do not move.
fn with_open(mut row: Value, open: Option<&Vec<String>>) -> Value {
    if let Some(apps) = open {
        row["open"] = serde_json::json!(apps);
    }
    row
}

/// The two numbers, computed outside this module, that modify today's budget.
///
/// They are a pair because [`Rules::effective_budget_mins`] consumes them as one — the ceiling
/// applies to the base and the extra is added after it — and because both exist for the same
/// reason: this module does not know what a grant queue or an integration is, and the property
/// that either can be removed without touching `rules.rs` rests on it not finding out. Passing
/// them separately let the two orderings be mixed up at four call sites instead of one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Adjustments {
    /// Minutes granted on top of today's limit: a parent's grant, a redeemed code, a bedtime
    /// extension. The parent's own minutes, which nothing else may swallow.
    pub extra: u32,
    /// The ceiling an installed practice gate puts on today, or `None` when none applies. See
    /// [`crate::config::Config::gate_cap_mins`], the only thing that computes it.
    pub gate_cap: Option<u32>,
}

impl Adjustments {
    /// Both numbers at once, for the call sites that have them as locals.
    pub fn new(extra: u32, gate_cap: Option<u32>) -> Self {
        Self { extra, gate_cap }
    }
}

/// The per-tick clock/context injected into [`RulesEnforcer::decide`] — keeps that function
/// pure (no real clock) and exhaustively testable.
pub struct Tick {
    /// Monotonic "now" (for deadline math).
    pub now: Instant,
    /// Local calendar day (for the daily reset).
    pub today: NaiveDate,
    /// The local hour of this tick, `0..=23`, from the same trusted-clock reading as `today`: the
    /// hour [`Usage::hour_secs`] counts it into.
    pub hour: u32,
    /// How much time this tick represents (added to the usage tally).
    pub interval: Duration,
    /// Grace/warning countdown before the budget action fires.
    pub warn: Duration,
    /// Extra slack past the shutdown deadline before re-issuing (defeats `shutdown /a`).
    pub slack: Duration,
    /// What modifies today's budget: granted extra, and any practice gate's ceiling.
    pub adjustments: Adjustments,
    /// Whether an interactive user is actively using the machine this tick (session unlocked).
    /// When `false` (nobody logged in, or the screen is locked) the budget neither accrues nor
    /// enforces — so a PC left on overnight doesn't burn the day's budget, and a budget lock
    /// isn't re-issued every tick while the screen is already locked.
    pub active: bool,
    /// The helper's page visits for this tick, keyed by [`crate::words::visit_key`], already
    /// bounded by [`crate::foreground::clamp`]. Read only to match group words; never stored.
    pub web: BTreeMap<String, u64>,
    /// Every process running under the signed-in user's account, ID to name, from one snapshot —
    /// or `None` when unknown, which matches no program by a word and closes no browser for a page.
    /// Asked only when a group has words.
    pub child_processes: Option<BTreeMap<u32, String>>,
    /// The check programs configured on the Integrations card, normalised. They run under the
    /// child's account too, and no word may close one mid-check.
    pub check_programs: BTreeSet<String>,
    /// The daily budget the schedule will put in force at each of the next minutes, as
    /// `(minutes_from_now, budget_mins)`, from [`budgets_ahead`]. Read only to count down to a
    /// routine that will start below what today has already used, so the lock it brings is not the
    /// first the child hears of it; empty when no minute is left before midnight.
    pub coming_budgets: Vec<(u32, u32)>,
    /// Minutes until bedtime ends the PC's time, from
    /// [`crate::curfew::Curfew::mins_until_bedtime`]: `Some(0)` while the curfew window is open,
    /// `Some(m)` when it opens within [`crate::countdown::LOOKAHEAD_MINS`], `None` when it is
    /// further off or curfew is off. Read only so a limit's warning gives way to bedtime: it is not
    /// given when bedtime ends the PC's time at or before the limit does. The limit's countdown
    /// still runs, so a warning skipped for bedtime is not given later.
    pub bedtime_in: Option<u32>,
}

/// An action the enforcer decided on for this tick.
///
/// There is deliberately **no `Abort` variant**: cancelling a pending shutdown is a falling-edge
/// decision about the whole episode, not something a single tick can decide from its own actions.
/// It lives in [`maybe_abort_budget_shutdown`], which is also where the coordination with curfew
/// over the single OS pending-shutdown slot is enforced. Don't add one here.
/// Why an app was stopped — carried into both the notice the child reads and the line the
/// parent's usage history keeps.
///
/// Three variants rather than one "stopped" flag because the three are not the same event to
/// either audience. "Blocked" is a standing rule the child can plan around; "used its 40 minutes"
/// is a budget they spent and could ask to extend; "Games has used its pool" names a limit that
/// lives on a *group*, so the app they were in is not where the setting is. A parent debugging
/// "why did this close?" needs to be sent to the right control, and a single tag sends them to
/// guess between three.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    /// On the blocklist — killed on sight, with no time involved.
    Blocked,
    /// Over its own per-app daily limit.
    AppLimit { limit_mins: u32 },
    /// A member of a group whose shared pool is spent. Carries the group, because the limit that
    /// fired is not on this app and the parent will otherwise look for it there.
    GroupPool { group: String, limit_mins: u32 },
}

impl StopReason {
    /// The stable tag written to the usage log. Deliberately not `Debug`: a log a parent's
    /// dashboard renders, and a future client may parse, must not change shape because someone
    /// renamed a variant.
    pub fn tag(&self) -> &'static str {
        match self {
            Self::Blocked => "blocklist",
            Self::AppLimit { .. } => "app_limit",
            Self::GroupPool { .. } => "group_pool",
        }
    }

    /// The limit that fired, in minutes — `None` for the blocklist, which has no time in it.
    /// `None` rather than `0`, for the reason this codebase applies everywhere: a zero limit is a
    /// real and different thing (an app switched off), and rendering "absent" as "0" is the
    /// failure `focus_missing` and `DayRow::measured` already exist to prevent.
    pub fn limit_mins(&self) -> Option<u32> {
        match self {
            Self::Blocked => None,
            Self::AppLimit { limit_mins } | Self::GroupPool { limit_mins, .. } => Some(*limit_mins),
        }
    }

    /// The group whose pool was spent, when that is what happened.
    pub fn group(&self) -> Option<&str> {
        match self {
            Self::GroupPool { group, .. } => Some(group),
            _ => None,
        }
    }
}

/// The limit a [`RuleAction::LimitWarning`] counts down for: what the child is told is running
/// out, and which of their open apps will close when it does.
///
/// Three variants rather than [`StopReason`] because the warning has to say something the closing
/// notice does not: a `*` limit or a group closes several apps at once, and the child is told
/// which. The history row still uses [`StopReason`]'s tags ([`WarnedLimit::tag`]), so a warning and
/// the closing that follows it read as the same limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarnedLimit {
    /// An app's own limit, naming the app as its process calls itself.
    App { app: String, limit_mins: u32 },
    /// A `*` limit, by its text as the parent wrote it, and the open apps it will close.
    Pattern {
        name: String,
        limit_mins: u32,
        closes: Vec<String>,
    },
    /// A group's pool, by the group's name, and the open apps it will close.
    Group {
        name: String,
        limit_mins: u32,
        closes: Vec<String>,
    },
}

impl WarnedLimit {
    /// What the child is told is running out.
    pub fn name(&self) -> &str {
        match self {
            Self::App { app, .. } => app,
            Self::Pattern { name, .. } | Self::Group { name, .. } => name,
        }
    }

    /// The open apps that close when it runs out. An app's own limit closes that app.
    pub fn closes(&self) -> Vec<String> {
        match self {
            Self::App { app, .. } => vec![app.clone()],
            Self::Pattern { closes, .. } | Self::Group { closes, .. } => closes.clone(),
        }
    }

    /// The limit, in minutes.
    pub fn limit_mins(&self) -> u32 {
        match self {
            Self::App { limit_mins, .. }
            | Self::Pattern { limit_mins, .. }
            | Self::Group { limit_mins, .. } => *limit_mins,
        }
    }

    /// The tag the closing notice's history row uses for the same limit ([`StopReason::tag`]).
    pub fn tag(&self) -> &'static str {
        match self {
            Self::App { .. } | Self::Pattern { .. } => "app_limit",
            Self::Group { .. } => "group_pool",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RuleAction {
    /// Terminate this PID (blocklisted, or an app over its per-app limit).
    Kill(u32),
    /// Tell the child that a rule closed `app`, and record it for the parent. Emitted **once per
    /// app per day**, on the first tick that kills it.
    ///
    /// # Why this exists
    ///
    /// The budget path is warned three times (15/5/1), given a grace period, and handed the
    /// address to ask at. The blocklist, the per-app limits and the group pools had none of it:
    /// `Kill(pid)` went out on the next 30-second tick and nothing else happened — no notice, and
    /// no line in the usage log either. Three costs, all quiet. The child reads a vanished window
    /// as a crash rather than as a rule. Unsaved work dies with none of the grace the budget path
    /// gives. And the parent cannot answer "did my Roblox limit actually fire?" from the
    /// dashboard at all, because nothing recorded that it did.
    ///
    /// # Once per app per limit per day, and why that is the right period
    ///
    /// The fact being announced — *this app is blocked*, *this app has spent its 40 minutes* —
    /// does not change for the rest of the day unless the limit does, so repeating it says
    /// nothing new. The alternative, announcing per launch, hands a child with a relaunch loop a
    /// way to make `WTSSendMessage` dialogs appear as fast as they can start processes.
    ///
    /// The limit can change, though: a parent raises it for today, takes the raise back, or edits
    /// it. The app then stops for a reason the child has not been told, and the parent's history
    /// needs the line that says the new limit fired. So the notice repeats when the reason does,
    /// and only then.
    ///
    /// Bounded by construction: `MAX_RULE_ENTRIES` caps the blocklist and the per-app limits at
    /// 200 each, so a day's announcements cannot outgrow the rules that produce them.
    ///
    /// Emitted by the state machine rather than reconstructed by the loop, for the reason
    /// [`RuleAction::LockWarning`] gives below — the loop cannot see `announced`, and a fourth
    /// kill reason added later inherits the notice by construction instead of by memory.
    AppStopped { app: String, reason: StopReason },
    /// Lock the screen (budget spent, action = Lock).
    LockScreen,
    /// Issue the first, warned shutdown of this over-budget episode (action = Shutdown).
    Shutdown,
    /// Re-issue a shutdown **immediately**, with no countdown — the previous one was cancelled.
    /// A standard user holds `SeShutdownPrivilege` and can run `shutdown /a`; re-issuing with the
    /// same warning just handed them another window to cancel. Zero delay leaves nothing pending
    /// to abort. Mirrors `curfew::Action::ShutdownNow`.
    ShutdownNow,
    /// Budget spent, action = Warn — record only, no OS action.
    Warn,
    /// The budget is spent and the grace period just began — tell the child the screen is about
    /// to lock. Only the `Lock` action arms a grace period, so this can only arise there.
    ///
    /// Emitted by the state machine rather than reconstructed by the loop. The loop used to
    /// snapshot the private `budget_deadline` before `decide` and diff it afterwards to recover
    /// this exact transition — which meant the loop couldn't move out of this file, and a fourth
    /// `budget_action` that armed a deadline would have silently inherited the notification.
    LockWarning,
    /// Advance heads-up: this many minutes of budget remain, as
    /// [`crate::countdown::Countdown::observe`] announced them.
    /// Fires *before* the budget is spent, independent of `budget_action` — a Shutdown-mode day
    /// gets the same countdown as a Lock-mode one, since Windows' own dialog only appears at zero.
    TimeWarning(u32),
    /// Advance heads-up for one limit: `mins` are left of `limit`, as
    /// [`crate::countdown::Countdown::observe`] announced them, before it closes the open apps it
    /// names — an app's own limit, a `*` limit, or a group's pool.
    ///
    /// The PC's [`RuleAction::TimeWarning`] was the only countdown, so an app's own limit closed
    /// the app with no warning at all: the owner's son reported it. One countdown per limit rather
    /// than per open app, so a group with three apps open is one popup about the pool the parent
    /// set, not three about the apps. Said only while somebody is at the PC and one of the limit's
    /// apps is open, and not when the PC's own time (a budget that locks or shuts down, or
    /// bedtime) ends at or before the limit does: the PC's countdown covers that ending already.
    /// An app's own limit gives way the same way to a group or `*` limit that closes the app at
    /// or before it does: that limit's warning names the app, and a second popup giving the same
    /// app more minutes would contradict it.
    LimitWarning { limit: WarnedLimit, mins: u32 },
}

/// The day's tally as it stood *before* a tick ran — the numbers a rollover row describes.
///
/// Produced by [`RulesEnforcer::decide_after_snapshot`] and [`RulesEnforcer::stand_down`] for the
/// day a tick ends, which is the point: these values are unrecoverable once the tick has run, so
/// there is no way to ask for them too late. [`live_row`] takes one of today so far, from a copy
/// of the tally that nothing will change.
#[derive(Default)]
pub struct PreRollover {
    pub day: Option<NaiveDate>,
    pub total_secs: u64,
    pub per_app_secs: BTreeMap<String, u64>,
    pub foreground_secs: BTreeMap<String, u64>,
    pub page_secs: BTreeMap<String, u64>,
    /// Per-group seconds, keyed by the group's display name.
    ///
    /// Groups were the one tally reported for *today* and never written to history, so a parent
    /// could see "Games: 40 min" this afternoon and never "Games: 14 h this month" — which is the
    /// view every comparable product leads with, and the one that turns thirty rows of executable
    /// names into a sentence.
    pub per_group_secs: BTreeMap<String, u64>,
    /// What the day that just ended refused, so the rollup row keeps it after the tally is cleared.
    pub refused: crate::refusals::Refused,
    /// The day was paused from start to end, so it has no figures to report. See
    /// [`Usage::unmeasured`].
    pub unmeasured: bool,
    /// Seconds of use in each hour of the day. See [`Usage::hour_secs`].
    pub hour_secs: [u64; 24],
}

/// Deadline-based budget state machine (mirrors `curfew::Enforcer`), plus the running tally.
pub struct RulesEnforcer {
    pub usage: Usage,
    /// When set, the budget is over and this is the grace deadline (Lock) or the expected
    /// shutdown-completion time (Shutdown, for re-issue detection). `None` = under budget.
    budget_deadline: Option<Instant>,
    /// Monotonic time of the last day rollover we honoured. Defence in depth behind
    /// [`crate::clock`]: a rollover wipes the whole day's tally, so however wrong the wall clock
    /// gets, we refuse to do it twice within [`MIN_RESET_GAP`]. `None` until the first rollover,
    /// so a legitimate one right after startup is never blocked.
    last_reset: Option<Instant>,
    /// Whether the child has already been warned during the current over-budget episode. Cleared
    /// only when they go back *under* budget — crucially not when they go inactive, which is what
    /// made Win+L a bypass. See the `Lock` arm of [`RulesEnforcer::decide`].
    episode_warned: bool,
    /// Advance warnings ("15 minutes left"), announced on the way down. See [`crate::countdown`].
    countdown: Countdown,
    /// The apps announced as stopped today, each with the reason it was last told. See
    /// [`RuleAction::AppStopped`] for why the period is a day and the reason is kept.
    ///
    /// Keyed on the **normalised** name while the notice carries the process's real one, so two
    /// casings of the same executable cannot each earn their own announcement.
    announced: BTreeMap<String, StopReason>,
    /// Each configured limit's countdown. See [`RuleAction::LimitWarning`].
    limit_countdowns: BTreeMap<LimitKey, Countdown>,
}

/// One limit as `decide` reads it for its countdown.
struct LimitReading {
    key: LimitKey,
    limit_mins: u32,
    /// What the limit's tally holds today.
    used_secs: u64,
    /// The warning to give, naming the open apps it closes; `None` when none of them is open.
    warned: Option<WarnedLimit>,
    /// For an app's own limit, the minutes left on the soonest group or `*` limit that closes the
    /// open app too, rounded down as this limit's are. `None` for those limits themselves, and
    /// when none does.
    cover_ends_in: Option<u32>,
}

/// Which limit a countdown belongs to. App names, `*` limits and group names are separate
/// namespaces, so a group named like an app keeps a countdown of its own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum LimitKey {
    /// An app's own limit, by its normalised name.
    App(String),
    /// A `*` limit, by its pattern's key.
    Pattern(String),
    /// A group, by its name and how many groups of the same name come before it: two groups may
    /// share a name, and each counts down against its own limit.
    Group(String, usize),
}

/// How many open apps the tally names for one limit. Enough to tell a parent which programs are
/// meant, and a bound on a list the child can lengthen by starting programs.
const OPEN_NAMES: usize = 3;

/// Minimum monotonic time between two honoured day rollovers. A real day is 24h; 12h leaves room
/// for DST and a mid-day restart while still making a reset loop useless.
const MIN_RESET_GAP: Duration = Duration::from_secs(12 * 3600);

impl RulesEnforcer {
    /// The date to account against this tick.
    ///
    /// Normally just `today`. But a rollover resets the entire tally, so if the date changes again
    /// within [`MIN_RESET_GAP`] of the last one we keep using the previous day — the tally stands
    /// and the child gains nothing. Two independent defences (this and the anchored clock) because
    /// the failure mode is unlimited screen time and it was reachable in four clicks.
    fn accounting_day(&mut self, today: NaiveDate, now: Instant) -> NaiveDate {
        let Some(current) = self.usage.day else {
            return today; // first tick after start: adopt whatever the clock says
        };
        if current == today {
            return today;
        }
        match self.last_reset {
            Some(last) if now.duration_since(last) < MIN_RESET_GAP => {
                // The refusal a parent most wants to know about: this is the one that would have
                // wiped the whole day's tally, and it cannot happen by accident twice in twelve
                // hours. See `crate::refusals`.
                crate::refusals::day_reset_refused();
                tracing::warn!(
                    "refusing a second day rollover within 12h (clock says {today}, tally is for \
                     {current}) — keeping today's screen-time tally"
                );
                current
            }
            _ => {
                self.last_reset = Some(now);
                today
            }
        }
    }

    fn new(usage: Usage) -> Self {
        Self {
            usage,
            budget_deadline: None,
            last_reset: None,
            episode_warned: false,
            countdown: Countdown::default(),
            announced: BTreeMap::new(),
            limit_countdowns: BTreeMap::new(),
        }
    }

    /// The day's tally as it stands before this tick changes it: the figures a rollover row
    /// describes. Taken by both kinds of tick,
    /// [`decide_after_snapshot`](Self::decide_after_snapshot) and [`stand_down`](Self::stand_down),
    /// so the two cannot describe a day differently.
    fn snapshot(&self) -> PreRollover {
        self.usage.pre_rollover()
    }

    /// Take the pre-rollover snapshot and run [`decide`](Self::decide) in one call.
    ///
    /// The two are fused **so the snapshot cannot drift below the decision**. `decide` calls
    /// `accrue`, which clears the day's tally and per-app map on a rollover — and the rollover is
    /// exactly the tick whose row we are about to write. A snapshot taken afterwards would report
    /// zero minutes and `apps:{}` for every completed day, forever, with no error raised and every
    /// existing test still green. Three loose `let`s above the call site held that ordering by
    /// convention; this holds it by shape, the same way [`crate::heartbeat::tick`] welds its stamp
    /// to its await.
    pub fn decide_after_snapshot(
        &mut self,
        rules: &Rules,
        procs: &[RunningProcess],
        t: Tick,
    ) -> (PreRollover, Vec<RuleAction>) {
        let prev = self.snapshot();
        (prev, self.decide(rules, procs, t))
    }

    /// A paused tick's share of the work: the day still turns, and what was refused is still kept.
    /// Only measurement and enforcement stand down.
    ///
    /// `accounting_day` runs on every tick and books a day change as an honoured reset whether or
    /// not the tick goes on to `decide`. When only `decide` moved the tally, a pause that ran past
    /// midnight left the tally on the paused day with the reset already booked, so every paused
    /// tick after it looked like a second reset inside `MIN_RESET_GAP`. Each was refused and
    /// counted, and the first ticks after the pause were accounted against the paused day: a day
    /// that ended over its limit locked the next morning. Turning the day here keeps the tally on
    /// the day the guard believes it is on.
    ///
    /// The new day is marked [`Usage::unmeasured`] until a tick measures it. `refused` is the
    /// tick's drain, added after the turn so a refusal lands on the day it happened.
    ///
    /// Returns the snapshot for the reason `decide_after_snapshot` does: on the tick that turns the
    /// day it is the only copy left of the day that ended.
    pub fn stand_down(
        &mut self,
        today: NaiveDate,
        refused: crate::refusals::Refused,
    ) -> PreRollover {
        let prev = self.snapshot();
        if self.usage.day != Some(today) {
            // What `decide` retires on a new day, done here because `decide` will not see this one.
            self.announced.clear();
            self.usage = std::mem::take(&mut self.usage).read_on(today);
            self.usage.unmeasured = true;
        }
        self.usage.refused.merge(refused);
        prev
    }

    /// Fold one watcher report into the day's **report-only** tallies.
    ///
    /// Lives here, beside [`decide`](Self::decide), rather than inline in the enforcer loop,
    /// because it carries a three-part ordering invariant that was previously stated only in
    /// prose — bound before accruing, accrue before re-capping — and every part of it could be
    /// broken with the whole suite green. It is pure, so the tests below drive it directly.
    ///
    /// **Call this after [`decide`](Self::decide), never before.** `decide` clears the day's maps
    /// on a rollover and `decide_after_snapshot` has already copied the outgoing day's figures for
    /// the row about to be written; folding in first would add this tick's seconds to yesterday
    /// and then watch them be wiped.
    ///
    /// Nothing here is read by any enforcement path. The watcher runs as the child, so these
    /// numbers are the child's to influence — see `foreground_time_cannot_trigger_a_per_app_limit`.
    pub fn record_foreground(&mut self, sample: crate::foreground::Sample, elapsed: Duration) {
        // Bound first: these figures are attacker-chosen, and only one window holds focus at a
        // time, so neither map can legitimately exceed the interval that just elapsed.
        let bounded = crate::foreground::clamp(sample, elapsed.as_secs());

        // Key app names through `norm` at this boundary rather than trusting the watcher to have
        // done it. `norm` is the one definition of how a process name is keyed, and the dashboard
        // renders `apps` and `focused` side by side on it — if the two disagree, one app silently
        // becomes two rows. Colliding keys merge rather than overwrite.
        // Blank names dropped, for the reason `Targets::from_rules` drops them: `norm` is `trim` +
        // `to_lowercase`, so a name that is only whitespace becomes the empty string, and the
        // empty string is a key like any other. It cannot kill anything here — nothing in
        // `decide` reads these maps — but it would take a row in the report, and
        // `top_by_minutes` ranks by time, so a forged blank with hours against it heads the list
        // of "what has he actually been doing" while naming nothing. The seconds are discarded
        // rather than merged elsewhere: we do not know what app they belonged to.
        let apps = bounded
            .apps
            .into_iter()
            .filter_map(|(name, secs)| {
                let key = norm(&name);
                (!key.is_empty()).then_some((key, secs))
            })
            .fold(BTreeMap::<String, u64>::new(), |mut acc, (key, secs)| {
                let slot = acc.entry(key).or_insert(0);
                *slot = slot.saturating_add(secs);
                acc
            });
        // Capped as it accrues, not afterwards — `accrue_capped` is the only way in, so the count
        // bound cannot be left off here the way it originally was. These maps are persisted every
        // tick and folded into the daily rollup, so a fresh set of names each tick is growth on
        // disk. Both maps, not just the titles: `apps` reads like the safe one because its keys are
        // executables, but that holds only while the watcher is honest, and this module's premise is
        // that it is not. `MAX_APPS` sits far above any real machine, so honest use never meets it.
        crate::foreground::accrue_capped(
            &mut self.usage.foreground_secs,
            apps,
            crate::foreground::MAX_APPS,
        );

        // Page titles are deliberately **not** normalised: they are display text shown back to the
        // parent, not keys matched against a rule.
        crate::foreground::accrue_capped(
            &mut self.usage.page_secs,
            bounded.pages,
            crate::foreground::MAX_PAGES,
        );
    }

    /// Decide this tick's actions. Pure: accrues into `self.usage`, updates `budget_deadline`,
    /// and returns the actions — no I/O, no real clock. `now`/`today` are injected.
    pub fn decide(&mut self, rules: &Rules, procs: &[RunningProcess], t: Tick) -> Vec<RuleAction> {
        let mut actions = Vec::new();

        let mut targets = Targets::from_rules(rules);
        let running: BTreeSet<String> = procs.iter().map(|p| norm(&p.name)).collect();

        // Only charge screen time while the machine is actively in use. A locked screen or a
        // logged-out console still resets on a new day (accrue handles the rollover), but adds
        // no seconds — so overnight idle time and the budget-lock's own locked screen don't
        // count against the budget.
        let delta = if t.active { t.interval.as_secs() } else { 0 };
        // Retire yesterday's announcements with yesterday's tally. Checked BEFORE `accrue`, which
        // is what performs the rollover and sets `day` — reading it afterwards would compare
        // today against today and never clear, so every app would be announced exactly once per
        // process lifetime instead of once per day.
        if self.usage.day != Some(t.today) {
            self.announced.clear();
        }
        // What each group's words matched this tick: programs under the child's account, and the
        // pages the helper reported. Before `accrue`, which charges for both.
        // Patterns in the per-app limits and the blocklist are matched by the same rule, in the
        // same call, after the groups.
        let mut matches = crate::words::match_groups(
            targets
                .groups
                .iter()
                .map(|g| g.words.as_slice())
                .chain(targets.pattern_limits.iter().map(|l| l.pattern.as_slice()))
                .chain(std::iter::once(targets.blocked_patterns.as_slice())),
            &t.web,
            t.child_processes.as_ref(),
            &t.check_programs,
        )
        .into_iter();
        for group in &mut targets.groups {
            group.matched = matches.next().unwrap_or_default();
        }
        for limit in &mut targets.pattern_limits {
            limit.matched = matches.next().unwrap_or_default();
        }
        targets.blocked_matched = matches.next().unwrap_or_default();
        self.usage.seed_pools(t.today, &targets, &t.check_programs);
        self.usage.accrue(t.today, delta, &running, &targets);
        self.usage.count_running(delta, t.child_processes.as_ref());
        self.usage.count_hour(t.hour, delta);

        // Groups whose shared pool is spent, in configuration order. Their members are killed on
        // sight below.
        //
        // Kept as the group, rather than flattened to a set of member names, because the child's
        // notice has to name *which* pool ran out: the limit is not on the app they were using, so
        // "Minecraft was closed" would send a parent looking for a Minecraft limit that does not
        // exist. Searching in configuration order keeps the FIRST spent group when an app belongs
        // to several, which is arbitrary but stable — the same machine must not give two different
        // explanations for the same kill on two different days.
        let spent: Vec<&GroupTarget> = targets
            .groups
            .iter()
            .filter(|g| {
                self.usage.per_group_secs.get(&g.name).copied().unwrap_or(0)
                    >= g.limit_mins as u64 * 60
            })
            .collect();
        // Whether `pid` is, in the owner snapshot, one of the child's processes called `name`. A
        // word reaches only the child's own processes, so an unknown owner closes nothing by one.
        let childs = |pid: u32, name: &str| {
            t.child_processes
                .as_ref()
                .and_then(|c| c.get(&pid))
                .is_some_and(|own| norm(own) == name)
        };

        // Blocklist (kill on sight) + per-app over-limit + over-pool group members → kill.
        // From `Targets`, not from `rules`, so the blocklist passes the same filter the limits and
        // groups do. Computing it here was how it came to miss one: `norm` is `trim` +
        // `to_lowercase`, so a blank row became the empty string, which matches any process whose
        // name trims to nothing — a kill-on-sight rule nobody wrote, on the path that terminates
        // processes. Filtered in `Targets` rather than at validation because a hand-edited
        // `config.json` reaches `decide` without passing `validate` at all.
        let blocked = &targets.blocked;
        // A pool written with a `*` reaches, like a group's word, the child's own programs it
        // meets and the child's own browsers that showed a page it meets, both by the owner
        // snapshot so that a reused process ID cannot be closed under another program's name.
        let reaches = |m: &crate::words::GroupMatch, pid: u32, name: &str| {
            (m.programs.contains(&pid) || m.browsers.contains(name)) && childs(pid, name)
        };
        // A member of a group: listed by name (machine-wide, as always), one of the child's programs
        // matching a word, or one of the child's processes of a browser that showed a matching
        // page this tick. Both word cases require the owner snapshot to call this ID by the same
        // name as the process list does: they are two reads, an ID can be reused between them, and
        // a forged visit names a browser.
        let member = |g: &GroupTarget, pid: u32, name: &str| {
            g.members.contains(name)
                || ((g.matched.programs.contains(&pid) || g.matched.browsers.contains(name))
                    && childs(pid, name))
        };
        let spent_patterns: Vec<&PatternLimit> = targets
            .pattern_limits
            .iter()
            .filter(|l| {
                self.usage.per_app_secs.get(&l.key).copied().unwrap_or(0)
                    >= l.limit_mins as u64 * 60
            })
            .collect();
        for p in procs {
            let n = norm(&p.name);
            if blocked.contains(&n) || reaches(&targets.blocked_matched, p.pid, &n) {
                actions.push(RuleAction::Kill(p.pid));
                announce_once(
                    &mut self.announced,
                    &mut actions,
                    &n,
                    p,
                    StopReason::Blocked,
                );
                continue;
            }
            if let Some(&lim) = targets.app_limits.get(&n)
                && self.usage.per_app_secs.get(&n).copied().unwrap_or(0) >= lim as u64 * 60
            {
                actions.push(RuleAction::Kill(p.pid));
                announce_once(
                    &mut self.announced,
                    &mut actions,
                    &n,
                    p,
                    StopReason::AppLimit { limit_mins: lim },
                );
                continue;
            }
            if let Some(limit) = spent_patterns
                .iter()
                .find(|l| reaches(&l.matched, p.pid, &n))
            {
                actions.push(RuleAction::Kill(p.pid));
                announce_once(
                    &mut self.announced,
                    &mut actions,
                    &n,
                    p,
                    StopReason::AppLimit {
                        limit_mins: limit.limit_mins,
                    },
                );
                continue;
            }
            if let Some(group) = spent.iter().find(|g| member(g, p.pid, &n)) {
                actions.push(RuleAction::Kill(p.pid));
                announce_once(
                    &mut self.announced,
                    &mut actions,
                    &n,
                    p,
                    StopReason::GroupPool {
                        group: group.name.clone(),
                        limit_mins: group.limit_mins,
                    },
                );
            }
        }

        // Warnings before a limit closes apps (`RuleAction::LimitWarning`). After the kills, so an
        // app closed this tick, blocked or over another limit, is not named as about to close; and
        // before the budget, so a tick reads: what closed, what is about to, then the PC.
        let budget_mins = rules.effective_budget_mins(t.today, t.adjustments);
        let killed: BTreeSet<u32> = actions
            .iter()
            .filter_map(|a| match a {
                RuleAction::Kill(pid) => Some(*pid),
                _ => None,
            })
            .collect();
        // Each open process once, with its normalised name, so a limit's apps are found without
        // normalising every process again for every limit.
        let open: Vec<(u32, String, &str)> = procs
            .iter()
            .filter(|p| !killed.contains(&p.pid))
            .map(|p| (p.pid, norm(&p.name), p.name.as_str()))
            .collect();
        // The open apps a limit closes, each once by its normalised name, spelled as the first of
        // its processes, in name order.
        let closes = |covers: &dyn Fn(u32, &str) -> bool| -> Vec<String> {
            let mut names = BTreeMap::new();
            for (pid, n, name) in &open {
                if covers(*pid, n) {
                    names.entry(n.as_str()).or_insert(*name);
                }
            }
            names.into_values().map(str::to_string).collect()
        };
        let per_app = |key: &str| self.usage.per_app_secs.get(key).copied().unwrap_or(0);
        let per_group = |name: &str| self.usage.per_group_secs.get(name).copied().unwrap_or(0);
        let mins_left = |limit_mins: u32, used_secs: u64| {
            ((u64::from(limit_mins) * 60).saturating_sub(used_secs) / 60) as u32
        };
        let mut readings = Vec::new();
        for (key, &limit_mins) in &targets.app_limits {
            let warned = closes(&|_, n| n == key)
                .into_iter()
                .next()
                .map(|app| WarnedLimit::App { app, limit_mins });
            // The group and `*` limits that close this app too, by its open processes, as their
            // own warnings find the apps they name.
            let pids: Vec<u32> = open
                .iter()
                .filter(|(_, n, _)| n == key)
                .map(|&(pid, ..)| pid)
                .collect();
            let cover_ends_in = targets
                .pattern_limits
                .iter()
                .filter(|l| pids.iter().any(|&pid| reaches(&l.matched, pid, key)))
                .map(|l| mins_left(l.limit_mins, per_app(&l.key)))
                .chain(
                    targets
                        .groups
                        .iter()
                        .filter(|g| pids.iter().any(|&pid| member(g, pid, key)))
                        .map(|g| mins_left(g.limit_mins, per_group(&g.name))),
                )
                .min();
            readings.push(LimitReading {
                key: LimitKey::App(key.clone()),
                limit_mins,
                used_secs: per_app(key),
                warned,
                cover_ends_in,
            });
        }
        for l in &targets.pattern_limits {
            let apps = closes(&|pid, n| reaches(&l.matched, pid, n));
            readings.push(LimitReading {
                key: LimitKey::Pattern(l.key.clone()),
                limit_mins: l.limit_mins,
                used_secs: per_app(&l.key),
                warned: (!apps.is_empty()).then(|| WarnedLimit::Pattern {
                    name: l.name.clone(),
                    limit_mins: l.limit_mins,
                    closes: apps,
                }),
                cover_ends_in: None,
            });
        }
        let mut same_name: BTreeMap<&str, usize> = BTreeMap::new();
        for g in &targets.groups {
            let nth = same_name.entry(g.name.as_str()).or_insert(0);
            let apps = closes(&|pid, n| member(g, pid, n));
            readings.push(LimitReading {
                key: LimitKey::Group(g.name.clone(), *nth),
                limit_mins: g.limit_mins,
                used_secs: per_group(&g.name),
                warned: (!apps.is_empty()).then(|| WarnedLimit::Group {
                    name: g.name.clone(),
                    limit_mins: g.limit_mins,
                    closes: apps,
                }),
                cover_ends_in: None,
            });
            *nth += 1;
        }
        self.usage.keep_open(&readings);
        let pc_ends_in = self.pc_ends_in(rules, budget_mins, &t);
        actions.extend(self.count_down_limits(readings, pc_ends_in, t.active));

        // Total daily budget with warn-then-act. Enforced only while the machine is actively in
        // use: when inactive we disarm below, so a user who steps away (or is locked out by the
        // budget itself) isn't shut down/re-locked in absentia, and gets a fresh warning grace
        // when they return.
        if budget_mins > 0 && t.active {
            let budget_secs = budget_mins as u64 * 60;
            if self.usage.total_secs >= budget_secs {
                // Spent — the at-zero notification takes over, so stand the countdown down rather
                // than let it announce "1 minute left" alongside "locking in 60 seconds".
                self.countdown.reset();
                match rules.budget_action {
                    EnforceAction::Warn => {
                        self.budget_deadline = None;
                        actions.push(RuleAction::Warn);
                    }
                    EnforceAction::Lock => match self.budget_deadline {
                        // Already warned during this over-budget episode: lock on the first
                        // active tick, no second grace. Otherwise Win+L was a complete bypass —
                        // the deadline is dropped on any inactive tick (below), so locking the
                        // screen for 30s and unlocking bought another full `warn_secs` of use,
                        // repeatable forever, and the child was never involuntarily locked.
                        None if self.episode_warned => actions.push(RuleAction::LockScreen),
                        None => {
                            self.episode_warned = true;
                            self.budget_deadline = Some(t.now + t.warn);
                            actions.push(RuleAction::LockWarning);
                        }
                        Some(dl) if t.now >= dl => actions.push(RuleAction::LockScreen),
                        Some(_) => {}
                    },
                    EnforceAction::Shutdown => match self.budget_deadline {
                        None => {
                            self.budget_deadline = Some(t.now + t.warn);
                            actions.push(RuleAction::Shutdown);
                        }
                        Some(dl) if t.now >= dl + t.slack => {
                            // Still here long after it should have powered off — cancelled.
                            self.budget_deadline = Some(t.now + t.warn);
                            actions.push(RuleAction::ShutdownNow);
                        }
                        Some(_) => {}
                    },
                }
            } else {
                // Still under budget: announce the remaining-time thresholds as they're crossed,
                // so the lock isn't the first the child hears of it. Floor division deliberately
                // *understates* — "5 minutes left" then means at least five, never four and a
                // half, so the machine never takes back time the popup just promised.
                let remaining_mins = ((budget_secs - self.usage.total_secs) / 60) as u32;
                // A routine about to start below what is already used comes first when it is
                // nearer: the routine starts on time, so its lock is what the countdown is for.
                let remaining_mins = self
                    .mins_until_cut(&t.coming_budgets)
                    .map_or(remaining_mins, |cut| cut.min(remaining_mins));
                if let Some(mins) = self.countdown.observe(remaining_mins) {
                    actions.push(RuleAction::TimeWarning(mins));
                }
                // Back under budget (a grant, a code, or the daily reset) — this episode is over,
                // so the next one earns a fresh warning.
                self.budget_deadline = None;
                self.episode_warned = false;
            }
        } else {
            // An unlimited day, or inactive (away, locked, or signed out). Never act in absentia —
            // but deliberately do NOT clear `episode_warned`, or stepping away would launder the
            // warning.
            self.budget_deadline = None;
            // An unlimited day has nothing of its own to count down to, so it re-primes: switching
            // a budget back on mid-day must not announce a threshold measured against the *old*
            // budget's position. A routine about to impose a limit already spent is the exception,
            // counted down to while somebody is at the machine. (An inactive tick on a limited day
            // deliberately leaves the countdown alone: nothing accrues while away, so the child
            // returns to exactly the remaining time they left.)
            if budget_mins == 0 {
                match self.mins_until_cut(&t.coming_budgets).filter(|_| t.active) {
                    Some(cut) => {
                        if let Some(mins) = self.countdown.observe(cut) {
                            actions.push(RuleAction::TimeWarning(mins));
                        }
                    }
                    None => self.countdown.reset(),
                }
            }
        }

        actions
    }

    /// Feed each limit's countdown its time left, and warn of each threshold crossed: only while
    /// somebody is at the PC, only for a limit with an app open, and only when neither the PC's
    /// own time nor, for an app's own limit, a group or `*` limit closing the app too ends at or
    /// before the limit does. See [`RuleAction::LimitWarning`].
    ///
    /// Every limit is read, warned or not, so its countdown stays in step: a threshold crossed
    /// while its apps were closed is not announced later as if it had just been crossed. A spent
    /// limit stands its countdown down, as the PC's does at zero: the closing notice takes over.
    /// The countdowns of limits no longer configured go with them, so the map is bounded by the
    /// rules, as `MAX_RULE_ENTRIES` bounds them.
    ///
    /// While nobody is at the PC the countdowns are left alone, as the PC's is: a popup would go
    /// to a locked screen, and the threshold is still there to cross when somebody is back.
    fn count_down_limits(
        &mut self,
        readings: Vec<LimitReading>,
        pc_ends_in: Option<u32>,
        active: bool,
    ) -> Vec<RuleAction> {
        let live: BTreeSet<LimitKey> = readings.iter().map(|r| r.key.clone()).collect();
        self.limit_countdowns.retain(|key, _| live.contains(key));
        if !active {
            return Vec::new();
        }
        let mut actions = Vec::new();
        for r in readings {
            let countdown = self.limit_countdowns.entry(r.key).or_default();
            let limit_secs = u64::from(r.limit_mins) * 60;
            if r.used_secs >= limit_secs {
                countdown.reset();
                continue;
            }
            // Rounded down, as the PC's is, so "5 minutes left" never promises more than there is.
            let left = ((limit_secs - r.used_secs) / 60) as u32;
            // Whatever ends at or before this limit warns instead: the PC's time, or for an app's
            // own limit a group or `*` limit that closes the app too.
            let ends_first = pc_ends_in.into_iter().chain(r.cover_ends_in).min();
            if let Some(mins) = countdown.observe(left)
                && let Some(limit) = r.warned
                && ends_first.is_none_or(|end| end > left)
            {
                actions.push(RuleAction::LimitWarning { limit, mins });
            }
        }
        actions
    }

    /// Minutes until the PC's own time ends, when something will end it: a budget that locks or
    /// shuts down, read as the PC's countdown reads it (with a routine about to start below what
    /// is already used), or bedtime, 0 while its window is open. A budget that only warns ends
    /// nothing. `None` when nothing will end it within sight.
    fn pc_ends_in(&self, rules: &Rules, budget_mins: u32, t: &Tick) -> Option<u32> {
        let budget = if rules.budget_action == EnforceAction::Warn {
            None
        } else {
            let cut = self.mins_until_cut(&t.coming_budgets);
            if budget_mins == 0 {
                cut
            } else {
                let budget_secs = u64::from(budget_mins) * 60;
                let left = (budget_secs.saturating_sub(self.usage.total_secs) / 60) as u32;
                Some(cut.map_or(left, |cut| cut.min(left)))
            }
        };
        budget.into_iter().chain(t.bedtime_in).min()
    }

    /// Minutes until a coming budget is already met, if one is in view: the first minute at which
    /// the time used by then, counting on the machine staying in use, reaches the budget the
    /// schedule puts in force at that minute. A budget of 0 is no limit, and cuts nothing.
    fn mins_until_cut(&self, coming: &[(u32, u32)]) -> Option<u32> {
        coming
            .iter()
            .find(|&&(m, b)| {
                b > 0 && self.usage.total_secs + u64::from(m) * 60 >= u64::from(b) * 60
            })
            .map(|&(m, _)| m)
    }
}

/// The daily budget the schedule will put in force at each of the next sixteen minutes, as
/// `(minutes_from_now, budget_mins)`, for [`Tick::coming_budgets`].
///
/// One minute past the countdown's horizon, so that a routine first seen there primes the
/// countdown and its fifteen-minute warning is a real crossing rather than a first reading, which
/// says nothing. Read with today's adjustments, and only up to midnight: a new day's tally starts
/// fresh, so a routine beyond it cuts nothing used today. Rules that are paused enforce nothing,
/// so a paused routine reads as no limit.
pub fn budgets_ahead(
    config: &Config,
    at: chrono::DateTime<chrono::FixedOffset>,
    today: NaiveDate,
    adjustments: Adjustments,
) -> Vec<(u32, u32)> {
    (1..=crate::countdown::LOOKAHEAD_MINS + 1)
        .map(|m| (m, at + chrono::TimeDelta::minutes(m.into())))
        .take_while(|(_, then)| then.date_naive() == at.date_naive())
        .map(|(m, then)| {
            let rules = config.rules_in_force(then, today);
            let budget = if rules.enabled {
                rules.effective_budget_mins(today, adjustments)
            } else {
                0
            };
            (m, budget)
        })
        .collect()
}

/// A per-app limit or group that saving would leave already used up today; see [`spent_on_save`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpentOnSave {
    /// The limit as the parent typed it, or the group's name.
    pub name: String,
    pub used_mins: u64,
    pub limit_mins: u32,
}

/// The per-app limits and groups in `candidate` that would be used up the moment it is saved and
/// were not under `now`. The enforcer closes what they reach at its next check, with no warning
/// first, so the dashboard names them and asks before saving.
///
/// "Used" is what the enforcer would count: the pool's own count today, or for a pool it has not
/// counted yet, the day's running time of the programs it reaches ([`Usage::running_secs`]) — the
/// same `Usage::app_limit_secs` and `Usage::group_secs` that start a new pool. A limit already
/// used up before the save is not named: its programs are already being closed.
pub fn spent_on_save(
    now: &Rules,
    candidate: &Rules,
    usage: &Usage,
    spared: &BTreeSet<String>,
) -> Vec<SpentOnSave> {
    use crate::words::{AppName, app_name};
    let read = |raw: &str| match app_name(raw) {
        Ok(Some(name)) => {
            let key = match &name {
                AppName::Exact(key) => key.clone(),
                AppName::Pattern(p) => p.key(),
            };
            Some((key, usage.app_limit_secs(&name, spared)))
        }
        _ => None,
    };
    let used_up = |used: u64, limit_mins: u32| used >= u64::from(limit_mins) * 60;
    let apps_used_up = |rules: &Rules| -> BTreeSet<String> {
        rules
            .app_limits
            .iter()
            .filter(|(_, m)| **m > 0)
            .filter_map(|(raw, &m)| read(raw).filter(|(_, used)| used_up(*used, m)))
            .map(|(key, _)| key)
            .collect()
    };
    let groups_used_up = |rules: &Rules| -> BTreeSet<String> {
        Targets::from_rules(rules)
            .groups
            .iter()
            .filter(|g| used_up(usage.group_secs(g, spared), g.limit_mins))
            .map(|g| g.name.clone())
            .collect()
    };
    let (apps_before, groups_before) = (apps_used_up(now), groups_used_up(now));
    let mut spent = Vec::new();
    for (raw, &limit_mins) in candidate.app_limits.iter().filter(|(_, m)| **m > 0) {
        if let Some((key, used)) = read(raw)
            && used_up(used, limit_mins)
            && !apps_before.contains(&key)
        {
            spent.push(SpentOnSave {
                name: raw.trim().to_string(),
                used_mins: used / 60,
                limit_mins,
            });
        }
    }
    for g in &Targets::from_rules(candidate).groups {
        let used = usage.group_secs(g, spared);
        if used_up(used, g.limit_mins) && !groups_before.contains(&g.name) {
            spent.push(SpentOnSave {
                name: g.name.clone(),
                used_mins: used / 60,
                limit_mins: g.limit_mins,
            });
        }
    }
    spent
}

/// The check programs configured on the Integrations card, normalised. They run under the child's
/// account, and no app-group word may close one mid-check. One definition, read by the enforcer
/// every tick and by the dashboard's words preview, so the two cannot disagree about which they are.
pub fn check_programs(config: &crate::config::Config) -> BTreeSet<String> {
    config
        .providers
        .values()
        .filter_map(|p| p.probe.as_ref())
        .map(|probe| norm(&probe.exe))
        .collect()
}

/// The tick's owner snapshot from a `child_processes` answer, and the failure to log if there is
/// one. Any failure is `None` — words then match no program and close no browser — and is logged
/// when it starts rather than every tick it lasts. `failing` carries that from tick to tick.
fn owner_snapshot(
    answer: Result<BTreeMap<u32, String>, String>,
    failing: &mut bool,
) -> (Option<BTreeMap<u32, String>>, Option<String>) {
    match answer {
        Ok(snapshot) => {
            *failing = false;
            (Some(snapshot), None)
        }
        Err(e) => {
            let log = (!*failing).then_some(e);
            *failing = true;
            (None, log)
        }
    }
}

/// Normalize a process name for matching: trimmed + lowercased (`"Chrome.exe"` == `"chrome.exe"`).
pub(crate) fn norm(name: &str) -> String {
    name.trim().to_lowercase()
}

/// How many apps and page titles today's live panel carries.
///
/// A card, not a report: the daily rollup keeps everything, and this is the "what has he been on
/// this afternoon" glance. Ten rows is more than a parent reads standing in a kitchen, and it bounds
/// a payload polled every sixty seconds by every open dashboard.
/// Queue an [`AppStopped`](RuleAction::AppStopped) when `key` is stopped for a reason it has not
/// been told today: the first time, and again when the limit that fired has changed.
///
/// Split out rather than inlined at the three kill sites so the once-per-day rule has one home.
/// It had to be applied identically in three places that already differ in how they *decide* to
/// kill, and three copies of a de-duplication check is how two of them end up subtly different —
/// which here would mean a child nagged twice for one app, or told nothing for another.
///
/// `key` is the normalised name (what the rules match on) and `proc` supplies the display name
/// (what the child recognises); mixing those up would either announce `Minecraft.exe` and
/// `minecraft.exe` separately, or show the child a lowercased name they never typed.
fn announce_once(
    announced: &mut BTreeMap<String, StopReason>,
    actions: &mut Vec<RuleAction>,
    key: &str,
    proc: &RunningProcess,
    reason: StopReason,
) {
    if announced.get(key) != Some(&reason) {
        announced.insert(key.to_string(), reason.clone());
        actions.push(RuleAction::AppStopped {
            app: proc.name.clone(),
            reason,
        });
    }
}

const TOP_TODAY: usize = 10;

/// How much accrued use makes "no focus data at all" evidence of a dead watcher rather than a quiet
/// morning.
///
/// The two are genuinely indistinguishable at small totals. A machine that has been in use for five
/// minutes with a running watcher has certainly had *some* window in front for at least one second,
/// and the tally stores seconds — so an empty map past this threshold means nobody reported. Below
/// it, the honest answer is that we do not know yet, and this stays `false`.
///
/// Deliberately generous. The failure this guards against is telling a parent their watcher is
/// broken when it isn't, which spends the credibility of every other warning on this page.
const FOCUS_EVIDENCE_SECS: u64 = 300;

/// The `n` heaviest entries as `{name, minutes}`, heaviest first, sub-minute entries dropped.
///
/// Ordered output, so it is a JSON array and not an object: a `BTreeMap` serialises sorted by
/// *name*, and the whole point here is sorted by *time*. Ties break on name so a refresh does not
/// reshuffle equal rows under the parent's eyes.
///
/// Not `foreground::retain_top`, which is private and rightly so — that one bounds what gets
/// *stored*, and routing a display projection through it would blur a memory-safety cap with a
/// presentation choice.
fn top_by_minutes(secs: &BTreeMap<String, u64>, n: usize) -> Vec<Value> {
    let mut rows: Vec<(&String, u64)> = secs
        .iter()
        .filter_map(|(name, s)| {
            let mins = s / 60;
            (mins > 0).then_some((name, mins))
        })
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    rows.truncate(n);
    rows.into_iter()
        .map(|(name, mins)| serde_json::json!({ "name": name, "minutes": mins }))
        .collect()
}

/// Convert a per-app second tally into the whole-minute map stored in the daily rollup.
///
/// Sub-minute entries are dropped: they are noise in a daily report, and keeping them would let a
/// long tail of briefly-run processes dominate the row's size.
fn per_app_minutes(per_app_secs: &BTreeMap<String, u64>) -> serde_json::Map<String, Value> {
    per_app_secs
        .iter()
        .filter_map(|(name, secs)| {
            let mins = secs / 60;
            (mins > 0).then(|| (name.clone(), Value::from(mins)))
        })
        .collect()
}

/// Build the payload for one completed day's rollup row. Shared by both the `usage_log` and
/// `screentime_log` writes in [`run_rules_enforcer`] so the two stores can't drift apart again —
/// and so the shape is unit-testable without the async loop around it.
///
/// `budget: None` **omits** the `budget` key entirely rather than substituting a guess.
/// `parse_row` (`screentime.rs`) treats a missing key as "unknown", which renders as a bare
/// minute count with no over/under verdict. This matters on the first tick after any restart,
/// when there is no carried-forward budget for the day that just ended: guessing *today's*
/// budget used to write a verdict about a day it was never true for — e.g. a Sunday with a
/// 300-minute budget, rolled over into a Monday with 120, rendered as Sunday "over budget"
/// though the child never came close. Unknown budget, no claim — never a wrong claim.
fn rollup_row(prev: &PreRollover, date: NaiveDate, budget: Option<u32>) -> Value {
    let mut row = serde_json::Map::new();
    row.insert("date".into(), Value::from(date.to_string()));
    row.insert("minutes_used".into(), Value::from(prev.total_secs / 60));
    if let Some(b) = budget {
        row.insert("budget".into(), Value::from(b));
    }
    row.insert(
        "apps".into(),
        Value::Object(per_app_minutes(&prev.per_app_secs)),
    );
    // A second map rather than a richer `apps` value: a row written by an older build has no
    // `focused` key at all, and `screentime::parse_row` reads its absence as "not measured"
    // rather than as zero focus. Nesting both under `apps` would have made every historical row
    // parse as though the child stared at nothing.
    row.insert(
        "focused".into(),
        Value::Object(per_app_minutes(&prev.foreground_secs)),
    );
    // Browser page titles, same shape and same absent-means-unknown rule as `focused`. Sub-minute
    // entries are dropped by `per_app_minutes`, which matters more here than anywhere else: a day
    // of browsing touches hundreds of titles for a few seconds each, and none of them is a fact
    // worth storing for a year.
    row.insert(
        "pages".into(),
        Value::Object(per_app_minutes(&prev.page_secs)),
    );
    // Group totals, keyed by the group's display name rather than a process name — the only map
    // here whose keys the parent chose. Same absent-means-unknown rule as the two above: a row
    // written before this existed has no `groups` key, and `parse_row` reads that as "not
    // recorded" rather than as a day with no category time.
    //
    // Written even when empty, so a day where groups *were* configured and genuinely unused is
    // distinguishable from one where the concept did not exist — `per_app_minutes` drops
    // sub-minute entries, so an empty object here means "configured and under a minute", and an
    // absent key means "this build did not record groups".
    row.insert(
        "groups".into(),
        Value::Object(per_app_minutes(&prev.per_group_secs)),
    );
    // Minutes in each hour, rounded to the nearest so a day of short stretches charts close to
    // its total. Written only when the hours hold every second of the day, which every tick of
    // this build keeps true: on the day the update is installed the morning was counted by a
    // build that kept no hours, and charting it as zeroes, in the row kept for that day for good,
    // is the absent-as-zero this report exists to avoid. An absent key is how a row says "not
    // recorded", as an older build's does — the same rule as the maps above.
    let counted = prev
        .hour_secs
        .iter()
        .fold(0u64, |sum, s| sum.saturating_add(*s));
    if counted == prev.total_secs {
        let hours: Vec<u64> = prev
            .hour_secs
            .iter()
            .map(|secs| secs.saturating_add(30) / 60)
            .collect();
        row.insert("hours".into(), Value::from(hours));
    }
    // What the day refused, kept only when there was something to keep.
    //
    // Omitted on a quiet day rather than written as three zeros, and the reason is the same
    // absent-is-not-zero rule the maps above follow — inverted. Here a *present* key means this
    // build was counting and the answer was "these", so an absent one means "not recorded",
    // which is exactly what every row written before this existed should say. Writing zeros
    // would claim a build that never counted had watched and seen nothing.
    //
    // It also keeps the common case free: almost every day refuses nothing, and this is a row
    // retained for years.
    if prev.refused.any() {
        row.insert(
            "refused".into(),
            serde_json::to_value(prev.refused).unwrap_or(Value::Null),
        );
    }
    Value::Object(row)
}

/// The row a tick writes for the day it ended, or `None` when it ended none.
///
/// Both kinds of tick end days, a paused one as well as an active one (see
/// [`RulesEnforcer::stand_down`]), and both write through here, so a day is described the same way
/// whichever tick happened to end it. A day paused from start to end measured nothing, so it gets
/// [`paused_row`] rather than a row of zeros.
fn rollover_row(prev: &PreRollover, today: NaiveDate, budget: Option<u32>) -> Option<Value> {
    let ended = prev.day.filter(|d| *d != today)?;
    if prev.unmeasured {
        paused_row(prev, ended)
    } else {
        Some(rollup_row(prev, ended, budget))
    }
}

/// Today so far, as the row it will be written as at midnight: the Activity card shows today with
/// the same reader as every finished day.
///
/// `None` when the tally is not today's (no tick has run today, so today is unmeasured so far)
/// or today was paused from its start (measured nothing, which is not a measured zero). `budget`
/// is the one in force, as the enforcer records it.
pub fn live_row(usage: &Usage, today: NaiveDate, budget: Option<u32>) -> Option<Value> {
    (usage.day == Some(today) && !usage.unmeasured)
        .then(|| rollup_row(&usage.pre_rollover(), today, budget))
}

/// [`live_row`] for the tally on disk, up to one tick behind the enforcer's own copy.
///
/// Read raw rather than through [`Usage::load_for_today`], which stamps an earlier day's tally as
/// today's and so would turn "no tick has run today" into a day of zeroes.
pub fn load_live_row(today: NaiveDate, budget: u32) -> Option<Value> {
    live_row(
        &Usage::load_or_default(&usage_state_path()),
        today,
        Some(budget),
    )
}

/// The row for a day the rules were paused from start to end, kept only for what it refused.
///
/// No `minutes_used`: `screentime::parse_row` skips a row without one, so the report goes on
/// showing the day as not measured rather than as a day nobody used the PC. `paused` tells anyone
/// reading the export why the figures are missing. Written only when something was refused, so a
/// quiet paused day leaves no row, as every paused day did before the day turned while paused.
fn paused_row(prev: &PreRollover, date: NaiveDate) -> Option<Value> {
    prev.refused.any().then(|| {
        serde_json::json!({
            "date": date.to_string(),
            "paused": true,
            "refused": prev.refused,
        })
    })
}

/// Write the row for the day this tick ended, if it ended one, to both stores.
fn record_rollover(
    prev: &PreRollover,
    today: NaiveDate,
    budget: Option<u32>,
    usage_log: &crate::usage::UsageLog,
    screentime_log: &crate::screentime::ScreentimeLog,
) {
    if let Some(row) = rollover_row(prev, today, budget) {
        usage_log.record("screentime_daily", row.clone());
        // The durable copy, in a file noisy events cannot rotate away.
        screentime_log.record(row);
    }
}

/// Background loop: every [`CHECK_INTERVAL`], enforce the usage rules. Runs for the life of the
/// server; if it ever returns, the caller logs that loudly.
///
/// `gate_ceiling` is the ceiling the practice gates put on a day, asked under the same config guard
/// as the rest of the tick. A function rather than a number because it moves under the loop — a
/// check that fails lifts a gate mid-afternoon, and that has to reach a shutdown already counting
/// down — and a function rather than the probe status map because this module is not told what a
/// probe is, for the reason [`Adjustments`] gives. The server builds it from the probe scheduler's
/// status; a household with no gates gets `None` from it on every tick.
pub async fn run_rules_enforcer(
    control: Arc<dyn SystemControl>,
    config: Arc<RwLock<Config>>,
    usage_log: Arc<crate::usage::UsageLog>,
    screentime_log: Arc<crate::screentime::ScreentimeLog>,
    gate_ceiling: impl Fn(&Config, NaiveDate) -> Option<u32> + Send,
    foreground: crate::foreground::Feed,
    mut wake: crate::heartbeat::Wake,
) {
    let tally_path = usage_state_path();
    let mut enforcer = RulesEnforcer::new(Usage::load_or_default(&tally_path));
    let mut locking = false; // is a budget lock currently in effect? (for transition logging)
    let mut shutting = false;
    let mut warning = false;
    let mut prev_active: Option<bool> = None; // last tick's active-session state (for session_* events)
    let mut prev_shutdown_wanted = false; // did we want a budget shutdown last tick? (to cancel it)
    let mut prev_budget: Option<u32> = None; // effective budget in force at the last tick (for the daily rollup)
    let mut ticker = tokio::time::interval(CHECK_INTERVAL);
    // Default is `Burst`: after a suspend, every missed tick fires back-to-back. An 8-hour sleep
    // would replay ~960 of them, each charging a full interval, and burn the whole day's budget
    // in under a minute — then lock the child out for reasons they can't see. `Delay` drops the
    // backlog and resumes on cadence.
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Charge REAL elapsed time, not a hardcoded interval, clamped so one long gap can't be
    // charged as hours of use.
    let mut last_tick = Instant::now();
    // The last tally bytes we know reached disk — see `save_tally_if_changed`.
    let mut last_saved_tally: Option<String> = None;
    // And the last clock mark that did — see `save_mark_if_changed`.
    let mark_path = crate::clock::mark_path();
    let mut last_saved_mark: Option<crate::clock::Mark> = None;
    // Whether the last `child_processes` lookup failed, so a lasting failure is logged once.
    let mut owner_lookup_failing = false;

    loop {
        crate::heartbeat::tick(&mut ticker, crate::heartbeat::Enforcer::Rules, &mut wake).await;

        // Charge the time that actually passed, clamped to twice the interval. A hardcoded
        // CHECK_INTERVAL over-charges after any stall (suspend, CPU starvation, a slow scan);
        // real elapsed time alone would charge an entire sleep as screen time on modern-standby
        // laptops, where the monotonic clock keeps running through S0ix. The clamp means one long
        // gap costs at most one extra tick.
        let now = Instant::now();
        let elapsed = chargeable(now.duration_since(last_tick));
        last_tick = now;

        // Empty the watcher's buffer **every** tick, including ticks that return early below.
        //
        // `Feed::submit` accrues between drains and its doc assumes they are "thirty seconds
        // apart", while `elapsed` above is capped at twice the interval. Draining only on ticks
        // that enforce broke that pairing: a pause of any length piled up in the buffer and then
        // landed clamped to at most 60 s on the tick that resumed, so a paused weekend rendered as
        // about a minute of "time in front" — a fabricated small number where the truth is "not
        // measured", and `MAX_PAGES` had already evicted the tail before the clamp saw it.
        //
        // Held rather than recorded here: `record_foreground` must run *after* `decide`, which
        // clears the day's maps on a rollover (see its doc). So the sample is taken now, to bound
        // what can accumulate, and folded in further down where the ordering is still correct.
        let reported = foreground.drain();

        // `accounting_day` may hold the previous date if the clock just jumped — a rollover
        // wipes the tally, so it needs a monotonic sanity check, not just a trusted clock.
        // One reading of the trusted clock for the day, the hour and the rules below, so a tick at
        // midnight cannot count its hour into a day it does not belong to.
        let at = crate::clock::now();
        let today = enforcer.accounting_day(at.date_naive(), now);
        // Snapshot the config under the lock, then drop the guard before any await.
        // `port` and the curfew reading come out of the same guard the tick already takes, rather
        // than a second acquisition later — they feed `ask_hint`, which needs both.
        let (
            rules,
            adjustments,
            lang,
            port,
            curfew_now,
            check_programs,
            coming_budgets,
            bedtime_in,
        ) = {
            let guard = crate::state::recover_read(&config);
            // `rules_in_force`, not `rules`: a routine whose schedule covers this instant is the
            // policy in force, and this is the tick that enforces it. The trusted clock rather than
            // `Local::now`, for the reason `Curfew::is_active_now` gives — a schedule is exactly
            // what shifting the time zone would be used to step outside of. `at` is the reading
            // `today` came from.
            let adjustments =
                Adjustments::new(guard.extra.for_day(today), gate_ceiling(&guard, today));
            (
                // With today's per-app raises applied: a limit raised for today is the limit this
                // tick enforces, and the Today card reads the same function.
                guard.rules_in_force(at, today).into_owned(),
                adjustments,
                guard.language,
                guard.port,
                guard.curfew.is_active_now(),
                check_programs(&guard),
                // From the same reading as `rules_in_force` above, so the minute the countdown says
                // a routine starts is the minute this loop will find it in force.
                budgets_ahead(&guard, at, today, adjustments),
                // The same reading again, so bedtime and the limits it is compared with agree on
                // the minute.
                guard.curfew.mins_until_bedtime(at),
            )
        };
        let hint = ask_hint(port, lang, curfew_now);

        // The trusted clock's own state, persisted whenever the `clock::now()` above moved it.
        // Before the stand-down check deliberately — see `save_mark_if_changed`.
        save_mark_if_changed(crate::clock::mark(), &mark_path, &mut last_saved_mark).await;

        let mode = rules.tick_mode();

        if mode == TickMode::StandDown {
            // Only a pause reaches here now. A household that has configured nothing used to land
            // on this branch too, and standing down skips *measurement*, not just enforcement —
            // every accrual site below sits under this `continue`. So the state a fresh install is
            // in was the state in which nothing was counted, while the dashboard called it
            // "tracking only". `tick_mode` splits the two; see [`TickMode::Measure`].
            let reason = "paused";

            // Close an open session before we stop watching it.
            //
            // Without this the stream is unpairable: `prev_active` is discarded below, so the next
            // active tick opens a *second* session with no stop between them. Measured on real
            // data before the fix — six `session_start` and zero `session_stop`.
            //
            // Deliberately `session_stop` rather than a new event name, so that **every start has a
            // matching stop by construction**. A distinct name would leave a future consumer to
            // learn about it, and forgetting would reproduce exactly the orphaning this fixes;
            // `reason` carries the nuance instead. It also keeps the record honest about what
            // ended: enforcement stopped observing, and the child may well still be sitting there.
            //
            // `budget` is omitted rather than guessed. Rules may well be configured on this path
            // now — only a *pause* reaches it — but a paused budget is not one in force, so there
            // is still none to report: the same choice `rollup_row` makes when it cannot know one.
            if prev_active == Some(true) {
                usage_log.record(
                    "session_stop",
                    serde_json::json!({
                        "minutes_used": enforcer.usage.used_mins(),
                        "reason": reason,
                    }),
                );
            }

            // Nothing to enforce this tick. But if we had a budget shutdown in flight, cancel it —
            // otherwise pausing (or clearing the budget) mid-countdown would still power the
            // machine off.
            prev_shutdown_wanted = maybe_abort_budget_shutdown(
                &control,
                &config,
                &usage_log,
                prev_shutdown_wanted,
                false,
                serde_json::json!({ "reason": reason }),
            )
            .await;
            // The day still turns while paused and what was refused is still kept: see
            // `RulesEnforcer::stand_down` for what went wrong when only `decide` turned it. The row
            // for a day this ends goes through the active path's writer, and the tally is saved so
            // the card shows today's refusals today, not on whatever day the rules resume.
            let prev = enforcer.stand_down(today, crate::refusals::drain());
            record_rollover(&prev, today, prev_budget, &usage_log, &screentime_log);
            save_tally_if_changed(&enforcer.usage, &tally_path, &mut last_saved_tally).await;
            prev_active = None; // resume treats the next active tick as a fresh session_start
            continue;
        }

        // Is a user actively at the machine this tick? Best-effort: on a query failure assume
        // active, so a hiccup in the status check never quietly hands out unlimited screen time.
        let active = {
            let control = control.clone();
            match tokio::task::spawn_blocking(move || control.session_state()).await {
                Ok(Ok(state)) => matches!(state, crate::control::SessionState::Active),
                _ => true,
            }
        };

        // Read only when something might match. On `Measure` the list has nothing to be matched
        // against — no blocklist, no per-app limit, no group — so `decide` returns the same empty
        // action set for an empty slice, and skipping the scan keeps the 30-second cost that
        // `has_targets` exists to avoid. Screen time still accrues: `accrue` charges the interval
        // to `total_secs` before it looks at any process.
        let procs = if mode != TickMode::Enforce {
            Vec::new()
        } else {
            let control = control.clone();
            match tokio::task::spawn_blocking(move || control.running_processes()).await {
                Ok(Ok(procs)) => procs,
                // Unchanged on purpose: a failure skips the whole tick rather than falling through
                // with an empty list. An empty list reads as "nothing is running" — no per-app time
                // accrued, nothing killed — which is enforcement silently off for that tick.
                //
                // This drops the tick's foreground sample too, and unlike the stand-down above that
                // is a real loss: the machine *is* in use, we simply could not read the process
                // list. Accepted deliberately rather than by omission. Carrying it to the next tick
                // would put the buffer back outside the "thirty seconds apart" envelope
                // `Feed::submit` is written against, to save at most one interval — and the tick it
                // landed on would then charge two intervals of focus against one of elapsed time,
                // which is the same fabricated number in miniature. One interval unmeasured is the
                // honest answer, and it is the one `total_secs` gives on this path as well.
                _ => continue, // transient list failure; try again next tick
            }
        };

        // The helper's report, bounded now rather than only inside `record_foreground`, because
        // `decide` reads its page visits to match group words and must see seconds already capped
        // at the time that passed. The visits are then taken out of it: `record_foreground` is
        // where helper data is folded into the stored day, and a visit's address is never stored,
        // so it never reaches that function at all.
        let mut reported = reported.map(|s| crate::foreground::clamp(s, elapsed.as_secs()));
        let web = reported
            .as_mut()
            .map(|s| std::mem::take(&mut s.web))
            .unwrap_or_default();
        // Who owns each process: asked when a rule matches by a word or a pattern, and whenever
        // somebody is at the machine, for the day's running count a limit set later starts from
        // (`Usage::running_secs`). One Windows call. A failure is `None`, which matches no program
        // by a word and closes no browser for a page; it is logged once when it starts rather than
        // every thirty seconds while it lasts.
        let child_processes = if rules.has_words() || active {
            let control = control.clone();
            let answer = tokio::task::spawn_blocking(move || control.child_processes())
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let (snapshot, failure) = owner_snapshot(answer, &mut owner_lookup_failing);
            if let Some(e) = failure {
                tracing::warn!(
                    "cannot tell which processes are the child's ({e}); words and `*` patterns \
                     will match no program and close no browser, and the day's running count \
                     will not grow, until this clears"
                );
            }
            snapshot
        } else {
            None
        };

        let (prev, actions) = enforcer.decide_after_snapshot(
            &rules,
            &procs,
            Tick {
                now: Instant::now(),
                today,
                hour: at.hour(),
                interval: elapsed,
                warn: Duration::from_secs(rules.warn_secs as u64),
                slack: CHECK_INTERVAL,
                adjustments,
                active,
                web,
                child_processes,
                check_programs,
                coming_budgets,
                bedtime_in,
            },
        );
        // Move what was refused since the last tick onto today's tally.
        //
        // **After `decide_after_snapshot`, not before**, and that ordering is the whole correctness
        // argument: `accrue` clears `usage.refused` when the day turns, and the rollup row for the
        // day that just ended has already been snapshotted by this point. Draining first would put
        // a refusal on a day whose row was already written and then wipe it.
        //
        // The counters are global and drained rather than passed in because curfew increments them
        // too and the two enforcers share no state — see `crate::refusals`.
        enforcer.usage.refused.merge(crate::refusals::drain());
        // Fold in what the foreground watcher reported, **after** `decide` — see
        // `record_foreground` for why the order is load-bearing.
        //
        // `None` means no watcher reported during this tick at all: the helper is dead, or nobody
        // is signed in. That leaves the maps untouched rather than writing zeros, so an unmeasured
        // stretch stays unmeasured rather than becoming a confident nothing.
        //
        // Taken at the top of the tick, not here — see the drain for why. A tick that returned
        // early dropped its sample, which is the same answer the rest of this card gives while
        // enforcement is stood down: nothing accrued, because nothing was being counted.
        if let Some(sample) = reported {
            enforcer.record_foreground(sample, elapsed);
        }

        save_tally_if_changed(&enforcer.usage, &tally_path, &mut last_saved_tally).await;

        let budget = rules.effective_budget_mins(today, adjustments);

        // Log the previous day's total once, on rollover. Report the budget that was in force at
        // the *end of that day* (carried across ticks), not today's — otherwise the fresh day's
        // reset extra-time grant would be misattributed to yesterday's row. On the first tick
        // after a restart we have no carried value: `rollup_row` then omits `budget` rather than
        // guessing today's, which used to write a false "over budget" verdict on a day it never
        // applied to (see `rollup_row`'s doc comment).
        record_rollover(&prev, today, prev_budget, &usage_log, &screentime_log);
        prev_budget = Some(budget);

        let used_mins = enforcer.usage.used_mins();

        // Record active-use session boundaries in the usage history (rising/falling edge of
        // `active`). The first observed active tick counts as a session start.
        if prev_active != Some(active) {
            if active {
                usage_log.record("session_start", serde_json::json!({}));
            } else if prev_active.is_some() {
                usage_log.record(
                    "session_stop",
                    serde_json::json!({ "minutes_used": used_mins, "budget": budget }),
                );
            }
            prev_active = Some(active);
        }

        // `has_lock` / `has_shutdown` drive what gets written to the usage history, so they must
        // reflect what the OS ACTUALLY did. They used to be set before the call, with the result
        // discarded — so a lock that silently failed (a missing helper binary, a stale console
        // session id, fast-user-switching) still recorded a tidy `budget_lock`, and the parent's
        // dashboard showed enforcement that never happened. Curfew always matched on the result;
        // this loop had drifted.
        let mut has_lock = false;
        let mut has_shutdown = false;
        let mut has_warn = false;
        for action in actions {
            match action {
                RuleAction::Kill(pid) => {
                    let control = control.clone();
                    match tokio::task::spawn_blocking(move || control.kill_process(pid)).await {
                        Ok(Ok(())) => {}
                        // A process that exited between the scan and the kill is routine, not a
                        // failure — don't cry wolf every 30s over a race we expect.
                        Ok(Err(ControlError::ProcessNotFound(_))) => {
                            tracing::debug!(pid, "process was already gone");
                        }
                        Ok(Err(e)) => tracing::warn!(pid, error = %e, "could not kill process"),
                        Err(e) => tracing::error!(pid, error = %e, "kill task panicked"),
                    }
                }
                RuleAction::LockScreen => {
                    let control = control.clone();
                    match tokio::task::spawn_blocking(move || control.lock_workstation()).await {
                        Ok(Ok(())) => has_lock = true,
                        Ok(Err(e)) => {
                            tracing::error!(error = %e, "budget lock FAILED — screen time is not \
                                             being enforced right now")
                        }
                        Err(e) => tracing::error!(error = %e, "budget lock task panicked"),
                    }
                }
                action @ (RuleAction::Shutdown | RuleAction::ShutdownNow) => {
                    // First issue warns; a re-issue means the last one was cancelled, so it goes
                    // immediately (see `RuleAction::ShutdownNow`).
                    let secs = if action == RuleAction::Shutdown {
                        rules.warn_secs
                    } else {
                        // A standard user holds `SeShutdownPrivilege`, so `shutdown /a` needs no
                        // settings screen and no prompt — which makes this the cheapest of the
                        // three refusals to attempt and the one most likely to be repeated.
                        crate::refusals::shutdown_cancel_seen();
                        tracing::warn!("budget shutdown did not happen (cancelled?) — now");
                        0
                    };
                    let control = control.clone();
                    // Carries the hint for the same reason the lock warning does, and it matters
                    // more here: this is the harsher of the two budget endings, and `/c` is the
                    // *only* text a `shutdown.exe` dialog shows — there is no notification beside
                    // it to carry the address. Without this, a Shutdown-configured install never
                    // told the child where to ask, while a Lock-configured one always did.
                    // Over-long text is truncated at 512 chars by the caller, not rejected, so a
                    // future longer hint degrades the message rather than failing the shutdown.
                    let msg = with_hint(shutdown_message(lang).to_string(), hint.as_deref());
                    match tokio::task::spawn_blocking(move || control.shutdown(secs, Some(msg)))
                        .await
                    {
                        Ok(Ok(())) => has_shutdown = true,
                        Ok(Err(e)) => {
                            tracing::error!(error = %e, "budget shutdown FAILED — screen time is \
                                             not being enforced right now")
                        }
                        Err(e) => tracing::error!(error = %e, "budget shutdown task panicked"),
                    }
                }
                RuleAction::AppStopped { app, reason } => {
                    let msg = with_hint(app_stopped_message(&app, &reason, lang), hint.as_deref());
                    let notified = notify_child(&control, &msg, lang).await;
                    // Recorded whether or not the notice was delivered, and that is the one place
                    // this deliberately differs from `TimeWarning` above.
                    //
                    // A countdown the OS refused is a countdown that did not happen — logging it
                    // would tell a parent the child was warned when they were not, which is why
                    // that arm records only on delivery. An app being *killed* happened either
                    // way: the window closed, the child saw it close, and the parent's question
                    // is "did my rule fire", not "was a popup shown". So the line goes in
                    // regardless and carries `notified`, which answers the second question
                    // without letting it swallow the first.
                    usage_log.record(
                        "app_stopped",
                        serde_json::json!({
                            "app": app,
                            "reason": reason.tag(),
                            "limit_mins": reason.limit_mins(),
                            "group": reason.group(),
                            "notified": notified,
                        }),
                    );
                }
                RuleAction::Warn => has_warn = true,
                RuleAction::LockWarning => {
                    notify_child(
                        &control,
                        &with_hint(lock_warning_message(rules.warn_secs, lang), hint.as_deref()),
                        lang,
                    )
                    .await;
                }
                RuleAction::TimeWarning(mins) => {
                    // Record the heads-up only if the OS actually took the message. A countdown
                    // the child never saw must not look, in the history, like one they did.
                    let msg = with_hint(budget_countdown_message(mins, lang), hint.as_deref());
                    if notify_child(&control, &msg, lang).await {
                        usage_log.record(
                            "budget_countdown",
                            serde_json::json!({
                                "minutes_remaining": mins,
                                "minutes_used": used_mins,
                                "budget": budget,
                            }),
                        );
                    }
                }
                RuleAction::LimitWarning { limit, mins } => {
                    // Recorded only if the OS took the message, for `TimeWarning`'s reason. The
                    // row names the limit as the child was told it, with `StopReason`'s tag, so a
                    // warning and the closing that follows it read in the history as one limit.
                    let msg = with_hint(limit_warning_message(&limit, mins, lang), hint.as_deref());
                    if notify_child(&control, &msg, lang).await {
                        usage_log.record(
                            "app_countdown",
                            serde_json::json!({
                                "limit": limit.name(),
                                "reason": limit.tag(),
                                "minutes_remaining": mins,
                                "limit_mins": limit.limit_mins(),
                                "closes": limit.closes(),
                            }),
                        );
                    }
                }
            }
        }

        // Warn action: notify on the rising edge, so a Warn-mode limit isn't a silent surprise.
        // (The Lock grace notice is `RuleAction::LockWarning`, handled in the loop above; Shutdown
        // already shows Windows' own countdown, so it isn't doubled up.) Checked before the
        // `log_transition` calls below, which flip `warning`.
        if has_warn && !warning {
            let msg = with_hint(limit_reached_message(lang).to_string(), hint.as_deref());
            notify_child(&control, &msg, lang).await;
        }

        // Log budget events once per episode (on the transition into enforcement).
        log_transition(
            &usage_log,
            "budget_lock",
            has_lock,
            &mut locking,
            used_mins,
            budget,
        );
        log_transition(
            &usage_log,
            "budget_shutdown",
            has_shutdown,
            &mut shutting,
            used_mins,
            budget,
        );
        log_transition(
            &usage_log,
            "budget_warn",
            has_warn,
            &mut warning,
            used_mins,
            budget,
        );

        // Cancel a budget shutdown we scheduled once it's no longer warranted — chiefly when the
        // parent grants more time, lifting the child back under budget. The trigger is the budget
        // itself (`shutdown_wanted`), not the countdown deadline: merely locking the screen or
        // stepping away while still over budget must NOT rescue an in-flight shutdown.
        // `Rules::spent_today`, the same question `api::preview_rules` asks before a save, so the
        // two cannot disagree about whether today is over: an unlimited day never is, and the
        // boundary is `>=` in seconds, as in `decide`.
        let over_budget = rules.spent_today(today, adjustments, &enforcer.usage);
        let shutdown_wanted = over_budget && rules.budget_action == EnforceAction::Shutdown;
        prev_shutdown_wanted = maybe_abort_budget_shutdown(
            &control,
            &config,
            &usage_log,
            prev_shutdown_wanted,
            shutdown_wanted,
            serde_json::json!({ "minutes_used": used_mins, "budget": budget }),
        )
        .await;
    }
}

/// Persist the daily tally, but only when it actually changed, and never on the runtime thread.
///
/// Two things were wrong with saving unconditionally every tick, both measured:
///
/// * **It fsyncs.** `write_atomic` calls `sync_all`, which is a durability barrier, not a byte
///   cost — ~3.6ms whether the tally is 76 bytes or 7.6KB. This was the only OS-touching call in
///   the enforcer loop not on the blocking pool, so it parked a whole tokio worker in an
///   uninterruptible device flush 2,880 times a day.
/// * **Most of those writes were identical.** The tally can only change on an active tick or a day
///   rollover; an inactive tick adds zero to every counter and re-serializes the same bytes. On a
///   machine used 4h of a 12h day that is ~67% of writes, and 83% for a service left up.
///
/// The comparison is on the serialized bytes rather than a `dirty` flag deliberately: `accrue`
/// inserts zero-valued entries for newly-seen apps, so a tick with no elapsed time can still
/// change the JSON. A flag would miss that; a content compare cannot.
///
/// The 30-second cadence itself is **not** negotiable — the child is the adversary and a reboot
/// is their tool. At 30s a reboot forfeits at most half a minute of tally and costs more than that
/// in boot time; at five minutes it becomes "reboot, gain five minutes, repeat".
async fn save_tally_if_changed(
    usage: &Usage,
    path: &std::path::Path,
    last_saved: &mut Option<String>,
) {
    let Some(json) = usage.to_json() else { return };
    if last_saved.as_deref() == Some(json.as_str()) {
        return;
    }
    let (target, bytes) = (path.to_path_buf(), json.clone().into_bytes());
    match tokio::task::spawn_blocking(move || crate::config::write_atomic(&target, &bytes)).await {
        Ok(Ok(())) => *last_saved = Some(json),
        // Leave `last_saved` alone on failure, so the next tick retries rather than assuming the
        // bytes reached disk.
        Ok(Err(e)) => tracing::warn!(error = %e, "usage tally save failed"),
        Err(e) => tracing::error!(error = %e, "usage tally save task panicked"),
    }
}

/// Persist the trusted clock's high-water mark when it moves — see [`crate::clock::Mark`].
///
/// Beside [`save_tally_if_changed`] and shaped like it: compared against the last value known to
/// have reached disk, written on the blocking pool, and left to retry next tick on failure. Called
/// before the stand-down check, because the mark is about the machine's clock rather than the
/// child: a household that pauses for a fortnight across a DST change and then reboots must not
/// lose the summer.
async fn save_mark_if_changed(
    mark: Option<crate::clock::Mark>,
    path: &std::path::Path,
    last_saved: &mut Option<crate::clock::Mark>,
) {
    let Some(mark) = mark else { return };
    if *last_saved == Some(mark) {
        return;
    }
    let target = path.to_path_buf();
    match tokio::task::spawn_blocking(move || crate::clock::save_mark(&target, mark)).await {
        Ok(Ok(())) => *last_saved = Some(mark),
        Ok(Err(e)) => tracing::warn!(error = %e, "clock mark save failed"),
        Err(e) => tracing::error!(error = %e, "clock mark save task panicked"),
    }
}

/// The screen time a tick charges for `since_last_tick` of wall time: all of it, up to two
/// intervals. The reasoning is at the call in `run_rules_enforcer`; it is a function so the bound
/// can be tested without waiting out a real stall, which is why the bound had no test before.
fn chargeable(since_last_tick: Duration) -> Duration {
    since_last_tick.min(CHECK_INTERVAL * 2)
}

/// Whether the rules enforcer should cancel a pending OS shutdown *it* previously scheduled.
/// True only on the falling edge of "a budget shutdown is wanted" (e.g. a grant lifted the child
/// back under budget, or the action changed) AND when curfew isn't itself calling for a shutdown
/// — so curfew remains the sole authority over the single OS pending-shutdown slot (the reason
/// [`RuleAction`] has no abort variant). Pure, so the coordination rule is unit-tested.
fn should_abort_budget_shutdown(prev_wanted: bool, now_wanted: bool, curfew_active: bool) -> bool {
    prev_wanted && !now_wanted && !curfew_active
}

/// Cancel a budget shutdown the enforcer previously scheduled when it's no longer wanted this
/// tick (grant lifted the child back under budget, rules paused/cleared, or the action changed)
/// and curfew isn't itself calling for one. Returns `now_wanted` to carry into the next tick.
/// Shared by the normal path and the paused/idle path so the abort behavior lives in one place;
/// curfew is read only on the potential falling edge.
async fn maybe_abort_budget_shutdown(
    control: &Arc<dyn SystemControl>,
    config: &Arc<RwLock<Config>>,
    usage_log: &crate::usage::UsageLog,
    prev_wanted: bool,
    now_wanted: bool,
    detail: serde_json::Value,
) -> bool {
    let curfew_active = if prev_wanted && !now_wanted {
        let guard = crate::state::recover_read(config);
        guard.curfew.enabled && guard.curfew.is_active_now()
    } else {
        false
    };
    if should_abort_budget_shutdown(prev_wanted, now_wanted, curfew_active) {
        let control = control.clone();
        match tokio::task::spawn_blocking(move || control.abort_shutdown()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(error = %e, "failed to abort budget shutdown"),
            // A panicked worker means the abort did NOT happen and the machine will power off
            // anyway. This arm used to be absent, so that outcome was silent.
            Err(e) => tracing::error!(error = %e, "budget shutdown abort task panicked"),
        }
        usage_log.record("budget_shutdown_aborted", detail);
    }
    now_wanted
}

/// "Need more? <url>", or `None` when asking cannot help.
///
/// The child is sitting at the machine, so **`localhost`** is the right address for them: it needs
/// no DHCP lease, no name resolution, and no knowledge of what the PC is called. It is also a SAN
/// on the certificate `install` generates and is admitted by the LAN gate as loopback, so the page
/// actually opens. The hostname and LAN IP that `install` prints are for the *parent's* phone,
/// which is a different problem.
///
/// The port comes from the live config rather than the 8443 default, because `install --port N`
/// moves it and a wrong port here is worse than no address at all.
///
/// **`None` while a curfew window is open**, which is the half worth the sentence. A grant cannot
/// move bedtime — `curfew.rs` never reads `Config::extra` — so printing "ask for more time" to a
/// child whose machine is already shutting down for the night promises something the system cannot
/// deliver, and the parent would then have to be the one to say no. This is the same rule
/// `api::grant_shadowed_by_curfew` applies at the other end of the same conversation.
///
/// Only *while the window is open*, deliberately. If bedtime is twenty minutes out and screen time
/// runs out now, asking is still worth doing — they would get the minutes until bedtime. Silence
/// there would be over-correction.
fn ask_hint(port: u16, lang: Language, curfew_active: bool) -> Option<String> {
    if curfew_active {
        return None;
    }
    Some(match lang {
        Language::En => format!("Need more? https://localhost:{port}/ask"),
        Language::Nl => format!("Meer nodig? https://localhost:{port}/ask"),
        Language::Tr => format!("Daha fazla mı lazım? https://localhost:{port}/ask"),
    })
}

/// Append the hint on its own line, when there is one.
fn with_hint(body: String, hint: Option<&str>) -> String {
    match hint {
        Some(h) => format!("{body}\n{h}"),
        None => body,
    }
}

/// "The machine is about to lock", with its countdown. Child-facing.
fn lock_warning_message(secs: u32, lang: Language) -> String {
    match lang {
        Language::En => format!("Screen time is up. This computer will lock in {secs} seconds."),
        Language::Nl => {
            format!("Je schermtijd is op. Deze computer gaat over {secs} seconden op slot.")
        }
        Language::Tr => {
            format!("Ekran süren doldu. Bu bilgisayar {secs} saniye içinde kilitlenecek.")
        }
    }
}

/// "You are out of time", shown once when the budget runs out. Child-facing.
fn limit_reached_message(lang: Language) -> &'static str {
    match lang {
        Language::En => "You've reached today's screen-time limit.",
        Language::Nl => "Je hebt je schermtijd voor vandaag opgebruikt.",
        Language::Tr => "Bugünkü ekran süreni doldurdun.",
    }
}

/// What the child is told when a rule closes an app. Child-facing.
///
/// Names the app in every variant, because the whole defect this closes is a window disappearing
/// with nothing to attach the cause to. The `GroupPool` wording leads with the **group** and
/// mentions the app second, mirroring where the limit actually lives.
///
/// A function per the convention `tests/translated_strings.rs` enforces: the two strings that were
/// never translated in this crate were the two built as bare literals, so the function is not
/// ceremony — it is the thing that makes the Dutch version exist and stay tested.
fn app_stopped_message(app: &str, reason: &StopReason, lang: Language) -> String {
    match (lang, reason) {
        (Language::En, StopReason::Blocked) => format!("{app} is blocked, so it was closed."),
        (Language::En, StopReason::AppLimit { limit_mins }) => {
            format!("{app} has used its {limit_mins} minutes for today, so it was closed.")
        }
        (Language::En, StopReason::GroupPool { group, limit_mins }) => {
            format!("{group} has used its {limit_mins} minutes for today, so {app} was closed.")
        }
        (Language::Nl, StopReason::Blocked) => {
            format!("{app} is geblokkeerd en is daarom gesloten.")
        }
        (Language::Nl, StopReason::AppLimit { limit_mins }) => {
            format!("{app} heeft de {limit_mins} minuten voor vandaag opgebruikt en is gesloten.")
        }
        (Language::Nl, StopReason::GroupPool { group, limit_mins }) => format!(
            "{group} heeft de {limit_mins} minuten voor vandaag opgebruikt, dus {app} is gesloten."
        ),
        (Language::Tr, StopReason::Blocked) => {
            format!("{app} engelli olduğu için kapatıldı.")
        }
        (Language::Tr, StopReason::AppLimit { limit_mins }) => {
            format!("{app} bugünkü {limit_mins} dakikasını doldurdu, bu yüzden kapatıldı.")
        }
        (Language::Tr, StopReason::GroupPool { group, limit_mins }) => {
            format!("{group} bugünkü {limit_mins} dakikasını doldurdu, bu yüzden {app} kapatıldı.")
        }
    }
}

/// The heads-up before a limit closes apps: `mins` are left of `limit`. Child-facing.
///
/// It keeps `budget_countdown_message`'s shape, for its reasons: from 5 down it says to save,
/// 1 is short and urgent, and the 1/5/rest split keeps the Dutch singular. A `*` limit or a group
/// adds which open apps will close, because the name the parent gave it is not the name of the
/// window the child is in.
fn limit_warning_message(limit: &WarnedLimit, mins: u32, lang: Language) -> String {
    let n = limit.name();
    let body = match (lang, mins) {
        (Language::En, 1) => format!("{n}: 1 minute left!"),
        (Language::En, 2..=5) => format!("{n}: {mins} minutes left today — good time to save."),
        (Language::En, m) => format!("{n}: {m} minutes left today."),
        (Language::Nl, 1) => format!("{n}: nog 1 minuut!"),
        (Language::Nl, 2..=5) => format!("{n}: nog {mins} minuten — sla je werk even op."),
        (Language::Nl, m) => format!("{n}: nog {m} minuten vandaag."),
        (Language::Tr, 1) => format!("{n}: 1 dakika kaldı!"),
        (Language::Tr, 2..=5) => {
            format!("{n}: {mins} dakika kaldı — işini kaydetmek için iyi bir zaman.")
        }
        (Language::Tr, m) => format!("{n}: bugün {m} dakika kaldı."),
    };
    let closes = match limit {
        WarnedLimit::App { .. } => return body,
        WarnedLimit::Pattern { closes, .. } | WarnedLimit::Group { closes, .. } => closes,
    };
    let list = spoken_list(closes, lang);
    let then = match (lang, closes.len()) {
        (Language::En, 1) => format!("Then {list} closes."),
        (Language::En, _) => format!("Then {list} close."),
        (Language::Nl, 1) => format!("Daarna gaat {list} dicht."),
        (Language::Nl, _) => format!("Daarna gaan {list} dicht."),
        (Language::Tr, _) => format!("Sonra {list} kapanacak."),
    };
    format!("{body} {then}")
}

/// `names` as said aloud: commas, and the language's "and" before the last.
fn spoken_list(names: &[String], lang: Language) -> String {
    let and = match lang {
        Language::En => " and ",
        Language::Nl => " en ",
        Language::Tr => " ve ",
    };
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{}{and}{last}", rest.join(", ")),
    }
}

/// The reason Windows shows in its own shutdown dialog when the budget runs out. Child-facing.
///
/// A function rather than the literal it replaced, which is the whole point: every other string
/// the child reads is built by one of these and guarded by a test that walks `Language::ALL`, so
/// the one string that had no function was the one string that was never translated. Reusing the
/// exact opening of [`lock_warning_message`] is deliberate — the two are alternative endings to
/// the same sentence, chosen by `budget_action`, and a child who has seen one should recognise
/// the other.
fn shutdown_message(lang: Language) -> &'static str {
    match lang {
        Language::En => "Screen time is up — this computer is shutting down.",
        Language::Nl => "Je schermtijd is op — deze computer wordt afgesloten.",
        Language::Tr => "Ekran süren doldu — bu bilgisayar kapanıyor.",
    }
}

/// What the child is told as time runs out, `mins` being what
/// [`crate::countdown::Countdown::observe`] announced: a threshold, or fewer minutes when a limit
/// was lowered past one. From 5 down it says to save; 1 is named outright, which keeps it singular.
fn budget_countdown_message(mins: u32, lang: Language) -> String {
    match (lang, mins) {
        (Language::En, 1) => "1 minute of screen time left!".to_string(),
        (Language::En, 2..=5) => format!("{mins} minutes of screen time left — good time to save."),
        (Language::En, m) => format!("{m} minutes of screen time left today."),
        // See the note in `curfew::bedtime_message`: the 1/5/rest shape survives into Dutch
        // because minuut/minuten splits where minute/minutes does.
        (Language::Nl, 1) => "Nog 1 minuut schermtijd!".to_string(),
        (Language::Nl, 2..=5) => format!("Nog {mins} minuten schermtijd — sla je werk even op."),
        (Language::Nl, m) => format!("Nog {m} minuten schermtijd vandaag."),
        // Turkish does NOT need the 1/5/rest split for grammar the way the note above describes
        // for Dutch: a numeral leaves the noun singular, so "1 dakika" and "20 dakika" both take
        // the same word. The three arms survive only because the wording differs — the exclamation
        // at one minute, the save-your-work hint at five — which is a style choice this language
        // shares rather than a plural rule it is forced into.
        (Language::Tr, 1) => "1 dakika ekran süren kaldı!".to_string(),
        (Language::Tr, 2..=5) => {
            format!("{mins} dakika ekran süren kaldı — işini kaydetmek için iyi bir zaman.")
        }
        (Language::Tr, m) => format!("Bugün {m} dakika ekran süren kaldı."),
    }
}

/// Record an event on the rising edge of `active`, tracked via `state`.
fn log_transition(
    usage_log: &crate::usage::UsageLog,
    event: &str,
    active: bool,
    state: &mut bool,
    used_mins: u32,
    budget: u32,
) {
    if active && !*state {
        usage_log.record(
            event,
            serde_json::json!({ "minutes_used": used_mins, "budget": budget }),
        );
    }
    *state = active;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock mark reaches disk when it changes and only then — proved by deleting the file
    /// between calls, so a rewrite of unchanged bytes would show up as the file coming back.
    #[tokio::test]
    async fn the_clock_mark_is_written_when_it_changes_and_not_otherwise() {
        use crate::clock::{Mark, load_mark};
        let dir = crate::testutil::ScratchDir::new("rules-clock-mark");
        let path = dir.join("clock.json");
        let mut last = None;

        save_mark_if_changed(None, &path, &mut last).await;
        assert!(!path.exists(), "no anchor, no file");

        let winter = Mark {
            anchor_mins: 60,
            high_water_mins: 60,
        };
        save_mark_if_changed(Some(winter), &path, &mut last).await;
        assert_eq!(load_mark(&path), Some(winter));

        std::fs::remove_file(&path).unwrap();
        save_mark_if_changed(Some(winter), &path, &mut last).await;
        assert!(
            !path.exists(),
            "unchanged bytes are not rewritten every thirty seconds"
        );

        let summer = Mark {
            high_water_mins: 120,
            ..winter
        };
        save_mark_if_changed(Some(summer), &path, &mut last).await;
        assert_eq!(
            load_mark(&path),
            Some(summer),
            "a raised mark is written at once"
        );
    }

    fn proc(pid: u32, name: &str) -> RunningProcess {
        RunningProcess {
            pid,
            name: name.into(),
        }
    }

    /// The announcement that now accompanies a kill. Spelled once so the five call sites below
    /// read as "kill, and tell them why" rather than as struct literals.
    fn stopped(app: &str, reason: StopReason) -> RuleAction {
        RuleAction::AppStopped {
            app: app.into(),
            reason,
        }
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 7, 9).unwrap()
    }

    /// The report's period for the day before `today`: where a row just rolled over is read back.
    fn yesterday(today: NaiveDate) -> crate::screentime::Period {
        let day = today.pred_opt().expect("a representable day before");
        crate::screentime::Period::containing(crate::screentime::PeriodKind::Day, day, today)
            .expect("a representable period")
    }

    const TICK: Duration = Duration::from_secs(30);
    const SLACK: Duration = Duration::from_secs(30);
    const WARN: Duration = Duration::from_secs(60);

    /// A `Tick` at `now` with `extra` granted minutes and the fixed test day/intervals. Active
    /// (a user is at the machine) — the common case for these tests.
    fn tk(now: Instant, extra: u32) -> Tick {
        tk_active(now, extra, true)
    }

    /// Like [`tk`], but lets a test set whether the machine is actively in use this tick.
    fn tk_active(now: Instant, extra: u32, active: bool) -> Tick {
        Tick {
            now,
            today: day(),
            hour: 12,
            interval: TICK,
            warn: WARN,
            slack: SLACK,
            adjustments: Adjustments::new(extra, None),
            active,
            web: BTreeMap::new(),
            child_processes: None,
            check_programs: BTreeSet::new(),
            coming_budgets: Vec::new(),
            bedtime_in: None,
        }
    }

    /// `Rules::default()` (fresh install) and a config that omits the fields (upgrade) must agree.
    /// They didn't: `Default` hardcoded `warn_secs: 0` while serde applied 60, so a brand-new
    /// install locked the child's screen with no warning while an upgraded one warned for 60s.
    /// No string in a rule may be longer than [`MAX_RULE_NAME`], and the bound is checked at the
    /// door rather than left to the config file.
    ///
    /// `validate` bounded the *count* of entries and every minute value, and nothing at all bounded
    /// the strings — so a blocklist entry, an app-limit key, a group name or a group member could be
    /// any length a parent could paste, and it would be stored. Parent-supplied, so the risk is a
    /// config file that grows rather than an attack; "the parent can make the config arbitrarily
    /// large" is still not a property anyone chose. Both sides of the bound, because a limit tested
    /// only from above is half a test.
    #[test]
    fn no_string_in_a_rule_may_be_longer_than_the_bound() {
        let long = "x".repeat(MAX_RULE_NAME + 1);
        let exact = "x".repeat(MAX_RULE_NAME);

        let with_blocklist = |name: &str| Rules {
            blocklist: vec![name.to_string()],
            ..Rules::default()
        };
        assert!(
            with_blocklist(&long).validate().is_err(),
            "a blocked app name"
        );
        assert!(
            with_blocklist(&exact).validate().is_ok(),
            "exactly the bound is allowed"
        );

        let with_limit = |name: &str| {
            let mut rules = Rules::default();
            rules.app_limits.insert(name.to_string(), 30);
            rules
        };
        assert!(
            with_limit(&long).validate().is_err(),
            "a per-app limit's key"
        );
        assert!(with_limit(&exact).validate().is_ok());

        let with_group = |name: &str, app: &str| Rules {
            app_groups: vec![AppGroup {
                name: name.to_string(),
                apps: vec![app.to_string()],
                words: Vec::new(),
                limit_mins: 30,
            }],
            ..Rules::default()
        };
        assert!(
            with_group(&long, "a.exe").validate().is_err(),
            "a group's name"
        );
        assert!(
            with_group("Games", &long).validate().is_err(),
            "a group member"
        );
        assert!(with_group(&exact, &exact).validate().is_ok());

        // Counted in characters, not bytes, like every other length bound here — a parent naming an
        // app in Dutch or Turkish is measured the way they read it.
        assert!(
            with_blocklist(&"é".repeat(MAX_RULE_NAME))
                .validate()
                .is_ok(),
            "multi-byte characters at the bound are still at the bound"
        );
    }

    #[test]
    fn fresh_install_defaults_match_serde_defaults() {
        let fresh = Rules::default();
        let upgraded: Rules = serde_json::from_str("{}").expect("empty rules object");

        assert_eq!(
            fresh.warn_secs, upgraded.warn_secs,
            "a fresh install and an upgraded config must get the same warning grace"
        );
        assert!(
            fresh.warn_secs > 0,
            "the child must get some warning before the screen locks"
        );
        // Guard the whole struct, so any future field added with a `#[serde(default = ...)]`
        // that Default forgets to mirror fails here rather than on someone's kid's laptop.
        // Compared as JSON because `Rules` intentionally doesn't derive `PartialEq`.
        assert_eq!(
            serde_json::to_value(&fresh).unwrap(),
            serde_json::to_value(&upgraded).unwrap()
        );
    }

    /// A tally written before foreground tracking existed must still load. Failing this bricks
    /// the enforcer on upgrade: `load_or_default` swallows the parse error and silently returns a
    /// zeroed tally, handing the child a fresh budget on the day of the update.
    #[test]
    fn a_tally_written_before_foreground_tracking_still_loads() {
        let legacy = r#"{"day":null,"total_secs":120,"per_app_secs":{"roblox.exe":60}}"#;
        let u: Usage =
            serde_json::from_str(legacy).expect("a pre-foreground tally must still load");
        assert_eq!(u.total_secs, 120);
        assert_eq!(u.per_app_secs.get("roblox.exe"), Some(&60));
        assert!(
            u.foreground_secs.is_empty(),
            "an absent field means no focus data, not zero focus"
        );
    }

    /// The whole safety argument for this feature in one test.
    ///
    /// Foreground figures come from a process running as the child, so they are attacker-chosen.
    /// They are for the report only — no enforcement path may read them. If this ever fails, a
    /// child can either free themselves from a limit or lock themselves out of the machine by
    /// lying to the watcher.
    #[test]
    fn foreground_time_cannot_trigger_a_per_app_limit() {
        let rules = Rules {
            app_limits: [("game.exe".to_string(), 1u32)].into_iter().collect(),
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        // A wildly-inflated focus figure for the very app that has a limit.
        e.usage
            .foreground_secs
            .insert("game.exe".to_string(), 99_999);

        let actions = e.decide(&rules, &[proc(1, "game.exe")], tk(Instant::now(), 0));

        assert!(
            !actions.iter().any(|a| matches!(a, RuleAction::Kill(_))),
            "enforcement must read running time, never focused time"
        );
    }

    /// The map that is actually saved, not just the report that reaches it.
    ///
    /// `clamp` bounds a single report, and `page_secs` is re-capped here because forty *different*
    /// titles a tick still reaches thousands by bedtime. `foreground_secs` had the same exposure
    /// and no cap: this map is persisted to disk every tick and folded into the daily rollup, so
    /// unbounded growth here is unbounded growth on disk.
    #[test]
    fn a_days_worth_of_forged_app_names_cannot_grow_the_stored_tally() {
        let mut e = RulesEnforcer::new(Usage::default());

        // 200 ticks, each naming thirty executables nobody has installed.
        for tick in 0..200u64 {
            let mut sample = crate::foreground::Sample::default();
            for i in 0..30u64 {
                sample.apps.insert(format!("app{tick}-{i}.exe"), 1);
            }
            e.record_foreground(sample, Duration::from_secs(30));
        }

        assert!(
            e.usage.foreground_secs.len() <= crate::foreground::MAX_APPS,
            "stored tally grew to {} apps, cap is {}",
            e.usage.foreground_secs.len(),
            crate::foreground::MAX_APPS
        );
    }

    /// The cap has to cost the flood, not the measurement. An app with real hours behind it
    /// outweighs any number of one-second forgeries, so it survives being buried in them.
    #[test]
    fn a_forged_flood_does_not_evict_a_genuinely_used_app() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mut real = crate::foreground::Sample::default();
        real.apps.insert("roblox.exe".to_string(), 30);
        e.record_foreground(real, Duration::from_secs(30));

        for tick in 0..200u64 {
            let mut sample = crate::foreground::Sample::default();
            for i in 0..30u64 {
                sample.apps.insert(format!("app{tick}-{i}.exe"), 1);
            }
            e.record_foreground(sample, Duration::from_secs(30));
        }

        assert_eq!(
            e.usage.foreground_secs.get("roblox.exe"),
            Some(&30),
            "real measured time must outlast the flood it is buried in"
        );
    }

    /// The security boundary for watcher input, pinned.
    ///
    /// The figures arrive from a process running as the child, so a report claiming more time than
    /// the tick actually lasted must be scaled down before it reaches a tally the parent reads.
    /// Skipping the clamp here is invisible — the number simply looks large.
    #[test]
    fn a_forged_report_is_bounded_before_it_reaches_the_tally() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mut sample = crate::foreground::Sample::default();
        for i in 0..20 {
            sample.apps.insert(format!("app{i}.exe"), 30);
        }

        e.record_foreground(sample, Duration::from_secs(30));

        let total: u64 = e.usage.foreground_secs.values().sum();
        assert!(
            total <= 30,
            "20 apps each claiming the full tick must not sum to 600s, got {total}"
        );
    }

    /// Keys are normalised on the way in, so the watcher cannot split one app across two rows by
    /// sending a differently-cased name than the enforcement tally uses.
    #[test]
    fn watcher_keys_are_normalised_on_ingest() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mut sample = crate::foreground::Sample::default();
        sample.apps.insert("  Roblox.EXE  ".to_string(), 10);

        e.record_foreground(sample, Duration::from_secs(30));

        assert_eq!(e.usage.foreground_secs.get("roblox.exe"), Some(&10));
        assert_eq!(
            e.usage.foreground_secs.len(),
            1,
            "no second casing survives"
        );
    }

    /// The day-level cap, not just the per-report one. Forty *different* titles every tick would
    /// otherwise reach thousands by bedtime in a map that is persisted and rolled up.
    #[test]
    fn page_titles_stay_capped_across_a_whole_day() {
        let mut e = RulesEnforcer::new(Usage::default());
        for tick in 0..50 {
            let mut sample = crate::foreground::Sample::default();
            for i in 0..40 {
                sample.pages.insert(format!("tick {tick} page {i}"), 1);
            }
            e.record_foreground(sample, Duration::from_secs(30));
        }

        assert!(
            e.usage.page_secs.len() <= crate::foreground::MAX_PAGES,
            "day-level cap failed: {} titles stored",
            e.usage.page_secs.len()
        );
    }

    /// A blank app name from the watcher must not become a row in the parent's report.
    ///
    /// Report-only, so unlike the blocklist and per-app cases this one cannot kill anything — but
    /// it arrives over the same pipe from the same process running as the child, and it is the
    /// last place in the crate that turns a name into a key without asking whether the name is
    /// one. `top_by_minutes` shows the heaviest entries, so a blank key with hours against it
    /// takes the top row of "what has he actually been doing" and says nothing.
    ///
    /// `pages` deliberately gets no equivalent filter: titles are display text rather than keys,
    /// a window genuinely may have no title, and `MAX_PAGES` already bounds them.
    #[test]
    fn a_blank_app_name_from_the_watcher_is_not_a_row() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mut sample = crate::foreground::Sample::default();
        sample.apps.insert("   ".into(), 10);
        sample.apps.insert("Roblox.exe".into(), 10);

        e.record_foreground(sample, Duration::from_secs(30));

        assert_eq!(
            e.usage.foreground_secs.keys().collect::<Vec<_>>(),
            vec!["roblox.exe"],
            "only names that name something belong in the report"
        );
    }

    /// Page titles are display text, not match keys — lowercasing them would render "Roblox" as
    /// "roblox" for no benefit.
    #[test]
    fn page_titles_keep_their_original_case() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mut sample = crate::foreground::Sample::default();
        sample.pages.insert("Roblox".to_string(), 10);

        e.record_foreground(sample, Duration::from_secs(30));

        assert_eq!(e.usage.page_secs.get("Roblox"), Some(&10));
    }

    /// Both numbers survive into the stored row, under distinct keys.
    #[test]
    fn the_rollup_row_carries_focused_minutes_beside_running_minutes() {
        let running: BTreeMap<String, u64> = [("roblox.exe".to_string(), 3600)].into();
        let focused: BTreeMap<String, u64> = [("roblox.exe".to_string(), 2400)].into();

        let row = rollup_row(
            &PreRollover {
                total_secs: 3600,
                per_app_secs: running.clone(),
                foreground_secs: focused.clone(),
                ..Default::default()
            },
            day(),
            Some(180),
        );

        assert_eq!(
            row["apps"]["roblox.exe"], 60,
            "60 minutes with the app open"
        );
        assert_eq!(
            row["focused"]["roblox.exe"], 40,
            "40 of those minutes actually looking at it"
        );
    }

    /// Regression: budget arithmetic must saturate, not wrap.
    ///
    /// Release builds don't check overflow, so `daily_budget_mins: u32::MAX` plus a single granted
    /// minute used to wrap to 0 — inverting enforcement (unlimited becomes instantly-over) with no
    /// error anywhere. `validate` now rejects such a value up front, but the arithmetic must be
    /// safe regardless, since a config can be hand-edited past validation.
    /// The gate is a **ceiling on the base**, and granted extra is added after it.
    ///
    /// Both orderings are asserted because both are a one-character edit away from a rule the
    /// household did not ask for: `min` over the sum would let a plugin swallow a parent's grant,
    /// and ignoring the cap on an unlimited day would make the feature silently do nothing for a
    /// household that set no daily limit.
    #[test]
    fn a_gate_caps_the_base_and_never_the_parents_own_minutes() {
        let day = day();
        let rules = Rules {
            daily_budget_mins: 120,
            ..Default::default()
        };
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(0, None)),
            120,
            "no gate, no change: this is every household that has installed nothing"
        );
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(0, Some(35))),
            35,
            "the gate binds"
        );
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(30, Some(35))),
            65,
            "a parent's 30 minutes reach a gated child in full — 35 + 30, never min(150, 35)"
        );
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(0, Some(200))),
            120,
            "a ceiling above the day's limit does not raise it: this caps, it does not grant"
        );
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(0, Some(120))),
            120,
            "exactly at the limit is the limit, from either side"
        );

        // An unlimited day is still gated. A household that sets no daily limit but installs a
        // practice gate has expressed its rule exactly once, and reading "no base, so nothing to
        // cap" would throw that away.
        let unlimited = Rules::default();
        assert_eq!(
            unlimited.daily_budget_mins, 0,
            "the fixture must be the unlimited one"
        );
        assert_eq!(
            unlimited.effective_budget_mins(day, Adjustments::new(0, None)),
            0,
            "unlimited and ungated is still unlimited"
        );
        assert_eq!(
            unlimited.effective_budget_mins(day, Adjustments::new(0, Some(35))),
            35,
            "unlimited but gated is the gate"
        );
        assert_eq!(
            unlimited.effective_budget_mins(day, Adjustments::new(30, Some(35))),
            65,
            "and a grant still reaches him there"
        );
    }

    #[test]
    fn budget_math_saturates_instead_of_wrapping() {
        let rules = Rules {
            daily_budget_mins: u32::MAX,
            ..Default::default()
        };
        let day = day();
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(1, None)),
            u32::MAX,
            "a huge budget plus a grant must saturate, never wrap to a small number"
        );
        assert_eq!(
            rules.effective_budget_mins(day, Adjustments::new(1, Some(u32::MAX))),
            u32::MAX,
            "and a hand-edited gate allowance at the top of the range saturates the same way, \
             rather than wrapping to a ceiling that locks the child out"
        );

        // And the validator refuses it before it can be stored.
        assert!(
            rules.validate().is_err(),
            "an absurd budget must be rejected"
        );

        // A grant on top of a near-max stored grant must not wrap either.
        let mut grant = crate::config::DailyGrant::default();
        grant.add(day, u32::MAX);
        grant.add(day, 60);
        assert_eq!(grant.for_day(day), u32::MAX);
    }

    /// A parent pushing bedtime back must be told when screen time will stop the child anyway.
    ///
    /// The mirror of `curfew::a_grant_that_runs_into_the_window_is_reported`: the two limits are
    /// independent in both directions, and the bedtime control shipped warning about neither.
    #[test]
    fn the_budget_shadows_an_extension_that_outlasts_the_remaining_screen_time() {
        let day = day();
        let spent = |mins: u64| Usage {
            day: Some(day),
            total_secs: mins * 60,
            ..Default::default()
        };
        let rules = budget(60);

        // Nothing left: the extension buys the child no screen time at all.
        assert_eq!(
            rules.budget_cuts_extension_short(day, Adjustments::new(0, None), &spent(60), 30),
            Some(0),
            "an extension granted after the budget is spent changes nothing, and saying so is the \
             whole point"
        );
        // Some left, but less than the extension.
        assert_eq!(
            rules.budget_cuts_extension_short(day, Adjustments::new(0, None), &spent(50), 30),
            Some(10)
        );
        // Exactly enough left is enough. `remaining < minutes` turned into `<=` warned a parent
        // here that the extension was cut short (`O109`).
        assert_eq!(
            rules.budget_cuts_extension_short(day, Adjustments::new(0, None), &spent(30), 30),
            None
        );
        // Enough left to cover it — nothing to say.
        assert_eq!(
            rules.budget_cuts_extension_short(day, Adjustments::new(0, None), &spent(20), 30),
            None
        );
        // The grant is counted, so bonus time already given must not be reported as missing.
        assert_eq!(
            rules.budget_cuts_extension_short(day, Adjustments::new(45, None), &spent(50), 30),
            None,
            "60 + 45 granted, 50 used — 55 left, which covers the extension"
        );
    }

    /// The three states in which there is nothing to warn about, kept apart from "no minutes left".
    ///
    /// The zero-budget case is the one that matters: `remaining_mins` returns `None` for it
    /// because it means *no limit is configured*, not *no time remains*. Collapsing those would
    /// tell every household without a screen-time budget that their child was out of time — the
    /// absent-versus-measured-zero confusion this codebase treats as a first-class bug.
    #[test]
    fn a_budget_that_cannot_interrupt_shadows_nothing() {
        let day = day();
        let heavily_used = Usage {
            day: Some(day),
            total_secs: 10 * 3_600,
            ..Default::default()
        };
        let enforcing = Rules {
            enabled: true,
            daily_budget_mins: 60,
            budget_action: EnforceAction::Lock,
            ..Default::default()
        };

        assert_eq!(
            Rules {
                daily_budget_mins: 0,
                ..enforcing.clone()
            }
            .budget_cuts_extension_short(
                day,
                Adjustments::new(0, None),
                &heavily_used,
                30
            ),
            None,
            "no budget means no limit, not a spent one"
        );
        assert_eq!(
            Rules {
                enabled: false,
                ..enforcing.clone()
            }
            .budget_cuts_extension_short(
                day,
                Adjustments::new(0, None),
                &heavily_used,
                30
            ),
            None,
            "paused rules interrupt nobody"
        );
        assert_eq!(
            Rules {
                budget_action: EnforceAction::Warn,
                ..enforcing
            }
            .budget_cuts_extension_short(
                day,
                Adjustments::new(0, None),
                &heavily_used,
                30
            ),
            None,
            "Warn records and never acts, so nothing is cut short"
        );
    }

    /// Whether these rules count today as spent — the question a parent's save is about to answer
    /// for the child, asked before it is saved.
    ///
    /// Both sides of the boundary, because the enforcer's own test is `>=`: a tally exactly at the
    /// limit is spent, one second short of it is not. And the three states that are never spent
    /// whatever the tally, for the reason `a_budget_that_cannot_interrupt_shadows_nothing` gives:
    /// no limit is not a used-up limit, and paused rules count nothing.
    #[test]
    fn a_day_is_spent_from_the_exact_second_the_limit_is_reached() {
        let day = day();
        let used = |secs: u64| Usage {
            day: Some(day),
            total_secs: secs,
            ..Default::default()
        };
        let rules = Rules {
            enabled: true,
            daily_budget_mins: 60,
            budget_action: EnforceAction::Lock,
            ..Default::default()
        };
        let none = Adjustments::new(0, None);

        assert!(
            rules.spent_today(day, none, &used(3_600)),
            "at the limit is spent"
        );
        assert!(
            !rules.spent_today(day, none, &used(3_599)),
            "a second short is not"
        );
        assert!(
            !rules.spent_today(day, Adjustments::new(10, None), &used(3_600)),
            "a grant moves the limit, so the same tally is no longer spent"
        );
        assert!(
            rules.spent_today(day, Adjustments::new(0, Some(30)), &used(1_800)),
            "a practice gate lowers it, so a smaller tally already is"
        );
        assert!(
            !Rules {
                daily_budget_mins: 0,
                ..rules.clone()
            }
            .spent_today(day, none, &used(36_000)),
            "no limit is never spent"
        );
        assert!(
            !Rules {
                enabled: false,
                ..rules.clone()
            }
            .spent_today(day, none, &used(36_000)),
            "paused rules count nothing"
        );
        assert!(
            Rules {
                budget_action: EnforceAction::Warn,
                ..rules
            }
            .spent_today(day, none, &used(3_600)),
            "a warn-only day is spent too; what follows is the caller's question"
        );
    }

    /// Minutes used are seconds over sixty, rounded down, and clamped rather than wrapped.
    ///
    /// Kills `/ 60` turned into `% 60` or `* 60` in `child_status`, which is now this function:
    /// the child's page and the save preview both show the number, and 1,810 seconds is chosen so
    /// the three readings disagree (30, 10, 108,600).
    #[test]
    fn minutes_used_round_down_and_never_wrap() {
        let used = |total_secs: u64| Usage {
            total_secs,
            ..Default::default()
        };
        assert_eq!(used(1_810).used_mins(), 30);
        assert_eq!(
            used(u64::MAX).used_mins(),
            u32::MAX,
            "clamped, never a small wrapped number"
        );
    }

    /// Regression: flipping the timezone must not hand out a fresh budget.
    ///
    /// The attack was four clicks in Settings (changing the *time zone* needs no UAC prompt) between
    /// two zones a day apart: each flip changed the local date, and a date change wipes the whole
    /// tally. Repeatable every 30s, so screen-time limits became advisory. `accounting_day` is the
    /// second line of defence behind the anchored clock — a rollover is honoured at most once per
    /// 12 monotonic hours.
    #[test]
    fn a_flipping_clock_cannot_reset_the_days_tally() {
        let mut e = RulesEnforcer::new(Usage::default());
        let mon = NaiveDate::from_ymd_opt(2026, 8, 10).unwrap();
        let tue = NaiveDate::from_ymd_opt(2026, 8, 11).unwrap();
        let t0 = Instant::now();

        // First tick adopts whatever the clock says, and the first rollover is legitimate.
        assert_eq!(e.accounting_day(mon, t0), mon);
        e.usage.day = Some(mon);
        assert_eq!(e.accounting_day(tue, t0), tue, "the first rollover is real");
        e.usage.day = Some(tue);

        // Now the flip-flop: every further date change within 12h is refused.
        for i in 1..=20 {
            let flip = if i % 2 == 0 { tue } else { mon };
            assert_eq!(
                e.accounting_day(flip, t0 + Duration::from_secs(30 * i as u64)),
                tue,
                "flip {i} must not roll the day over"
            );
        }

        // A genuine next day still works — the guard delays resets, never blocks them — and the gap
        // is twelve hours to the second. The flips above all fall within ten minutes, which a
        // one-hour gap refuses just as well, so `12 * 3600` turned into `12 + 3600` survived them,
        // as did the boundary turned from `<` into `<=` (`O109`). Written out rather than derived
        // from `MIN_RESET_GAP`, so a mutated constant cannot agree with itself. A refused date
        // leaves the last reset where it was, so the flips do not move this deadline.
        let twelve_hours = Duration::from_secs(12 * 3600);
        assert_eq!(
            e.accounting_day(mon, t0 + twelve_hours - Duration::from_secs(1)),
            tue,
            "a second short of twelve hours is still refused"
        );
        assert_eq!(
            e.accounting_day(mon, t0 + twelve_hours),
            mon,
            "twelve hours on, a real rollover must be honoured"
        );
    }

    #[test]
    fn accrue_adds_and_resets_on_new_day() {
        let mut u = Usage::default();
        let targets = Targets {
            app_limits: [("game.exe".into(), 30)].into(),
            ..Default::default()
        };
        let running: BTreeSet<String> = ["game.exe".into()].into();
        u.accrue(day(), 30, &running, &targets);
        u.accrue(day(), 30, &running, &targets);
        assert_eq!(u.total_secs, 60);
        assert_eq!(u.per_app_secs["game.exe"], 60);
        // New day → reset.
        let next = NaiveDate::from_ymd_opt(2026, 7, 10).unwrap();
        u.accrue(next, 30, &running, &targets);
        assert_eq!(u.total_secs, 30);
        assert_eq!(u.per_app_secs["game.exe"], 30);
    }

    /// The hours the day was spread over, for the Activity card's Day chart. An hour past 23
    /// cannot come from a clock, and indexing with it would panic the enforcer, so it is dropped.
    #[test]
    fn count_hour_adds_to_its_hour_and_ignores_an_hour_past_23() {
        let mut u = Usage::default();
        u.count_hour(23, 30);
        assert_eq!(u.hour_secs[23], 30);
        u.count_hour(24, 30);
        assert_eq!(
            u.hour_secs.iter().sum::<u64>(),
            30,
            "hour 24 must be dropped"
        );
        u.count_hour(23, 30);
        assert_eq!(u.hour_secs[23], 60, "an hour's seconds accumulate");
    }

    /// Hours belong to the day they were counted on: the first tick after midnight starts hour 0
    /// of a fresh day rather than adding to yesterday's evening.
    #[test]
    fn the_hours_reset_with_the_day() {
        let mut u = Usage::default();
        u.accrue(day(), 30, &BTreeSet::new(), &Targets::default());
        u.count_hour(5, 60);
        let next = day().succ_opt().expect("a representable next day");
        u.accrue(next, 30, &BTreeSet::new(), &Targets::default());
        u.count_hour(0, 30);
        assert_eq!(u.hour_secs[5], 0, "yesterday's hours must not carry over");
        assert_eq!(u.hour_secs[0], 30);
    }

    /// A tally saved by a build that had no hours must still load. Failing to parse would hand
    /// the child a zeroed budget on upgrade day, the trap `foreground_secs` documents.
    #[test]
    fn a_tally_written_before_hours_existed_still_parses() {
        let u: Usage =
            serde_json::from_str(r#"{"day":"2026-12-01","total_secs":120,"per_app_secs":{}}"#)
                .expect("an old tally parses");
        assert_eq!(u.hour_secs, [0; 24]);
        assert_eq!(u.total_secs, 120);
    }

    /// Hours are counted from the same `delta` as the day's total, so they add up to it; a tick
    /// with nobody at the machine counts nothing in either.
    #[test]
    fn decide_counts_an_active_tick_into_its_hour() {
        let rules = budget(60);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(
            &rules,
            &[],
            Tick {
                hour: 14,
                ..tk(now, 0)
            },
        );
        assert_eq!(e.usage.hour_secs[14], 30);
        assert_eq!(
            e.usage.hour_secs.iter().sum::<u64>(),
            e.usage.total_secs,
            "the hours add up to the day"
        );
        e.decide(
            &rules,
            &[],
            Tick {
                hour: 15,
                ..tk_active(now, 0, false)
            },
        );
        assert_eq!(
            e.usage.hour_secs[15], 0,
            "nobody at the machine, nothing counted"
        );
    }

    /// The row written when a day ends carries that day's hours, and the tick that ends it starts
    /// the new day's hour 0 from nothing.
    #[test]
    fn a_rollover_row_carries_the_ended_days_hours() {
        let rules = budget(600);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(
            &rules,
            &[],
            Tick {
                hour: 21,
                ..tk(now, 0)
            },
        );
        let next = day().succ_opt().expect("a representable next day");
        let (prev, _) = e.decide_after_snapshot(
            &rules,
            &[],
            Tick {
                today: next,
                hour: 0,
                ..tk(now + TICK, 0)
            },
        );
        let row = rollover_row(&prev, next, None).expect("the ended day writes its row");
        assert_eq!(row["hours"][21], 1, "thirty seconds round to one minute");
        assert_eq!(
            e.usage.hour_secs[0], 30,
            "the new day's first tick is its hour 0"
        );
        assert_eq!(e.usage.hour_secs[21], 0);
    }

    /// Today as the Activity card shows it: the live tally in exactly the shape a finished day is
    /// written in, so the card reads one kind of row whichever day it is showing.
    #[test]
    fn live_row_is_todays_tally_in_the_rollup_shape() {
        let mut hour_secs = [0u64; 24];
        hour_secs[15] = 3_600;
        let usage = Usage {
            day: Some(day()),
            total_secs: 3_600,
            foreground_secs: [("roblox.exe".to_string(), 1_200)].into(),
            hour_secs,
            ..Default::default()
        };
        let row = live_row(&usage, day(), Some(90)).expect("today's tally is today's row");
        assert_eq!(row["date"], day().to_string());
        assert_eq!(row["minutes_used"], 60);
        assert_eq!(row["focused"]["roblox.exe"], 20);
        assert_eq!(row["hours"][15], 60);
        assert_eq!(row["budget"], 90);
    }

    /// A tally still holding an earlier day says nothing about today: no tick has run today, so
    /// today is unmeasured so far, not a day of zeroes.
    #[test]
    fn live_row_is_none_for_a_tally_from_another_day() {
        let usage = Usage {
            day: Some(day()),
            total_secs: 600,
            ..Default::default()
        };
        let tomorrow = day().succ_opt().expect("a representable next day");
        assert!(
            live_row(&usage, tomorrow, None).is_none(),
            "an earlier day's tally is not today's"
        );
        assert!(live_row(&usage, day(), None).is_some());
    }

    /// A day paused from its start has measured nothing, which is not the same as a measured zero.
    #[test]
    fn live_row_is_none_for_a_day_paused_from_the_start() {
        let usage = Usage {
            day: Some(day()),
            unmeasured: true,
            ..Default::default()
        };
        assert!(live_row(&usage, day(), None).is_none());
    }

    /// On the day the update is installed, the morning was counted by a build that kept no hours:
    /// the tally's total holds it and its hours do not. Drawn as written, the morning would chart
    /// as zeroes, and in the row kept for that day for good. Hours that do not add up to the day are
    /// left out, so the day says it has none, as every day before the update does.
    #[test]
    fn hours_are_written_only_when_they_add_up_to_the_day() {
        let with = |total_secs: u64| {
            let mut usage = Usage {
                day: Some(day()),
                total_secs,
                ..Default::default()
            };
            usage.count_hour(20, 600);
            live_row(&usage, day(), None).expect("a measured day")
        };
        assert!(
            with(3_600).get("hours").is_none(),
            "a morning before the update"
        );
        assert_eq!(with(600)["hours"][20], 10, "every second has its hour");
        assert!(
            with(599).get("hours").is_none(),
            "hours past the day's total are not the day's either"
        );
    }

    /// The live panel is ordered by time, capped, and drops what would render as a zero.
    #[test]
    fn todays_focus_list_is_heaviest_first_capped_and_free_of_zero_rows() {
        let mut secs = std::collections::BTreeMap::new();
        // Named so alphabetical order is the *opposite* of time order — if the sort were on the
        // key, as a BTreeMap's own iteration is, this test would catch it.
        secs.insert("a_small.exe".to_string(), 60u64); // 1 min
        secs.insert("z_big.exe".to_string(), 7_200u64); // 120 min
        secs.insert("m_mid.exe".to_string(), 600u64); // 10 min
        secs.insert("blip.exe".to_string(), 59u64); // 0 min — dropped

        let rows = top_by_minutes(&secs, TOP_TODAY);

        assert_eq!(
            rows.len(),
            3,
            "the sub-minute entry must not take a row: {rows:?}"
        );
        assert_eq!(rows[0]["name"], "z_big.exe");
        assert_eq!(rows[0]["minutes"], 120);
        assert_eq!(rows[1]["name"], "m_mid.exe");
        assert_eq!(rows[2]["name"], "a_small.exe");
    }

    /// The cap holds, and it keeps the heaviest rather than the alphabetically luckiest.
    #[test]
    fn todays_focus_list_keeps_the_heaviest_when_it_has_to_choose() {
        let mut secs = std::collections::BTreeMap::new();
        for i in 0..40u64 {
            // Later names carry more time, so a truncate-before-sort would keep exactly the wrong
            // half and this test would fail.
            secs.insert(format!("app{i:02}.exe"), (i + 1) * 60);
        }

        let rows = top_by_minutes(&secs, TOP_TODAY);

        assert_eq!(rows.len(), TOP_TODAY);
        assert_eq!(rows[0]["name"], "app39.exe", "heaviest first");
        assert_eq!(
            rows[TOP_TODAY - 1]["name"],
            "app30.exe",
            "tenth heaviest last"
        );
    }

    /// Ties are broken on name, so a refresh does not reshuffle equal rows.
    #[test]
    fn equal_focus_times_keep_a_stable_order() {
        let mut secs = std::collections::BTreeMap::new();
        secs.insert("b.exe".to_string(), 600u64);
        secs.insert("a.exe".to_string(), 600u64);
        secs.insert("c.exe".to_string(), 600u64);

        let names: Vec<String> = top_by_minutes(&secs, TOP_TODAY)
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect();

        assert_eq!(names, vec!["a.exe", "b.exe", "c.exe"]);
    }

    /// "Nobody was watching" and "he focused nothing" must not render the same.
    ///
    /// This is the distinction `DayRow::measured` draws for completed days and the Today card had
    /// no equivalent of. The threshold is what keeps it honest in both directions: silent below it
    /// (a quiet morning is not evidence of anything), confident above it.
    #[test]
    fn absent_focus_data_is_only_called_missing_once_there_is_use_to_contradict_it() {
        let rules = Rules::default();
        let day = NaiveDate::from_ymd_opt(2026, 8, 24).unwrap();

        let summary = |total_secs: u64, focus: &[(&str, u64)]| {
            let mut usage = Usage {
                day: Some(day),
                total_secs,
                ..Default::default()
            };
            for (name, secs) in focus {
                usage.foreground_secs.insert((*name).to_string(), *secs);
            }
            today_summary(
                &rules,
                day,
                Adjustments::new(0, None),
                &usage,
                Some(1),
                None,
                None,
            )
        };

        assert_eq!(
            summary(0, &[])["focus_missing"],
            false,
            "an unused machine says nothing about the watcher"
        );
        assert_eq!(
            summary(FOCUS_EVIDENCE_SECS - 1, &[])["focus_missing"],
            false,
            "just under the threshold is still 'we don't know'"
        );
        assert_eq!(
            summary(FOCUS_EVIDENCE_SECS, &[])["focus_missing"],
            true,
            "used this long with nothing reported means nothing is reporting"
        );
        assert_eq!(
            summary(86_400, &[("chrome.exe", 30)])["focus_missing"],
            false,
            "a single sub-minute report still proves the watcher is alive"
        );
    }

    /// The whole point of the feature: today's focus reaches the payload at all.
    #[test]
    fn today_summary_carries_todays_focus_and_page_figures() {
        let rules = Rules::default();
        let day = NaiveDate::from_ymd_opt(2026, 8, 24).unwrap();
        let mut usage = Usage {
            day: Some(day),
            total_secs: 3_600,
            ..Default::default()
        };
        usage.foreground_secs.insert("roblox.exe".into(), 1_800);
        usage.page_secs.insert("Roblox".into(), 900);

        let s = today_summary(
            &rules,
            day,
            Adjustments::new(0, None),
            &usage,
            Some(1),
            None,
            None,
        );

        assert_eq!(s["focused"][0]["name"], "roblox.exe");
        assert_eq!(s["focused"][0]["minutes"], 30);
        assert_eq!(s["pages"][0]["name"], "Roblox");
        assert_eq!(s["pages"][0]["minutes"], 15);
        assert_eq!(s["focus_missing"], false);
    }

    #[test]
    fn per_app_minutes_snapshot_converts_seconds_and_drops_empties() {
        let mut per_app = std::collections::BTreeMap::new();
        per_app.insert("game.exe".to_string(), 3_600u64); // 60 min
        per_app.insert("chrome.exe".to_string(), 90u64); // 1 min (integer division)
        per_app.insert("blip.exe".to_string(), 30u64); // 0 min — dropped

        let apps = per_app_minutes(&per_app);

        assert_eq!(apps["game.exe"], 60);
        assert_eq!(apps["chrome.exe"], 1);
        assert!(
            !apps.contains_key("blip.exe"),
            "a sub-minute app must not occupy a row in the daily history"
        );
    }

    /// Important 1: an unknown budget must produce a row with no `budget` key at all — not a
    /// guessed value. `parse_row` treats a missing key as "unknown" (`over_budget: false`); a
    /// present-but-wrong key would instead render a false verdict on the wrong day (see
    /// `rollup_row`'s doc comment for the concrete Sunday/Monday scenario this guards against).
    /// The stand-down branch must close an open session before it forgets one is open.
    ///
    /// A source scan, because the property is the *existence of a call site* and no unit test can
    /// see one deleted: `should_abort_budget_shutdown` stays green whether or not anything calls it, and the
    /// emission itself lives inside `run_rules_enforcer`'s async loop where pinning it would mean
    /// standing up an enforcer. Mutation-checked by deleting the guard, which this catches and the
    /// unit tests do not.
    ///
    /// Worth a guard rather than a comment because the failure is **latent and silent**. Nothing
    /// reads `session_start`/`session_stop` today — the dashboard prints them verbatim and derives
    /// nothing — so losing the stop again would produce no symptom at all until somebody builds the
    /// timeline, and then it would produce a wrong one: spans shaded from a mid-afternoon pause
    /// through to bedtime, labelled as use. See `docs/DECLINED-OPTIONS.md`, raised as O36.
    /// The foreground feed must be drained on **every** tick, not only on ticks that enforce.
    ///
    /// A source scan, for the reason `standing_down_closes_an_open_session` gives: the property is
    /// *where a call site sits* relative to two early `continue`s, and no unit test can see one
    /// move. `record_foreground` stays correct in isolation whatever the loop does with it.
    ///
    /// The failure this guards is a fabricated number, not a missing one. `Feed::submit` accrues
    /// between drains — its own doc assumes they are "thirty seconds apart" — while `elapsed` is
    /// capped at `CHECK_INTERVAL * 2`. So if the drain sits below the stand-down branch, a paused
    /// weekend accumulates in the buffer and then lands clamped to at most 60 s on the tick that
    /// resumes: the report shows about a minute of "time in front" for two days of real use, which
    /// reads as measured rather than as unmeasured. `MAX_APPS`/`MAX_PAGES` evict the tail first, so
    /// the surviving minute is not even a fair sample of it.
    ///
    /// Draining above the branch and dropping the sample when the tick returns early is deliberate:
    /// `decide` does not run there either, so `total_secs` and `per_app_secs` do not accrue while
    /// paused. Banking focus time alone would leave the card internally inconsistent, and a sample
    /// carries no timestamps, so across a multi-day pause it cannot be attributed to a day anyway.
    #[test]
    fn the_foreground_feed_is_drained_before_any_early_continue() {
        const SRC: &str = include_str!("rules.rs");
        let code = SRC
            .split_once("\n#[cfg(test)]")
            .map_or(SRC, |(before, _)| before);

        // Anchored on the loop and its *first* `continue`, not on any line of tick arithmetic.
        // An earlier version split on the literal `let elapsed = now.duration_since(last_tick)`,
        // which pins prose rather than the property: renaming that binding would have silently
        // retired the guard while leaving it green. Whatever the tick comes to look like, the rule
        // is the same — the drain happens before the loop can take any early exit.
        let loop_body = code
            .split_once("\n    loop {")
            .expect("`run_rules_enforcer` must still be a `loop`")
            .1;
        let before_first_exit = loop_body
            .split_once("continue;")
            .expect("the loop must still have an early `continue`")
            .0;

        assert!(
            before_first_exit.contains("foreground.drain()"),
            "`foreground.drain()` does not run before the stand-down branch, so a pause of any \
             length accumulates in the feed and lands clamped to one tick when it resumes — \
             roughly a minute of \"time in front\" for a whole paused weekend, rendered as \
             measured. Drain once, above both early `continue`s, and drop the sample if the tick \
             returns early."
        );
    }

    #[test]
    fn standing_down_closes_an_open_session() {
        const SRC: &str = include_str!("rules.rs");
        // Drop this test module before scanning, or the prose above matches itself.
        let code = SRC
            .split_once("\n#[cfg(test)]")
            .map_or(SRC, |(before, _)| before);

        let branch = code
            .split_once("if mode == TickMode::StandDown {")
            .expect("the stand-down branch must exist")
            .1
            .split_once("continue;")
            .expect("the stand-down branch must end in `continue`")
            .0;

        assert!(
            branch.contains("\"session_stop\""),
            "the stand-down branch discards `prev_active` without recording a `session_stop`, so \
             the next active tick opens a second session with no stop between them. Measured on \
             real data when this was last broken: six `session_start` and zero `session_stop`."
        );
        assert!(
            branch.contains("prev_active == Some(true)"),
            "the stop must be conditional on a session actually being open — writing one \
             unconditionally invents a stop on every paused tick"
        );
    }

    /// The tick may stand down for a pause, and for nothing else.
    ///
    /// A source scan, for the reason its two neighbours are: the property is *which* `TickMode`
    /// values reach the early `continue`, and that lives inside `run_rules_enforcer`'s async loop
    /// where no unit test can observe it. `tick_mode` stays green whatever the loop does with its
    /// answer — which is precisely how the original defect survived. `any_configured()` was never
    /// wrong about what it computed; the loop drew the wrong conclusion from it.
    ///
    /// The failure it guards is silent and total. Standing down skips every accrual site in the
    /// loop, not just the enforcement ones, so widening this condition back to "not enforcing"
    /// stops the clock for every household that has not set a rule yet — which is every household
    /// on its first day — while `doctor` and the dashboard card both go on saying screen time is
    /// being counted. Nothing errors, nothing renders empty, and a household with no rules has no
    /// expected figure to check the zero against.
    #[test]
    fn only_a_pause_stands_the_tick_down() {
        const SRC: &str = include_str!("rules.rs");
        let code = SRC
            .split_once("\n#[cfg(test)]")
            .map_or(SRC, |(before, _)| before);
        let loop_body = code
            .split_once("\n    loop {")
            .expect("`run_rules_enforcer` must still be a `loop`")
            .1;
        let before_first_exit = loop_body
            .split_once("continue;")
            .expect("the loop must still have an early `continue`")
            .0;

        assert!(
            before_first_exit.contains("if mode == TickMode::StandDown {"),
            "the early `continue` is no longer reached by `TickMode::StandDown` alone. Standing \
             down skips measurement as well as enforcement, so any condition that also catches \
             `TickMode::Measure` stops the clock on every install nobody has set a rule on yet, \
             while `doctor` and the dashboard both still report screen time as being counted."
        );
        assert!(
            !before_first_exit.contains("has_targets"),
            "the stand-down condition must ask `tick_mode` rather than re-derive itself from \
             `has_targets` — folding the two questions back into one expression is exactly how \
             the three states collapsed into two the first time."
        );
    }

    /// A pause and an empty rule set are different facts and must not share a branch.
    ///
    /// They used to. `any_configured()` was `enabled && has_targets()`, so both answers stood the
    /// whole tick down — and standing down skips *measurement*, not just enforcement. A fresh
    /// install is `enabled` with nothing configured, so the state every new user starts in was the
    /// state in which no screen time was counted, while the dashboard card, its source comment and
    /// `doctor` each said it was counting. Nothing caught it because a household with no rules has
    /// no expected number to check the zero against.
    #[test]
    fn a_fresh_install_is_measured_rather_than_stood_down() {
        assert_eq!(
            Rules::default().tick_mode(),
            TickMode::Measure,
            "a fresh install is enabled with nothing configured — the one state where a parent is \
             told \"tracking only\", so it must be the state that tracks"
        );
    }

    /// Pause must keep meaning "stop watching him", not "watch him more quietly".
    #[test]
    fn pausing_stands_the_tick_down_however_much_is_configured() {
        let paused = Rules {
            enabled: false,
            daily_budget_mins: 60,
            blocklist: vec!["game.exe".into()],
            ..Default::default()
        };
        assert_eq!(paused.tick_mode(), TickMode::StandDown);
        assert_eq!(
            Rules {
                enabled: false,
                ..Default::default()
            }
            .tick_mode(),
            TickMode::StandDown,
            "paused with nothing configured is still paused"
        );
    }

    /// The load-bearing pair: measuring counts time, and measuring never acts.
    ///
    /// The second half is what makes the first safe to ship. `Measure` runs the same `decide` the
    /// enforcing path does, so the guarantee that it cannot kill, lock, warn or shut down is a
    /// property of the rules being empty rather than of a separate code path — and a property is
    /// worth a test where a second code path would have been worth a review.
    #[test]
    fn measuring_accrues_screen_time_and_enforces_nothing() {
        let rules = Rules::default();
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();

        // `&[]` is what the loop passes on this path — `Measure` skips the process scan.
        let first = e.decide(&rules, &[], tk(now, 0));
        assert!(
            first.is_empty(),
            "an unconfigured household must never be acted on: {first:?}"
        );
        assert_eq!(
            e.usage.total_secs,
            TICK.as_secs(),
            "the tick's seconds must reach the tally — this is the number the card reads"
        );

        // And it accumulates rather than being overwritten each tick.
        e.decide(&rules, &[], tk(now + TICK, 0));
        assert_eq!(e.usage.total_secs, TICK.as_secs() * 2);

        // The foreground watcher's report folds in on this path too, which is what puts app and
        // page rows on a dashboard belonging to a parent who has set no rules at all.
        let mut sample = crate::foreground::Sample::default();
        sample.apps.insert("Roblox.exe".into(), 30);
        sample.pages.insert("Roblox".into(), 30);
        e.record_foreground(sample, TICK);
        assert_eq!(e.usage.foreground_secs.get("roblox.exe"), Some(&30));
        assert_eq!(e.usage.page_secs.get("Roblox"), Some(&30));
    }

    /// Why `Measure` may skip the process scan: with nothing configured, the list changes nothing.
    ///
    /// `has_targets` was introduced because scanning the process table every 30 seconds with
    /// nothing to match was pure waste. That reasoning still holds and is why the scan is gated on
    /// `Enforce` — but it is only *safe* while an empty list and the real one produce the same
    /// tally. Pinned rather than argued, because the day someone adds a rule that reads `procs`
    /// unconditionally, this is what fails.
    ///
    /// Deliberately not `Rules::default()`. `has_targets` is false for three *non-empty*
    /// collections as well as for absent ones — a blocklist of blank strings, app limits that are
    /// all zero, groups with no pool — so `Measure` is reachable with all three populated, and
    /// those are the shapes where an empty `procs` could plausibly diverge from a real one. The
    /// equivalence rests on three separate filters agreeing (`Targets::from_rules` for limits and
    /// groups, and `decide`'s own filter for the blocklist), which is worth a test rather than a
    /// reading. It was not a reading that held: the blocklist filter did not exist until
    /// `a_blank_blocklist_entry_matches_nothing` was written.
    #[test]
    fn the_skipped_process_scan_cannot_change_what_is_measured() {
        let rules = Rules {
            // Every collection non-empty, and every entry one `has_targets` discounts.
            blocklist: vec!["".into(), "   ".into()],
            app_limits: [("roblox.exe".to_string(), 0u32)].into_iter().collect(),
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["roblox.exe".into()],
                words: Vec::new(),
                limit_mins: 0,
            }],
            ..Default::default()
        };
        assert_eq!(
            rules.tick_mode(),
            TickMode::Measure,
            "three populated collections that still amount to nothing to enforce"
        );

        // Ordinary names, plus one that normalises to the empty string — the case that made the
        // blocklist filter necessary.
        let procs = [proc(1, "roblox.exe"), proc(2, "chrome.exe"), proc(3, "   ")];
        let now = Instant::now();

        let mut scanned = RulesEnforcer::new(Usage::default());
        let mut skipped = RulesEnforcer::new(Usage::default());
        let acted = scanned.decide(&rules, &procs, tk(now, 0));
        skipped.decide(&rules, &[], tk(now, 0));

        assert!(
            acted.is_empty(),
            "nothing here is a target, so nothing may be acted on: {acted:?}"
        );
        assert_eq!(
            scanned.usage.to_json(),
            skipped.usage.to_json(),
            "reading the process list while measuring must be an optimisation to skip, not a \
             difference in what gets recorded"
        );
    }

    #[test]
    fn rollup_row_omits_budget_when_unknown() {
        let per_app = BTreeMap::new();
        let row = rollup_row(
            &PreRollover {
                total_secs: 7_200,
                per_app_secs: per_app.clone(),
                ..Default::default()
            },
            day(),
            None,
        );

        assert!(
            row.as_object().unwrap().get("budget").is_none(),
            "an unknown budget must be absent, not a guessed fallback: {row}"
        );
    }

    /// A quiet day writes no `refused` key; a day that refused something writes the counts.
    ///
    /// The asymmetry is the point, and it is the absent-is-not-zero rule pointing the other way
    /// from usual. A row from a build that never counted refusals has no key — so an *absent* key
    /// must keep meaning "not recorded" and a *present* one must mean "counted, and here is the
    /// answer". Writing three zeros on every quiet day would erase that distinction for every row
    /// written from now on, and these rows are kept for years.
    #[test]
    fn a_quiet_day_records_no_refusals_and_a_loud_one_records_the_counts() {
        let quiet = rollup_row(&PreRollover::default(), day(), None);
        assert!(
            quiet.as_object().expect("object").get("refused").is_none(),
            "a day that refused nothing must leave the key absent, not write zeros: {quiet}"
        );

        let loud = rollup_row(
            &PreRollover {
                total_secs: 7_200,
                refused: crate::refusals::Refused {
                    clock_changes: 4,
                    day_resets: 1,
                    ..Default::default()
                },
                ..Default::default()
            },
            day(),
            None,
        );
        assert_eq!(loud["refused"]["clock_changes"], 4);
        assert_eq!(loud["refused"]["day_resets"], 1);
        // Written even though it is zero: the *day* had refusals, so every field is now a measured
        // figure. Only the whole-day case is omitted.
        assert_eq!(loud["refused"]["shutdown_cancels"], 0);
    }

    /// A pause that runs past midnight still turns the day, so the twelve-hour guard and the tally
    /// agree about which day it is.
    ///
    /// The sequence is the loop's paused tick, `accounting_day` then `stand_down`, followed by the
    /// first tick after the pause. When only `decide` turned the day, every paused tick after the
    /// first was refused as a second reset (959 in eight hours, measured) and the resume tick was
    /// accounted against the paused day: Friday ended over its limit, so Saturday's first tick was
    /// a `LockWarning`. A refused reset is exactly an `accounting_day` that answers Friday, which
    /// is what this asserts on rather than the refusal counters, which are global and shared with
    /// every other test in this binary. `tests/enforcer_paused.rs` drives the same through the
    /// loop.
    #[test]
    fn a_pause_across_midnight_turns_the_day_so_the_guard_never_refuses_it() {
        let mut e = RulesEnforcer::new(Usage::default());
        let fri = day();
        let sat = fri.succ_opt().expect("a representable Saturday");
        let t0 = Instant::now();
        assert_eq!(e.accounting_day(fri, t0), fri);
        e.usage.day = Some(fri);
        e.usage.total_secs = 130 * 60; // Friday ended over a 120-minute limit

        // Paused from the evening until Saturday 08:00, one tick every thirty seconds.
        let midnight = t0 + Duration::from_secs(24 * 3600);
        for i in 0..8 * 120 {
            let now = midnight + TICK * i;
            assert_eq!(
                e.accounting_day(sat, now),
                sat,
                "paused tick {i} after midnight was accounted against Friday"
            );
            e.stand_down(sat, Default::default());
        }
        assert_eq!(e.usage.day, Some(sat));
        assert!(e.usage.unmeasured, "nothing has measured Saturday yet");

        // The rules come back on at 08:00.
        let resume = midnight + Duration::from_secs(8 * 3600);
        let today = e.accounting_day(sat, resume);
        assert_eq!(
            today, sat,
            "the first tick after the pause was accounted against Friday"
        );
        let rules = Rules {
            enabled: true,
            daily_budget_mins: 120,
            ..Default::default()
        };
        let mut t = tk(resume, 0);
        t.today = today;
        let actions = e.decide(&rules, &[], t);
        assert!(
            !actions.contains(&RuleAction::LockWarning),
            "Saturday was locked for Friday's minutes: {actions:?}"
        );
        assert!(
            !e.usage.unmeasured,
            "Saturday is measured from the first tick that runs"
        );
    }

    /// What a paused tick keeps: its drain lands on the day it happened, after any turn.
    #[test]
    fn a_paused_tick_keeps_its_refusals_on_the_day_they_happened() {
        use crate::refusals::Refused;
        let fri = day();
        let sat = fri.succ_opt().expect("a representable Saturday");
        let mut e = RulesEnforcer::new(Usage {
            day: Some(fri),
            total_secs: 600,
            refused: Refused {
                wrong_passwords: 1,
                ..Default::default()
            },
            ..Default::default()
        });
        e.announced.insert("game.exe".into(), StopReason::Blocked);

        // The evening of the same day: kept beside Friday's own, and nothing turned.
        let two = Refused {
            wrong_passwords: 2,
            ..Default::default()
        };
        let prev = e.stand_down(fri, two);
        assert_eq!(prev.day, Some(fri));
        assert_eq!(e.usage.day, Some(fri));
        assert_eq!(e.usage.refused.wrong_passwords, 3);
        assert_eq!(e.usage.total_secs, 600, "a paused tick measures nothing");
        assert!(
            !e.usage.unmeasured,
            "a day measured until the pause stays measured"
        );
        assert!(
            e.announced.contains_key("game.exe"),
            "the same day keeps its announcements"
        );

        // Past midnight: the snapshot is all of Friday, and Saturday's refusal is Saturday's alone.
        let code = Refused {
            time_codes_refused: 1,
            ..Default::default()
        };
        let prev = e.stand_down(sat, code);
        assert_eq!(prev.day, Some(fri));
        assert_eq!(prev.total_secs, 600);
        assert_eq!(
            prev.refused.wrong_passwords, 3,
            "Friday's row keeps Friday's refusals"
        );
        assert!(!prev.unmeasured);
        assert_eq!(e.usage.day, Some(sat));
        assert_eq!(e.usage.total_secs, 0);
        assert_eq!(
            e.usage.refused, code,
            "Saturday's card shows Saturday's refusals only"
        );
        assert!(
            e.usage.unmeasured,
            "a day opened while paused is not measured yet"
        );
        assert!(
            e.announced.is_empty(),
            "Friday's announcements would silence Saturday's first app-stopped notice"
        );
    }

    /// The first tick that measures a day clears its paused mark, inactive or not: nobody at the PC
    /// is a measured fact, and a day the rules resumed on must keep the row its measured part
    /// earned.
    #[test]
    fn a_measuring_tick_clears_the_paused_mark() {
        let mut usage = Usage {
            day: Some(day()),
            unmeasured: true,
            ..Default::default()
        };
        usage.accrue(day(), 0, &BTreeSet::new(), &Targets::default());
        assert!(!usage.unmeasured);
    }

    /// A day paused from start to end leaves no figures in history, only what it refused.
    #[test]
    fn a_day_paused_throughout_writes_no_figures() {
        let fri = day();
        let sat = fri.succ_opt().expect("a representable Saturday");

        // A measured day writes its row, whichever tick ended it; a tick that ended no day, none.
        let measured = PreRollover {
            day: Some(fri),
            total_secs: 95 * 60,
            ..Default::default()
        };
        let row = rollover_row(&measured, sat, Some(120)).expect("a measured day writes its row");
        assert_eq!(row["minutes_used"], 95);
        assert_eq!(row["budget"], 120);
        assert!(
            rollover_row(&measured, fri, Some(120)).is_none(),
            "no day ended"
        );

        // Paused throughout and quiet: no row at all, as before the day turned while paused.
        let quiet = PreRollover {
            day: Some(fri),
            unmeasured: true,
            ..Default::default()
        };
        assert!(rollover_row(&quiet, sat, Some(120)).is_none());

        // Paused throughout and something refused: the counts, and nothing that reads as measured.
        let loud = PreRollover {
            day: Some(fri),
            unmeasured: true,
            refused: crate::refusals::Refused {
                wrong_passwords: 4,
                ..Default::default()
            },
            ..Default::default()
        };
        let row = rollover_row(&loud, sat, Some(120)).expect("a paused day keeps what it refused");
        assert_eq!(row["date"], fri.to_string());
        assert_eq!(row["paused"], true);
        assert_eq!(row["refused"]["wrong_passwords"], 4);
        for key in [
            "minutes_used",
            "budget",
            "apps",
            "focused",
            "pages",
            "groups",
        ] {
            assert!(row.get(key).is_none(), "a paused day wrote `{key}`: {row}");
        }
        // And the report reads that day as not measured rather than as a day of no use.
        let report = crate::screentime::build_report(&[row], None, sat, &yesterday(sat));
        assert_eq!(
            report.measured_days, 0,
            "a paused day was reported as measured"
        );
    }

    /// Yesterday's refusals do not follow the tally into today.
    ///
    /// `accrue` clears the counts on a day change for the same reason it clears the maps, and the
    /// rollup row has already taken its copy by then. Without this, a single refused clock change
    /// would sit on the card forever, which turns a signal that means "this happened today" into
    /// one that means "this happened once, some time".
    #[test]
    fn refusals_belong_to_their_own_day_and_are_cleared_when_it_turns() {
        let mut usage = Usage {
            day: Some(day()),
            refused: crate::refusals::Refused {
                clock_changes: 3,
                day_resets: 2,
                shutdown_cancels: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(usage.refused.total(), 6);

        // Same day: untouched.
        usage.accrue(day(), 30, &BTreeSet::new(), &Targets::default());
        assert_eq!(usage.refused.total(), 6, "the day did not turn");

        // Next day: cleared.
        let tomorrow = day().succ_opt().expect("a representable tomorrow");
        usage.accrue(tomorrow, 30, &BTreeSet::new(), &Targets::default());
        assert_eq!(
            usage.refused,
            crate::refusals::Refused::default(),
            "yesterday's refusals must not be shown as today's"
        );
    }

    /// The counts reach the card a parent actually reads.
    ///
    /// `today_summary` is the only path from the tally to the dashboard, and the field is reported
    /// unconditionally — including as zeros — so that a test can tell "reported and nothing
    /// happened" from "never reported at all". The client decides whether to draw a card.
    #[test]
    fn todays_card_reports_what_was_refused_including_the_running_total() {
        let rules = Rules::default();
        let usage = Usage {
            day: Some(day()),
            refused: crate::refusals::Refused {
                clock_changes: 2,
                shutdown_cancels: 5,
                ..Default::default()
            },
            ..Default::default()
        };
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(5),
            None,
            None,
        );
        assert_eq!(s["refused"]["clock_changes"], 2);
        assert_eq!(s["refused"]["shutdown_cancels"], 5);
        // Summed on the server so the client holds no second copy of the arithmetic — the same
        // argument `cert_expiring` makes for shipping the verdict beside the number.
        assert_eq!(s["refused_total"], 7);

        let quiet = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &Usage::default(),
            Some(5),
            None,
            None,
        );
        assert_eq!(
            quiet["refused_total"], 0,
            "a quiet day must still report the field, as zero"
        );
        assert!(
            !quiet["refused"].is_null(),
            "reported-as-zero and never-reported must not look the same to a client"
        );
    }

    #[test]
    fn rollup_row_includes_budget_when_known() {
        let per_app = BTreeMap::new();
        let row = rollup_row(
            &PreRollover {
                total_secs: 7_200,
                per_app_secs: per_app.clone(),
                ..Default::default()
            },
            day(),
            Some(120),
        );

        assert_eq!(row["budget"], 120);
    }

    /// The writer (`rollup_row`, here) and the reader (`screentime::parse_row`) each call the
    /// other its "mirror image" in a doc comment — but until this test that relationship lived
    /// only in prose. Both sides' own tests use hand-written fixtures, so renaming a field or
    /// changing an encoding would leave both suites green and simply drop every row in production.
    /// This is the one test a drift between them actually breaks.
    #[test]
    fn a_written_row_round_trips_through_the_screentime_reader() {
        let mut per_app = BTreeMap::new();
        per_app.insert("game.exe".to_string(), 3_600u64);

        let row = rollup_row(
            &PreRollover {
                total_secs: 7_530,
                per_app_secs: per_app.clone(),
                ..Default::default()
            },
            day(),
            Some(90),
        );

        // Read it back the way the report does, with a window ending on the day just written.
        let report = crate::screentime::build_report(
            &[row],
            None,
            day().succ_opt().unwrap(),
            &yesterday(day().succ_opt().unwrap()),
        );

        assert_eq!(report.days.len(), 1);
        assert_eq!(report.days[0].date, day().to_string());
        assert_eq!(report.days[0].minutes_used, Some(125));
        assert_eq!(report.days[0].budget, Some(90));
        assert_eq!(report.days[0].apps[0].name, "game.exe");
        assert_eq!(report.days[0].apps[0].minutes, 60);
    }

    /// The other half of the contract: an omitted budget must survive the trip as "no verdict",
    /// never as a zero that would read as "no limit" or flag a false over-budget day.
    #[test]
    fn a_row_written_without_a_budget_round_trips_as_no_verdict() {
        let row = rollup_row(
            &PreRollover {
                total_secs: 14_400,
                per_app_secs: BTreeMap::new(),
                ..Default::default()
            },
            day(),
            None,
        ); // 240 min, budget unknown
        let report = crate::screentime::build_report(
            &[row],
            None,
            day().succ_opt().unwrap(),
            &yesterday(day().succ_opt().unwrap()),
        );

        assert_eq!(report.days[0].minutes_used, Some(240));
        assert_eq!(report.days[0].budget, None);
        assert!(
            !report.days[0].over_budget,
            "an unknown budget must never produce an over-budget verdict"
        );
    }

    /// Minutes per hour, rounded to the nearest rather than down: rounding down would lose up to a
    /// minute an hour, and a day of short sessions would chart as far less than its total.
    #[test]
    fn rollup_row_writes_minutes_per_hour_rounded_to_the_nearest() {
        let mut hour_secs = [0u64; 24];
        hour_secs[9] = 89;
        hour_secs[10] = 90;
        hour_secs[11] = 29;
        hour_secs[12] = 30;
        let row = rollup_row(
            &PreRollover {
                hour_secs,
                // The day's total is its hours' sum, as every tick keeps it.
                total_secs: 89 + 90 + 29 + 30,
                ..Default::default()
            },
            day(),
            None,
        );
        let hours = row["hours"].as_array().expect("hours is an array");
        assert_eq!(hours.len(), 24);
        let at = |h: usize| hours[h].as_u64();
        assert_eq!(
            (at(9), at(10), at(11), at(12)),
            (Some(1), Some(2), Some(0), Some(1))
        );
    }

    /// Important 2 (the spec's "Per-app rollup" test): the row carries the exact per-app map it
    /// was given, converted to minutes — the map a caller passes in, not some other snapshot.
    #[test]
    fn rollup_row_converts_seconds_to_minutes_and_carries_the_per_app_map() {
        let mut per_app = BTreeMap::new();
        per_app.insert("game.exe".to_string(), 3_600u64); // 60 min
        per_app.insert("blip.exe".to_string(), 30u64); // 0 min — dropped, same as per_app_minutes

        let row = rollup_row(
            &PreRollover {
                total_secs: 7_530,
                per_app_secs: per_app.clone(),
                ..Default::default()
            },
            day(),
            Some(90),
        ); // 7530s = 125.5 min -> 125

        assert_eq!(row["date"], day().to_string());
        assert_eq!(
            row["minutes_used"], 125,
            "seconds must convert to whole minutes"
        );
        assert_eq!(
            row["apps"]["game.exe"], 60,
            "must carry the map it was given"
        );
        assert!(
            row["apps"].get("blip.exe").is_none(),
            "sub-minute apps still drop out, same as the direct per_app_minutes conversion"
        );
    }

    #[test]
    fn group_pool_kills_all_members_when_spent() {
        // A 1-minute pool shared by two games. Running either accrues to the pool; once spent,
        // every running member is killed.
        let rules = Rules {
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["Minecraft.exe".into(), "roblox.exe".into()],
                words: Vec::new(),
                limit_mins: 1,
            }],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "minecraft.exe"), proc(11, "roblox.exe")];
        let now = Instant::now();
        // First 30s tick: under the pool, no kills.
        assert!(e.decide(&rules, &procs, tk(now, 0)).is_empty());
        // Second 30s tick reaches the 60s pool → both members killed.
        let a = e.decide(&rules, &procs, tk(now, 0));
        let pool = || StopReason::GroupPool {
            group: "Games".into(),
            limit_mins: 1,
        };
        assert_eq!(
            a,
            vec![
                RuleAction::Kill(10),
                stopped("minecraft.exe", pool()),
                RuleAction::Kill(11),
                stopped("roblox.exe", pool()),
            ],
            "each member is closed and each is told, naming the GROUP whose pool ran out — the \
             limit is not on either app, so naming the app would send a parent looking for a \
             setting that does not exist"
        );
        // A non-member is untouched.
        let with_other = [proc(10, "minecraft.exe"), proc(12, "notepad.exe")];
        let a2 = e.decide(&rules, &with_other, tk(now, 0));
        assert_eq!(
            a2,
            vec![RuleAction::Kill(10)],
            "minecraft was announced on the previous tick, so it is not announced again today"
        );
    }

    #[test]
    fn a_limit_that_fires_again_at_a_new_number_is_announced_again() {
        // Raised for today, run out, then the raise taken back: three different limits fire, and
        // the child is told each one once. The same limit firing tick after tick is told once.
        let limit = |mins: u32| Rules {
            app_limits: [("minecraft.exe".to_string(), mins)].into(),
            ..Default::default()
        };
        let at = |mins: u32| StopReason::AppLimit { limit_mins: mins };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "minecraft.exe")];
        let now = Instant::now();
        let tick = |e: &mut RulesEnforcer, mins: u32| e.decide(&limit(mins), &procs, tk(now, 0));

        assert!(tick(&mut e, 1).is_empty(), "30 s of a 1-minute limit");
        assert_eq!(
            tick(&mut e, 1),
            vec![RuleAction::Kill(10), stopped("minecraft.exe", at(1))],
            "the limit fires and is told"
        );
        assert_eq!(
            tick(&mut e, 1),
            vec![RuleAction::Kill(10)],
            "once is enough"
        );

        // Raised to 3 minutes: 120 s and 150 s are under it, 180 s is not.
        assert!(tick(&mut e, 3).is_empty());
        assert!(tick(&mut e, 3).is_empty());
        assert_eq!(
            tick(&mut e, 3),
            vec![RuleAction::Kill(10), stopped("minecraft.exe", at(3))],
            "the raised limit ran out: a new fact, told"
        );
        assert_eq!(tick(&mut e, 3), vec![RuleAction::Kill(10)]);

        // The raise taken back: the usual limit fires again, and that is news once more.
        assert_eq!(
            tick(&mut e, 1),
            vec![RuleAction::Kill(10), stopped("minecraft.exe", at(1))],
            "back to the usual limit"
        );
        assert_eq!(tick(&mut e, 1), vec![RuleAction::Kill(10)]);
    }

    #[test]
    fn group_pool_shared_across_members() {
        // The pool is shared: alternating between two members still drains the one pool.
        let rules = Rules {
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["a.exe".into(), "b.exe".into()],
                words: Vec::new(),
                limit_mins: 1,
            }],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(&rules, &[proc(1, "a.exe")], tk(now, 0)); // 30s on a
        let a = e.decide(&rules, &[proc(2, "b.exe")], tk(now, 0)); // 30s on b → pool spent
        assert_eq!(
            a,
            vec![
                RuleAction::Kill(2),
                stopped(
                    "b.exe",
                    StopReason::GroupPool {
                        group: "Games".into(),
                        limit_mins: 1
                    }
                )
            ]
        );
    }

    // ---- Words on a group (docs/WORDS-IN-GROUPS.md) ----

    /// A group with words, the shape `docs/WORDS-IN-GROUPS.md` is written around.
    fn worded(apps: &[&str], words: &[&str], limit_mins: u32) -> AppGroup {
        AppGroup {
            name: "Roblox".into(),
            apps: apps.iter().map(|a| (*a).to_string()).collect(),
            words: words.iter().map(|w| (*w).to_string()).collect(),
            limit_mins,
        }
    }

    fn with_group(group: AppGroup) -> Rules {
        Rules {
            app_groups: vec![group],
            ..Default::default()
        }
    }

    /// A tick carrying the helper's page visits and the owner snapshot of the child's processes.
    fn tk_web(
        now: Instant,
        web: &[(&str, u64)],
        child: Option<BTreeMap<u32, String>>,
        active: bool,
    ) -> Tick {
        Tick {
            web: web.iter().map(|(k, s)| ((*k).to_string(), *s)).collect(),
            child_processes: child,
            ..tk_active(now, 0, active)
        }
    }

    /// The owner snapshot in which the processes in `procs` with these IDs are the child's.
    fn owned(procs: &[RunningProcess], pids: &[u32]) -> Option<BTreeMap<u32, String>> {
        Some(
            procs
                .iter()
                .filter(|p| pids.contains(&p.pid))
                .map(|p| (p.pid, p.name.clone()))
                .collect(),
        )
    }

    fn pool(limit_mins: u32) -> StopReason {
        StopReason::GroupPool {
            group: "Roblox".into(),
            limit_mins,
        }
    }

    /// An enforcer whose Roblox pool already holds `secs`.
    fn spent_so_far(secs: u64) -> RulesEnforcer {
        let mut e = RulesEnforcer::new(Usage::default());
        e.usage.day = Some(day());
        e.usage.per_group_secs.insert("Roblox".into(), secs);
        e
    }

    const EDGE_ROBLOX: &str = "msedge.exe\nRoblox\nroblox.com/games";

    /// Whether the tick has to ask who owns each process. Only a group that can enforce, and has a
    /// usable word, needs it — the lookup is a call out to Windows every thirty seconds.
    #[test]
    fn only_a_pool_with_a_usable_word_needs_process_owners() {
        assert!(with_group(worded(&[], &["roblox"], 60)).has_words());
        assert!(!with_group(worded(&["a.exe"], &[], 60)).has_words());
        assert!(!with_group(worded(&["a.exe"], &["ab", " "], 60)).has_words());
        assert!(
            !with_group(worded(&[], &["roblox"], 0)).has_words(),
            "a group with no limit enforces nothing, so its words need no lookup"
        );
        assert!(!Rules::default().has_words());
    }

    /// A lasting owner-lookup failure is logged when it starts, not every thirty seconds — and
    /// again if it clears and comes back. Every failure gives no snapshot, and every success its own.
    #[test]
    fn an_owner_lookup_failure_gives_no_snapshot_and_is_logged_when_it_starts() {
        let ok = || Ok(BTreeMap::from([(7, "game.exe".to_string())]));
        let err = || Err("denied".to_string());
        let mut failing = false;
        let seen: Vec<(bool, Option<String>)> = [ok(), err(), err(), ok(), err()]
            .into_iter()
            .map(|answer| {
                let (snapshot, log) = owner_snapshot(answer, &mut failing);
                (snapshot.is_some(), log)
            })
            .collect();
        assert_eq!(
            seen,
            [
                (true, None),
                (false, Some("denied".to_string())),
                (false, None),
                (true, None),
                (false, Some("denied".to_string())),
            ]
        );
    }

    #[test]
    fn a_group_with_only_words_is_enforced() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        assert!(rules.has_targets());
        assert_eq!(rules.tick_mode(), TickMode::Enforce);
    }

    /// The hand-edited config `Targets` exists to survive: words that `validate` would refuse
    /// reach `decide` all the same, and must not give a group a pool.
    #[test]
    fn a_group_whose_only_words_are_unusable_enforces_nothing() {
        let rules = with_group(worded(&[], &["ab", "   ", "rob lox"], 60));
        assert!(!rules.has_targets());
    }

    #[test]
    fn a_matching_page_charges_the_pool_its_seconds() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 12)], None, true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&12));
        assert_eq!(e.usage.per_group_web_secs.get("Roblox"), Some(&12));
    }

    /// Watching is not touching: a video nobody interrupts must spend its page limit and be closed
    /// at it, from the watcher's timers through to the close.
    #[test]
    fn a_video_nobody_touches_is_closed_at_its_limit() {
        let rules = with_group(worded(&[], &["youtube"], 30));
        let procs = [proc(7, "chrome.exe")];
        let visit = crate::words::visit_key("chrome.exe", "Long video - YouTube", "");
        let mut trackers = crate::foreground::Trackers::new();
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();

        let closed_at = (5..=40 * 60).step_by(5).find(|&s: &u64| {
            // The last input was at the start, so the time without input is the time so far.
            trackers.observe(s * 1000, s * 1000, None, None, Some(&visit));
            if s % 30 != 0 {
                return false;
            }
            let web = trackers.drain(s * 1000).web;
            let web: Vec<(&str, u64)> = web.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            let at = base + Duration::from_secs(s);
            e.decide(&rules, &procs, tk_web(at, &web, owned(&procs, &[7]), true))
                .contains(&RuleAction::Kill(7))
        });

        // One check later than the limit: the first reading only starts the timer.
        assert_eq!(closed_at, Some(30 * 60 + 30));
    }

    #[test]
    fn a_page_that_does_not_match_charges_nothing() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let visit = "msedge.exe\nHomework\ndocs.example.com";
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(visit, 30)], None, true),
        );
        assert_eq!(
            e.usage.per_group_secs.get("Roblox").copied().unwrap_or(0),
            0
        );
        assert!(e.usage.per_group_web_secs.is_empty());
    }

    #[test]
    fn a_matching_program_and_page_in_the_same_check_charge_once() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "RobloxPlayerBeta.exe")];
        e.decide(
            &rules,
            &procs,
            tk_web(
                Instant::now(),
                &[(EDGE_ROBLOX, 30)],
                owned(&procs, &[10]),
                true,
            ),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&30));
        assert!(
            e.usage.per_group_web_secs.is_empty(),
            "a check a program already paid for is not web time"
        );
    }

    #[test]
    fn a_listed_app_and_a_page_in_the_same_check_charge_once() {
        let rules = with_group(worded(&["RobloxPlayerBeta.exe"], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "RobloxPlayerBeta.exe")];
        e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 30)], None, true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&30));
    }

    #[test]
    fn a_matching_program_charges_the_pool_without_any_page() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "RobloxPlayerBeta.exe")];
        e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[10]), true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&30));
    }

    #[test]
    fn a_matching_program_under_another_account_charges_nothing() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "RobloxPlayerBeta.exe")];
        e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[]), true),
        );
        assert_eq!(
            e.usage.per_group_secs.get("Roblox").copied().unwrap_or(0),
            0
        );
    }

    #[test]
    fn an_inactive_check_charges_nothing_for_a_page() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 30)], None, false),
        );
        assert_eq!(
            e.usage.per_group_secs.get("Roblox").copied().unwrap_or(0),
            0
        );
        assert!(e.usage.per_group_web_secs.is_empty());
    }

    #[test]
    fn a_page_claim_longer_than_the_check_charges_only_the_check() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 5_000)], None, true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&TICK.as_secs()));
    }

    /// Both sides of the limit in one test: one second short closes nothing, the second that
    /// reaches it closes the browser that showed the page — and only that browser.
    #[test]
    fn a_spent_pool_closes_the_browser_that_showed_a_match() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_590);
        let procs = [proc(20, "msedge.exe"), proc(21, "chrome.exe")];
        let now = Instant::now();

        let under = e.decide(
            &rules,
            &procs,
            tk_web(now, &[(EDGE_ROBLOX, 9)], owned(&procs, &[20, 21]), true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&3_599));
        assert!(
            under.is_empty(),
            "closed at 3,599 of 3,600 seconds: {under:?}"
        );

        let at = e.decide(
            &rules,
            &procs,
            tk_web(now, &[(EDGE_ROBLOX, 1)], owned(&procs, &[20, 21]), true),
        );
        assert_eq!(
            at,
            vec![RuleAction::Kill(20), stopped("msedge.exe", pool(60))]
        );
    }

    #[test]
    fn a_browser_is_closed_only_in_a_check_where_it_showed_a_match() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_600);
        let procs = [proc(20, "msedge.exe")];
        let visit = "msedge.exe\nHomework\ndocs.example.com";
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[(visit, 30)], owned(&procs, &[20]), true),
        );
        assert!(a.is_empty(), "{a:?}");
    }

    #[test]
    fn only_the_childs_processes_of_a_matched_browser_are_closed() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_600);
        // 30 is the same browser under another account: a parent signed in alongside.
        let procs = [proc(20, "msedge.exe"), proc(30, "msedge.exe")];
        let a = e.decide(
            &rules,
            &procs,
            tk_web(
                Instant::now(),
                &[(EDGE_ROBLOX, 30)],
                owned(&procs, &[20]),
                true,
            ),
        );
        assert_eq!(
            a,
            vec![RuleAction::Kill(20), stopped("msedge.exe", pool(60))]
        );
    }

    #[test]
    fn a_spent_pool_closes_the_childs_matching_programs() {
        let rules = with_group(worded(&[], &["roblox", "host"], 60));
        let mut e = spent_so_far(3_600);
        let procs = [
            proc(10, "RobloxPlayerBeta.exe"),
            proc(11, "RobloxPlayerBeta.exe"),
            proc(12, "GhostHunter.exe"),
            proc(13, "host-health.exe"),
            proc(14, "notepad.exe"),
        ];
        // 11 and 12 run under other accounts; 13 is Nestwatch's own helper, under the child's.
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[10, 13, 14]), true),
        );
        assert_eq!(
            a,
            vec![
                RuleAction::Kill(10),
                stopped("RobloxPlayerBeta.exe", pool(60))
            ]
        );
    }

    #[test]
    fn an_unknown_owner_closes_no_program_and_no_browser() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_600);
        let procs = [proc(10, "RobloxPlayerBeta.exe"), proc(20, "msedge.exe")];
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 30)], None, true),
        );
        assert!(a.is_empty(), "{a:?}");
    }

    #[test]
    fn an_unknown_owner_still_counts_the_page() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 20)], None, true),
        );
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&20));
    }

    #[test]
    fn a_forged_visit_naming_a_non_browser_neither_counts_nor_closes() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_000);
        let procs = [proc(5, "explorer.exe")];
        let forged = "explorer.exe\nRoblox\nroblox.com";
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[(forged, 30)], owned(&procs, &[5]), true),
        );
        assert!(a.is_empty(), "{a:?}");
        assert_eq!(e.usage.per_group_secs.get("Roblox"), Some(&3_000));
    }

    #[test]
    fn a_process_matching_several_ways_is_closed_once() {
        // Listed by name, matched by the word `edge`, and the browser that showed the page.
        let rules = with_group(worded(&["msedge.exe"], &["edge", "roblox"], 60));
        let mut e = spent_so_far(3_600);
        let procs = [proc(20, "msedge.exe")];
        let a = e.decide(
            &rules,
            &procs,
            tk_web(
                Instant::now(),
                &[(EDGE_ROBLOX, 30)],
                owned(&procs, &[20]),
                true,
            ),
        );
        assert_eq!(
            a,
            vec![RuleAction::Kill(20), stopped("msedge.exe", pool(60))]
        );
    }

    /// Two groups may share a name — nothing refuses it — and they then share a tally, as they
    /// always have. What each group's *words* matched must still stay with that group: here only
    /// the first is spent, so Roblox closes and Minecraft, matched by the second, does not.
    #[test]
    fn groups_sharing_a_name_keep_their_own_matches() {
        let rules = Rules {
            app_groups: vec![
                worded(&[], &["roblox"], 60),
                worded(&[], &["minecraft"], 120),
            ],
            ..Default::default()
        };
        let mut e = spent_so_far(3_600);
        let procs = [proc(10, "RobloxPlayerBeta.exe"), proc(11, "Minecraft.exe")];
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[10, 11]), true),
        );
        assert_eq!(
            a,
            vec![
                RuleAction::Kill(10),
                stopped("RobloxPlayerBeta.exe", pool(60))
            ]
        );
    }

    /// The process list and the owner snapshot are two reads. If an ID is reused between them, the
    /// snapshot can call it Roblox while the list still calls it something else — and closing it
    /// would close, and announce, a process no word matched. Both must agree on the name.
    #[test]
    fn a_reused_id_is_not_closed_under_another_name() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = spent_so_far(3_600);
        let procs = [proc(500, "svchost.exe")];
        let snapshot = BTreeMap::from([(500, "RobloxPlayerBeta.exe".to_string())]);
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], Some(snapshot), true),
        );
        assert!(a.is_empty(), "{a:?}");
    }

    /// The new boundary beside `foreground_time_cannot_trigger_a_per_app_limit`: page time reaches
    /// a group pool that has words, and nothing else.
    #[test]
    fn page_time_reaches_only_a_group_pool_with_words() {
        let rules = Rules {
            app_limits: [("msedge.exe".to_string(), 1)].into(),
            app_groups: vec![AppGroup {
                name: "Browsers".into(),
                apps: vec!["firefox.exe".into()],
                words: Vec::new(),
                limit_mins: 1,
            }],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &[],
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 30)], None, true),
        );
        assert!(
            e.usage.per_app_secs.is_empty(),
            "{:?}",
            e.usage.per_app_secs
        );
        assert_eq!(
            e.usage.per_group_secs.get("Browsers").copied().unwrap_or(0),
            0
        );
    }

    #[test]
    fn the_today_card_shows_a_word_only_group_and_its_web_minutes() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut usage = Usage {
            day: Some(day()),
            ..Default::default()
        };
        usage.per_group_secs.insert("Roblox".into(), 45 * 60);
        usage.per_group_web_secs.insert("Roblox".into(), 20 * 60);
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(1),
            None,
            None,
        );
        assert_eq!(s["groups"][0]["name"], "Roblox");
        assert_eq!(s["groups"][0]["used_mins"], 45);
        assert_eq!(s["groups"][0]["web_mins"], 20);
    }

    /// The Today card's rows for `usage`, as the dashboard reads them.
    fn card(rules: &Rules, usage: &Usage) -> Value {
        today_summary(
            rules,
            day(),
            Adjustments::new(0, None),
            usage,
            None,
            None,
            None,
        )
    }

    /// The open apps the Today card gives for one limit, `Null` when it gives none.
    fn open_on_card(card: &Value, rows: &str, name: &str) -> Value {
        card[rows]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("no {rows} row named {name}"))["open"]
            .clone()
    }

    /// Time given to the PC does nothing for a game whose own limit is about to close it, and the
    /// dashboard can only say so if it knows which limits have an app open. Read from the
    /// enforcer's own matching, so it names what will really close.
    #[test]
    fn the_today_card_names_the_open_apps_each_limit_will_close() {
        let rules = Rules {
            app_limits: [
                ("Minecraft".to_string(), 45),
                ("*tetris*".to_string(), 30),
                ("roblox".to_string(), 60),
            ]
            .into(),
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["minecraft.exe".into(), "roblox.exe".into()],
                words: vec![],
                limit_mins: 90,
            }],
            ..Default::default()
        };
        let procs = [proc(1, "Minecraft.exe"), proc(2, "Tetris2.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();

        e.decide(
            &rules,
            &procs,
            tk_web(now, &[], owned(&procs, &[1, 2]), true),
        );
        let open = card(&rules, &e.usage);
        let apps = |name| open_on_card(&open, "per_app", name);
        assert_eq!(apps("Minecraft"), serde_json::json!(["Minecraft.exe"]));
        assert_eq!(apps("*tetris*"), serde_json::json!(["Tetris2.exe"]));
        assert_eq!(apps("roblox"), Value::Null, "Roblox is not open");
        assert_eq!(
            open_on_card(&open, "groups", "Games"),
            serde_json::json!(["Minecraft.exe"])
        );

        // Somebody who steps away leaves the game open, so it is still named.
        e.decide(
            &rules,
            &procs,
            tk_web(now, &[], owned(&procs, &[1, 2]), false),
        );
        assert_eq!(
            open_on_card(&card(&rules, &e.usage), "per_app", "Minecraft"),
            serde_json::json!(["Minecraft.exe"])
        );

        e.decide(&rules, &[], tk_web(now, &[], owned(&[], &[]), true));
        let closed = card(&rules, &e.usage);
        assert_eq!(open_on_card(&closed, "per_app", "Minecraft"), Value::Null);
        assert_eq!(open_on_card(&closed, "groups", "Games"), Value::Null);
    }

    /// A group reached by a page in the browser: the browser is what closes, so it is what is
    /// named. Two groups may share a name and then share a row's figures, so they share this too.
    #[test]
    fn the_today_card_names_the_browser_a_page_will_close() {
        let mut rules = with_group(worded(&[], &["roblox"], 60));
        rules.app_groups.push(AppGroup {
            name: "Roblox".into(),
            apps: vec!["Launcher.exe".into()],
            words: vec![],
            limit_mins: 60,
        });
        let procs = [proc(1, "msedge.exe"), proc(2, "Launcher.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &procs,
            tk_web(
                Instant::now(),
                &[(EDGE_ROBLOX, 30)],
                owned(&procs, &[1, 2]),
                true,
            ),
        );
        assert_eq!(
            open_on_card(&card(&rules, &e.usage), "groups", "Roblox"),
            serde_json::json!(["msedge.exe", "Launcher.exe"])
        );
    }

    /// The child chooses what programs are called and how many run, and this is written to disk
    /// every tick, so one limit keeps a few names and no more.
    #[test]
    fn a_limit_keeps_only_a_few_open_names() {
        let rules = Rules {
            app_limits: [("*game*".to_string(), 45)].into(),
            ..Default::default()
        };
        let procs: Vec<_> = (0..40)
            .map(|n| proc(n, &format!("game{n:02}.exe")))
            .collect();
        let pids: Vec<u32> = (0..40).collect();
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &pids), true),
        );
        assert_eq!(
            open_on_card(&card(&rules, &e.usage), "per_app", "*game*"),
            serde_json::json!(["game00.exe", "game01.exe", "game02.exe"])
        );
    }

    /// With nothing open the tally reads as it did before open apps were kept.
    #[test]
    fn a_tally_with_nothing_open_does_not_mention_it() {
        let json = Usage::default().to_json().unwrap();
        assert!(!json.contains("open"), "{json}");
    }

    /// How much more time a save gives, which decides whether the dashboard goes on to say what
    /// still closes: a save that gives nothing has nothing to explain.
    #[test]
    fn a_save_reports_the_most_any_limit_gained() {
        let base = Rules {
            daily_budget_mins: 60,
            app_limits: [
                ("minecraft.exe".to_string(), 45),
                ("off.exe".to_string(), 0),
            ]
            .into(),
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["minecraft.exe".into()],
                words: vec![],
                limit_mins: 90,
            }],
            ..Default::default()
        };
        let gained = |change: &dyn Fn(&mut Rules)| {
            let mut after = base.clone();
            change(&mut after);
            after.minutes_gained(&base, Weekday::Mon)
        };
        assert_eq!(gained(&|_| ()), 0, "saved unchanged");
        assert_eq!(gained(&|r| r.blocklist.push("a.exe".into())), 0);
        assert_eq!(gained(&|r| r.daily_budget_mins = 75), 15);
        assert_eq!(gained(&|r| r.daily_budget_mins = 30), 0, "less is no gain");
        let app = |r: &mut Rules, m| r.app_limits.insert("minecraft.exe".into(), m);
        assert_eq!(
            gained(&|r| {
                app(r, 65);
            }),
            20
        );
        assert_eq!(gained(&|r| r.app_groups[0].limit_mins = 120), 30);
        assert_eq!(
            gained(&|r| {
                app(r, 65);
                r.app_groups[0].limit_mins = 120;
            }),
            30,
            "the largest, not the sum"
        );
        // Off, by a zero or by removal, is the whole day; a limit that was already off gains
        // nothing by being set or by staying off.
        assert_eq!(gained(&|r| r.daily_budget_mins = 0), 24 * 60);
        assert_eq!(
            gained(&|r| {
                r.app_limits.remove("minecraft.exe");
            }),
            24 * 60
        );
        assert_eq!(gained(&|r| r.app_groups.clear()), 24 * 60);
        assert_eq!(
            gained(&|r| {
                r.app_limits.insert("off.exe".into(), 30);
            }),
            0
        );
        // Today's own daily limit is the one compared.
        assert_eq!(
            gained(&|r| r.budget_by_weekday = Some(vec![90, 60, 60, 60, 60, 60, 60])),
            30
        );
        assert_eq!(
            gained(&|r| r.budget_by_weekday = Some(vec![60, 90, 60, 60, 60, 60, 60])),
            0,
            "more on Tuesday is not more today"
        );
    }

    /// The address in a visit is matched and dropped: it reaches neither the stored day, nor the
    /// Today card, nor the history row written at rollover. `record_foreground` is the one place
    /// helper data is folded into the day, so a change that folded `web` in would fail here.
    #[test]
    fn a_visits_address_never_reaches_the_stored_day() {
        let rules = with_group(worded(&[], &["roblox"], 60));
        let mut e = RulesEnforcer::new(Usage::default());
        let secret = "roblox.com/users/123/private-profile";
        let key = format!("msedge.exe\nRoblox\n{secret}");
        let now = Instant::now();
        e.decide(&rules, &[], tk_web(now, &[(&key, 30)], None, true));
        e.record_foreground(
            crate::foreground::Sample {
                pages: [("Roblox".to_string(), 30)].into(),
                web: [(key.clone(), 30)].into(),
                ..Default::default()
            },
            TICK,
        );
        assert_eq!(
            e.usage.per_group_secs.get("Roblox"),
            Some(&30),
            "the visit did count"
        );

        let stored = serde_json::to_string(&e.usage).expect("the tally serialises");
        assert!(
            !stored.contains(secret),
            "address in the stored day: {stored}"
        );
        let card = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &e.usage,
            None,
            None,
            None,
        );
        assert!(
            !card.to_string().contains(secret),
            "address on the Today card: {card}"
        );

        let tomorrow = day().succ_opt().unwrap();
        let (prev, _) = e.decide_after_snapshot(
            &rules,
            &[],
            Tick {
                today: tomorrow,
                ..tk_active(now + MIN_RESET_GAP * 2, 0, true)
            },
        );
        let row = rollup_row(&prev, day(), None);
        assert!(
            !row.to_string().contains(secret),
            "address in the history row: {row}"
        );
    }

    #[test]
    fn validate_refuses_an_unusable_word_and_names_it() {
        for word in ["ab", "rob lox", "rob%lox"] {
            let err = with_group(worded(&[], &[word], 60))
                .validate()
                .expect_err(word);
            assert!(err.contains(word), "{err}");
        }
    }

    /// A word is stored as typed, so padding must not slip an unbounded string past the length
    /// bound that `normalise` applies only to the word it keeps.
    #[test]
    fn validate_bounds_a_words_raw_length_not_only_the_word_kept() {
        let padded = format!("{}abc", " ".repeat(10_000));
        let err = with_group(worded(&[], &[&padded], 60))
            .validate()
            .expect_err("ten thousand spaces and a word");
        assert!(err.contains("too long"), "{err}");
        // A `%` at each end is not part of the word, so the longest word may still have both.
        let at = format!("%{}%", "x".repeat(MAX_RULE_NAME));
        assert_eq!(with_group(worded(&[], &[&at], 60)).validate(), Ok(()));
        let over = format!("%{}%", "x".repeat(MAX_RULE_NAME + 1));
        assert!(with_group(worded(&[], &[&over], 60)).validate().is_err());
        let padded_at = format!("{}{}", " ".repeat(2), "x".repeat(MAX_RULE_NAME));
        assert_eq!(
            with_group(worded(&[], &[&padded_at], 60)).validate(),
            Ok(())
        );
        let padded_over = format!("{}{}", " ".repeat(3), "x".repeat(MAX_RULE_NAME));
        assert!(
            with_group(worded(&[], &[&padded_over], 60))
                .validate()
                .is_err()
        );
    }

    #[test]
    fn validate_accepts_usable_and_blank_words() {
        assert_eq!(
            with_group(worded(&[], &["%roblox%", "", "now.gg"], 60)).validate(),
            Ok(())
        );
    }

    #[test]
    fn validate_bounds_how_many_words_a_group_has() {
        let at: Vec<String> = (0..MAX_RULE_ENTRIES).map(|i| format!("word{i}")).collect();
        let mut group = worded(&[], &[], 60);
        group.words = at.clone();
        assert_eq!(with_group(group.clone()).validate(), Ok(()));
        group.words.push("oneword".into());
        assert!(with_group(group).validate().is_err());
    }

    /// Everything `has_targets` calls "nothing configured" must also be unable to act.
    ///
    /// The class, not an instance of it. `has_targets` discounts five different shapes, and each
    /// one is a promise that nothing in it can match a process — a promise kept by a *different*
    /// filter in a different place. The blocklist's filter was missing entirely, and fixing only
    /// the blocklist left the same hole in `app_limits` (which filters on the value and never
    /// looks at the key) and in `has_pool` (which asks whether `apps` is non-empty, not whether
    /// any entry could name anything). Both were measured killing a blank-named process while
    /// `has_targets` called them unconfigured.
    ///
    /// Written as a table over shapes rather than one test per shape, because the next collection
    /// added to `Rules` should fail here by omission if its author forgets the same filter.
    #[test]
    fn nothing_has_targets_discounts_can_ever_act() {
        let group = |apps: Vec<&str>, limit: u32| AppGroup {
            name: "Games".into(),
            apps: apps.into_iter().map(String::from).collect(),
            words: Vec::new(),
            limit_mins: limit,
        };
        let shapes: Vec<(&str, Rules)> = vec![
            (
                "a blocklist of blank rows",
                Rules {
                    blocklist: vec!["".into(), "   ".into()],
                    ..Default::default()
                },
            ),
            (
                "per-app limits that are all zero",
                Rules {
                    app_limits: [("game.exe".to_string(), 0u32)].into_iter().collect(),
                    ..Default::default()
                },
            ),
            (
                "a per-app limit under a blank name",
                Rules {
                    app_limits: [("   ".to_string(), 60u32)].into_iter().collect(),
                    ..Default::default()
                },
            ),
            (
                "a group with no pool",
                Rules {
                    app_groups: vec![group(vec!["game.exe"], 0)],
                    ..Default::default()
                },
            ),
            (
                "a group whose only member is blank",
                Rules {
                    app_groups: vec![group(vec!["", "  "], 60)],
                    ..Default::default()
                },
            ),
        ];

        // Ordinary names plus the two that normalise away — the ones a missing filter matches.
        let procs = [
            proc(1, "game.exe"),
            proc(2, "roblox.exe"),
            proc(3, ""),
            proc(4, "   "),
        ];

        for (label, rules) in shapes {
            assert_eq!(
                rules.tick_mode(),
                TickMode::Measure,
                "{label}: has_targets must discount this, or the enforcer scans the process \
                 table every 30s for a rule that can never fire"
            );

            // Two ticks, so anything that accrues has time to cross a one-minute limit.
            let mut e = RulesEnforcer::new(Usage::default());
            let now = Instant::now();
            e.decide(&rules, &procs, tk(now, 0));
            let actions = e.decide(&rules, &procs, tk(now, 0));
            assert!(
                actions.is_empty(),
                "{label}: discounted by `has_targets` and yet able to act — {actions:?}"
            );
        }
    }

    /// A blank row never reaches memory in the first place.
    ///
    /// `Targets::from_rules` filters blanks at the point of use and that is the guard that
    /// matters — a `Rules` built in code never passes through serde. This is the other half:
    /// dropping them on the way in keeps them out of `config.json`, off the dashboard as a
    /// phantom empty row, and out of `MAX_RULE_ENTRIES`, where a hundred blank rows would
    /// otherwise crowd out real ones.
    ///
    /// Done in `Deserialize` rather than in the POST handler deliberately. Two endpoints accept a
    /// `Rules` — `set_rules` and `save_routine`, the latter storing a preset applied later — and a
    /// third path loads one from disk. A `sanitize()` call would have to be remembered at each,
    /// and the one that forgot would be the one that reintroduced the row.
    #[test]
    fn blank_blocklist_rows_never_survive_deserialization() {
        let r: Rules = serde_json::from_str(r#"{"blocklist":["","   ","\t","game.exe"]}"#)
            .expect("rules with blank rows must still parse, not fail");
        assert_eq!(
            r.blocklist,
            vec!["game.exe".to_string()],
            "only rows that could name a process may survive"
        );

        // The same door a hand-edited config comes through, and the reason `has_targets` must
        // agree: an all-blank list is not a configured blocklist.
        let all_blank: Rules = serde_json::from_str(r#"{"blocklist":["",""]}"#).expect("parses");
        assert!(all_blank.blocklist.is_empty());
        assert_eq!(all_blank.tick_mode(), TickMode::Measure);
    }

    /// A blank blocklist entry must match nothing — including a process whose name is blank.
    ///
    /// `has_targets` discounts blank entries, and its doc once justified that by claiming
    /// `norm()` "can never match" them. It was wrong. `norm` is `trim` plus `to_lowercase`, so
    /// `""` and `"   "` both normalise to the empty string, and the empty string is a perfectly
    /// good key — it matches any process whose name trims to nothing.
    ///
    /// Found while proving that `TickMode::Measure` may skip the process scan. It is reachable on
    /// the enforcing path too, which is the one that kills: a parent needs only a real limit (so
    /// `has_targets` is true) plus one stray empty row in the blocklist, which an empty text input
    /// produces without ceremony. `validate` bounds the list's length and not its contents, and
    /// this codebase already assumes a hand-edited config can walk past validation entirely.
    ///
    /// Whether Windows ever reports a blank process name is unproven — `sysinfo` takes it from the
    /// toolhelp snapshot — so this is a latent defect, not an observed one. It is worth closing
    /// anyway, because the fix is to make `decide` agree with the predicate that already claims to
    /// describe it: `has_targets`'s own doc requires these predicates to match `Targets::from_rules`
    /// exactly, and the blocklist is the one collection that never passes through `Targets`.
    #[test]
    fn a_blank_blocklist_entry_matches_nothing() {
        let rules = Rules {
            daily_budget_mins: 60, // a real target, so this is the enforcing path
            blocklist: vec!["".into(), "   ".into()],
            ..Default::default()
        };
        assert_eq!(
            rules.tick_mode(),
            TickMode::Enforce,
            "a budget makes this the live killing path, blank entries and all"
        );

        let mut e = RulesEnforcer::new(Usage::default());
        let actions = e.decide(&rules, &[proc(9, "   ")], tk(Instant::now(), 0));

        assert!(
            actions.is_empty(),
            "a blank blocklist row must not become a kill-on-sight rule for blank-named \
             processes: {actions:?}"
        );
    }

    #[test]
    fn blocklist_produces_kill() {
        let rules = Rules {
            blocklist: vec!["Game.exe".into()], // case-insensitive
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "game.exe"), proc(11, "notepad.exe")];
        let actions = e.decide(&rules, &procs, tk(Instant::now(), 0));
        assert_eq!(
            actions,
            vec![
                RuleAction::Kill(10),
                stopped("game.exe", StopReason::Blocked)
            ],
            "a blocked app is closed AND the child is told which app and why"
        );
    }

    #[test]
    fn app_limit_kills_when_exceeded() {
        let rules = Rules {
            app_limits: [("game.exe".into(), 1)].into(), // 1 minute
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "game.exe")];
        let now = Instant::now();
        // First two 30s ticks = 60s = the 1-min limit → the second tick kills.
        let a1 = e.decide(&rules, &procs, tk(now, 0));
        assert!(a1.is_empty(), "30s in, under the limit");
        let a2 = e.decide(&rules, &procs, tk(now, 0));
        assert_eq!(
            a2,
            vec![
                RuleAction::Kill(10),
                stopped("game.exe", StopReason::AppLimit { limit_mins: 1 })
            ],
            "the notice carries the limit that fired, so the child is told a number they can \
             recognise rather than only that something closed"
        );

        // The third tick still kills — the app is still over — but says nothing more.
        let a3 = e.decide(&rules, &procs, tk(now, 0));
        assert_eq!(
            a3,
            vec![RuleAction::Kill(10)],
            "announced once per day: a relaunch loop must not be a way to raise dialogs"
        );
    }

    // ---- Warnings before a limit closes an app ----

    /// The limit warnings among `actions`, in order.
    fn limit_warnings(actions: &[RuleAction]) -> Vec<(WarnedLimit, u32)> {
        actions
            .iter()
            .filter_map(|a| match a {
                RuleAction::LimitWarning { limit, mins } => Some((limit.clone(), *mins)),
                _ => None,
            })
            .collect()
    }

    /// `limit_warnings` as (the name shown, minutes), which is what most tests here compare.
    fn warned(actions: &[RuleAction]) -> Vec<(String, u32)> {
        limit_warnings(actions)
            .into_iter()
            .map(|(l, m)| (l.name().to_string(), m))
            .collect()
    }

    /// The warnings over `ticks` active ticks of `rules` with `procs` open, as `warned` gives them.
    fn warned_over(
        e: &mut RulesEnforcer,
        rules: &Rules,
        procs: &[RunningProcess],
        ticks: usize,
    ) -> Vec<(String, u32)> {
        let now = Instant::now();
        (0..ticks)
            .flat_map(|_| warned(&e.decide(rules, procs, tk(now, 0))))
            .collect()
    }

    /// An enforcer on a day under way in which `app` has used `secs` of its limit.
    fn used_app(app: &str, secs: u64) -> RulesEnforcer {
        RulesEnforcer::new(Usage {
            day: Some(day()),
            per_app_secs: [(app.to_string(), secs)].into(),
            ..Default::default()
        })
    }

    fn at(names: &[(&str, u32)]) -> Vec<(String, u32)> {
        names.iter().map(|(n, m)| ((*n).to_string(), *m)).collect()
    }

    /// What the owner's son asked for: an app's own limit warns before it closes the app, at each
    /// of the PC's thresholds, under the app's name as its process gives it. Then it still closes
    /// exactly at the limit.
    #[test]
    fn an_app_limit_warns_at_15_5_and_1_minutes_on_the_way_down() {
        let rules = limited("game.exe", 20);
        let procs = [proc(10, "Game.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        let mut seen = Vec::new();
        let mut last = Vec::new();
        for _ in 0..40 {
            last = e.decide(&rules, &procs, tk(now, 0));
            seen.extend(limit_warnings(&last));
        }
        let app = WarnedLimit::App {
            app: "Game.exe".into(),
            limit_mins: 20,
        };
        assert_eq!(seen, [(app.clone(), 15), (app.clone(), 5), (app, 1)]);
        assert_eq!(
            kills(&last),
            [10],
            "and the 40th tick, at 20 minutes, closes it"
        );
    }

    /// A parent lowering a limit while its app is closed crosses thresholds with nothing open to
    /// warn about. The same change with the app open does warn, of the 9 minutes it leaves: that
    /// contrast is what shows the silence comes from the app being closed.
    #[test]
    fn a_limit_lowered_while_its_app_is_closed_says_nothing() {
        let now = Instant::now();
        let open = [proc(10, "Game.exe")];
        for (procs, expected) in [(&[][..], at(&[])), (&open[..], at(&[("Game.exe", 9)]))] {
            let mut e = used_app("game.exe", 10 * 60);
            e.decide(&limited("game.exe", 30), procs, tk(now, 0));
            let a = e.decide(&limited("game.exe", 20), procs, tk(now, 0));
            assert_eq!(warned(&a), expected, "open: {}", !procs.is_empty());
        }
    }

    /// A parent lowering a limit below what is already used: the app closes with its closing
    /// notice and nothing else, not "1 minute left!" in the same breath. And the countdown stands
    /// down, so time given back afterwards starts it afresh rather than announcing a threshold
    /// from before the closing.
    #[test]
    fn a_spent_limit_says_nothing_beside_its_closing_notice() {
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        let mut e = used_app("game.exe", 10 * 60);
        let primed = e.decide(&limited("game.exe", 13), &open, tk(now, 0));
        assert!(
            warned(&primed).is_empty(),
            "two minutes left primes: {primed:?}"
        );
        let spent = e.decide(&limited("game.exe", 5), &open, tk(now, 0));
        assert_eq!(
            spent,
            vec![
                RuleAction::Kill(10),
                stopped("Game.exe", StopReason::AppLimit { limit_mins: 5 })
            ]
        );
        let back = e.decide(&limited("game.exe", 13), &open, tk(now, 0));
        assert!(
            warned(&back).is_empty(),
            "a minute and a half back primes: {back:?}"
        );
    }

    /// A group warns once for its pool, however many of its apps are open, and says which open
    /// apps will close: each once, however many processes or casings it runs under, and not the
    /// member that is not open.
    #[test]
    fn a_group_warns_once_for_its_pool_and_names_each_open_app_once() {
        let rules = Rules {
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec![
                    "Minecraft.exe".into(),
                    "roblox.exe".into(),
                    "tetris.exe".into(),
                ],
                words: vec![],
                limit_mins: 20,
            }],
            ..Default::default()
        };
        let procs = [
            proc(1, "Minecraft.exe"),
            proc(2, "minecraft.exe"),
            proc(3, "roblox.exe"),
        ];
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        let seen: Vec<_> = (0..40)
            .flat_map(|_| limit_warnings(&e.decide(&rules, &procs, tk(now, 0))))
            .collect();
        let games = WarnedLimit::Group {
            name: "Games".into(),
            limit_mins: 20,
            closes: vec!["Minecraft.exe".into(), "roblox.exe".into()],
        };
        assert_eq!(seen, [(games.clone(), 15), (games.clone(), 5), (games, 1)]);
    }

    /// A `*` limit is announced by the text the parent wrote, and names what will close: each
    /// program it meets, and the browser showing a page it meets.
    #[test]
    fn a_star_limit_warns_by_its_own_name_and_names_what_closes() {
        let procs = [
            proc(1, "RobloxPlayerBeta.exe"),
            proc(2, "YellowRoblox.exe"),
            proc(3, "notepad.exe"),
            proc(4, "msedge.exe"),
        ];
        let child = owned(&procs, &[1, 2, 3, 4]);
        let rules = limited("*Roblox*", 20);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        let seen: Vec<_> = (0..40)
            .flat_map(|_| {
                limit_warnings(&e.decide(
                    &rules,
                    &procs,
                    tk_web(now, &[(EDGE_ROBLOX, 10)], child.clone(), true),
                ))
            })
            .collect();
        let star = WarnedLimit::Pattern {
            name: "*Roblox*".into(),
            limit_mins: 20,
            closes: vec![
                "msedge.exe".into(),
                "RobloxPlayerBeta.exe".into(),
                "YellowRoblox.exe".into(),
            ],
        };
        assert_eq!(seen, [(star.clone(), 15), (star.clone(), 5), (star, 1)]);
    }

    /// A blocked app is closed on sight, with no time involved, so it gets no warning, even when
    /// it also has a limit that counts each tick it is seen.
    #[test]
    fn a_blocked_app_is_never_warned_for_its_limit() {
        let rules = Rules {
            app_limits: [("game.exe".into(), 20)].into(),
            ..blocking(&["game.exe"])
        };
        let mut e = RulesEnforcer::new(Usage::default());
        assert_eq!(
            warned_over(&mut e, &rules, &[proc(10, "Game.exe")], 40),
            at(&[])
        );
    }

    /// When the PC's budget runs out before the app's limit, the PC's own countdown is the one
    /// that matters, and a second popup for the same ending would be noise.
    #[test]
    fn no_app_warning_when_the_pcs_budget_ends_first() {
        let rules = Rules {
            app_limits: [("game.exe".into(), 40)].into(),
            ..budget(30)
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        let procs = [proc(10, "Game.exe")];
        let mut pc = Vec::new();
        let mut app = Vec::new();
        for _ in 0..80 {
            let a = e.decide(&rules, &procs, tk(now, 0));
            app.extend(warned(&a));
            pc.extend(warnings(a));
        }
        assert_eq!(pc, crate::countdown::WARN_AT_MINS, "the PC warned");
        assert_eq!(app, at(&[]), "and the app did not");
    }

    /// Both sides of the bound. With the budget and the app's limit equal, the PC ends at the
    /// same minute, so the PC warns and the app does not; one minute more on the PC lets every one
    /// of the app's warnings through.
    #[test]
    fn on_a_tie_the_pc_warns_and_one_minute_more_lets_the_app_warn() {
        let procs = [proc(10, "Game.exe")];
        let all = at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)]);
        for (budget_mins, expected) in [(20, at(&[])), (21, all)] {
            let rules = Rules {
                app_limits: [("game.exe".into(), 20)].into(),
                ..budget(budget_mins)
            };
            let mut e = RulesEnforcer::new(Usage::default());
            assert_eq!(
                warned_over(&mut e, &rules, &procs, 40),
                expected,
                "budget {budget_mins}"
            );
        }
    }

    /// A budget set to only warn does not end the PC's time, so a day spent past it still gets
    /// every app warning. Lock and Shutdown do end it.
    #[test]
    fn a_warn_only_budget_does_not_count_as_the_pc_ending() {
        let procs = [proc(10, "Game.exe")];
        let all = at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)]);
        for (action, expected) in [
            (EnforceAction::Warn, all),
            (EnforceAction::Lock, at(&[])),
            (EnforceAction::Shutdown, at(&[])),
        ] {
            let rules = Rules {
                app_limits: [("game.exe".into(), 20)].into(),
                budget_action: action,
                ..budget(1)
            };
            let mut e = RulesEnforcer::new(Usage {
                day: Some(day()),
                total_secs: 60 * 60,
                ..Default::default()
            });
            assert_eq!(
                warned_over(&mut e, &rules, &procs, 40),
                expected,
                "{action:?}"
            );
        }
    }

    /// Bedtime ends the PC's time too: while the window is open (0), or when it opens at or before
    /// the app's limit, the app's warning is left to bedtime's own. Both sides of the bound.
    #[test]
    fn no_app_warning_when_bedtime_comes_first() {
        let rules = limited("game.exe", 20);
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        for (bedtime, expected) in [
            (Some(0), at(&[])),
            (Some(3), at(&[])),
            (Some(5), at(&[])),
            (Some(6), at(&[("Game.exe", 5)])),
            (None, at(&[("Game.exe", 5)])),
        ] {
            // 13.5 minutes used: the first tick reads 6 left, the second crosses 5.
            let mut e = used_app("game.exe", 810);
            e.decide(&rules, &open, tk(now, 0));
            let a = e.decide(
                &rules,
                &open,
                Tick {
                    bedtime_in: bedtime,
                    ..tk(now, 0)
                },
            );
            assert_eq!(warned(&a), expected, "bedtime in {bedtime:?}");
        }
    }

    /// A threshold crossed while nobody is at the PC (a parent lowering the limit while the screen
    /// is locked) is told when they are back, not to a locked screen, with the minutes left then.
    #[test]
    fn a_warning_waits_for_somebody_at_the_pc() {
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        let mut e = used_app("game.exe", 10 * 60);
        e.decide(&limited("game.exe", 30), &open, tk(now, 0));
        let away = e.decide(&limited("game.exe", 20), &open, tk_active(now, 0, false));
        assert_eq!(warned(&away), at(&[]), "nobody to tell");
        let back = e.decide(&limited("game.exe", 20), &open, tk(now, 0));
        assert_eq!(warned(&back), at(&[("Game.exe", 9)]));
    }

    /// More time for an app re-arms its warnings, as a grant re-arms the PC's: the child is told
    /// again on the way down to the new limit.
    #[test]
    fn more_time_for_an_app_re_arms_its_warnings() {
        let procs = [proc(10, "Game.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        assert_eq!(
            warned_over(&mut e, &limited("game.exe", 20), &procs, 30),
            at(&[("Game.exe", 15), ("Game.exe", 5)])
        );
        assert_eq!(
            warned_over(&mut e, &limited("game.exe", 50), &procs, 50),
            at(&[("Game.exe", 15)])
        );
    }

    /// App names and group names are separate: a group called like an app keeps its own
    /// countdown, so the app's warnings come at the app's own minutes, each once.
    #[test]
    fn a_group_named_like_an_app_keeps_its_own_countdown() {
        let rules = Rules {
            app_limits: [("game.exe".into(), 20)].into(),
            app_groups: vec![AppGroup {
                name: "game.exe".into(),
                apps: vec!["game.exe".into()],
                words: vec![],
                limit_mins: 40,
            }],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        assert_eq!(
            warned_over(&mut e, &rules, &[proc(10, "Game.exe")], 40),
            at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)])
        );
    }

    /// Two groups may share a name, and then share a tally. Each still counts down against its
    /// own limit, each threshold once, rather than one countdown read two ways every tick.
    #[test]
    fn groups_sharing_a_name_count_down_apart() {
        let group = |limit_mins| AppGroup {
            name: "Games".into(),
            apps: vec!["game.exe".into()],
            words: vec![],
            limit_mins,
        };
        let rules = Rules {
            app_groups: vec![group(20), group(40)],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        assert_eq!(
            warned_over(&mut e, &rules, &[proc(10, "Game.exe")], 40),
            at(&[("Games", 15), ("Games", 5), ("Games", 1)])
        );
    }

    /// One countdown per configured limit, and no more: a limit taken away takes its countdown
    /// with it, so the map cannot outgrow the rules.
    #[test]
    fn a_removed_limit_drops_its_countdown() {
        let procs = [proc(10, "Game.exe"), proc(11, "Other.exe")];
        let both = Rules {
            app_limits: [("game.exe".into(), 20), ("other.exe".into(), 20)].into(),
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        warned_over(&mut e, &both, &procs, 2);
        assert_eq!(e.limit_countdowns.len(), 2);
        warned_over(&mut e, &limited("game.exe", 20), &procs, 1);
        assert_eq!(e.limit_countdowns.len(), 1);
    }

    /// The first reading after a restart primes, as the PC's countdown does: four minutes left
    /// says nothing about 15 or 5, which were announced before the restart, and still warns at 1.
    #[test]
    fn a_restart_partway_down_does_not_replay_an_apps_warnings() {
        let mut e = used_app("game.exe", 16 * 60);
        assert_eq!(
            warned_over(&mut e, &limited("game.exe", 20), &[proc(10, "Game.exe")], 8),
            at(&[("Game.exe", 1)])
        );
    }

    /// The countdown follows a limit while its app is closed too, so a threshold crossed then (a
    /// parent lowering the limit) is not announced, out of date, when the app is opened again:
    /// "15 minutes left" with nine left would promise more than there is.
    #[test]
    fn a_threshold_crossed_while_its_app_was_closed_is_not_announced_when_it_reopens() {
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        let mut e = used_app("game.exe", 10 * 60);
        e.decide(&limited("game.exe", 30), &open, tk(now, 0));
        let closed = e.decide(&limited("game.exe", 20), &[], tk(now, 0));
        assert_eq!(warned(&closed), at(&[]), "nothing open to warn");
        let reopened = e.decide(&limited("game.exe", 20), &open, tk(now, 0));
        assert_eq!(
            warned(&reopened),
            at(&[]),
            "15 was crossed while it was closed, and nine minutes left crosses nothing new"
        );
    }

    /// A warning skipped because bedtime comes first is still counted as crossed: once bedtime is
    /// out of the way (curfew switched off, say), the same threshold is not announced late.
    #[test]
    fn a_warning_skipped_for_bedtime_is_not_said_later() {
        let rules = limited("game.exe", 20);
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        // 13.5 minutes used: 6 left, then 5 (skipped for bedtime), then 5 again.
        let mut e = used_app("game.exe", 810);
        e.decide(&rules, &open, tk(now, 0));
        let skipped = e.decide(
            &rules,
            &open,
            Tick {
                bedtime_in: Some(3),
                ..tk(now, 0)
            },
        );
        assert_eq!(warned(&skipped), at(&[]), "bedtime comes first");
        let later = e.decide(&rules, &open, tk(now, 0));
        assert_eq!(warned(&later), at(&[]), "5 was crossed a tick ago");
    }

    /// A routine about to start below what is already used ends the PC's time as a budget does,
    /// read the way the PC's countdown reads it, so the app's warning gives way to the PC's.
    #[test]
    fn no_app_warning_when_a_routine_about_to_start_ends_the_pc_first() {
        let rules = limited("game.exe", 20);
        let open = [proc(10, "Game.exe")];
        let now = Instant::now();
        // A routine with a one-minute budget, three minutes away: met the moment it starts.
        for (coming, expected) in [(vec![(3, 1)], at(&[])), (vec![], at(&[("Game.exe", 5)]))] {
            let mut e = used_app("game.exe", 810);
            e.decide(&rules, &open, tk(now, 0));
            let a = e.decide(&rules, &open, tk_ahead(now, coming.clone(), true));
            assert_eq!(warned(&a), expected, "coming {coming:?}");
        }
    }

    /// A routine, or an edit, can lower a limit to just above what is already used. The warning
    /// then gives the minutes there are, not the threshold it passed: "15 minutes left" with 6 to
    /// go is a promise the limit breaks.
    #[test]
    fn a_limit_lowered_mid_day_is_announced_with_the_minutes_it_leaves() {
        let procs = [proc(10, "Game.exe")];
        for (used_mins, left) in [(23, 6), (27, 2)] {
            let mut e = used_app("game.exe", used_mins * 60);
            let before = warned_over(&mut e, &limited("game.exe", 60), &procs, 1);
            assert_eq!(before, at(&[]), "well inside the usual limit");
            let after = warned_over(&mut e, &limited("game.exe", 30), &procs, 1);
            assert_eq!(after, at(&[("Game.exe", left)]));
        }
    }

    /// The rules of the next two tests: `game.exe` with a limit of its own, and one group.
    fn app_and_group(app_mins: u32, member: &str, pool_mins: u32) -> Rules {
        Rules {
            app_limits: [("game.exe".into(), app_mins)].into(),
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec![member.into()],
                words: vec![],
                limit_mins: pool_mins,
            }],
            ..Default::default()
        }
    }

    /// When a group that closes the app runs out first, the group's warning, which names the app,
    /// is the true one: the app's own "15 minutes left" beside the group's "5 minutes left" would
    /// contradict it. A group the app is not in leaves the app's warnings alone.
    #[test]
    fn no_app_warning_when_a_group_closing_it_ends_first() {
        let procs = [proc(10, "Game.exe"), proc(11, "Other.exe")];
        let all = at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)]);
        for (member, expected) in [("game.exe", at(&[])), ("other.exe", all)] {
            let mut e = RulesEnforcer::new(Usage::default());
            let seen = warned_over(&mut e, &app_and_group(40, member, 30), &procs, 80);
            let pool = seen.iter().filter(|(n, _)| n == "Games").count();
            let app: Vec<_> = seen.into_iter().filter(|(n, _)| n == "Game.exe").collect();
            assert_eq!(pool, 3, "the group warns either way, member {member}");
            assert_eq!(app, expected, "member {member}");
        }
    }

    /// Both sides of the bound. With the group's pool and the app's limit equal, both close the
    /// app at the same minute, so the group warns and the app does not; one minute more on the
    /// pool lets every one of the app's warnings through.
    #[test]
    fn on_a_tie_the_group_warns_and_one_minute_more_lets_the_app_warn() {
        let procs = [proc(10, "Game.exe")];
        let all = at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)]);
        for (pool_mins, expected) in [(20, at(&[])), (21, all)] {
            let mut e = RulesEnforcer::new(Usage::default());
            let seen = warned_over(
                &mut e,
                &app_and_group(20, "game.exe", pool_mins),
                &procs,
                40,
            );
            let app: Vec<_> = seen.into_iter().filter(|(n, _)| n == "Game.exe").collect();
            assert_eq!(app, expected, "pool {pool_mins}");
        }
    }

    /// A `*` limit that closes the app gives way the same way, and one that meets only other
    /// programs leaves the app's warnings alone.
    #[test]
    fn no_app_warning_when_a_star_limit_closing_it_ends_first() {
        let procs = [proc(10, "Game.exe"), proc(11, "Other.exe")];
        let child = owned(&procs, &[10, 11]);
        let all = at(&[("Game.exe", 15), ("Game.exe", 5), ("Game.exe", 1)]);
        for (star, expected) in [("*game*", at(&[])), ("*other*", all)] {
            let rules = Rules {
                app_limits: [("game.exe".into(), 40), (star.into(), 30)].into(),
                ..Default::default()
            };
            let mut e = RulesEnforcer::new(Usage::default());
            let now = Instant::now();
            let seen: Vec<_> = (0..80)
                .flat_map(|_| {
                    warned(&e.decide(&rules, &procs, tk_web(now, &[], child.clone(), true)))
                })
                .collect();
            let starred = seen.iter().filter(|(n, _)| n == star).count();
            let app: Vec<_> = seen.into_iter().filter(|(n, _)| n == "Game.exe").collect();
            assert_eq!(starred, 3, "the `*` limit warns either way, {star}");
            assert_eq!(app, expected, "{star}");
        }
    }

    /// The advance warnings among `actions`, in order.
    fn warnings(actions: impl IntoIterator<Item = RuleAction>) -> Vec<u32> {
        actions
            .into_iter()
            .filter_map(|a| match a {
                RuleAction::TimeWarning(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// Collect the advance warnings emitted over `ticks` ticks of `rules`.
    fn countdown_over(e: &mut RulesEnforcer, rules: &Rules, extra: u32, ticks: usize) -> Vec<u32> {
        let base = Instant::now();
        warnings((0..ticks).flat_map(|_| e.decide(rules, &[], tk(base, extra))))
    }

    /// `n` distinct process names, `{prefix}0.exe` onwards.
    fn exe_names(prefix: &str, n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}{i}.exe")).collect()
    }

    /// The module's standard fixture: a Lock-mode `Rules` with an `mins`-minute daily budget.
    /// One minute is 60s, i.e. exactly two [`TICK`]s — which is why most tests here use `budget(1)`.
    fn budget(mins: u32) -> Rules {
        Rules {
            daily_budget_mins: mins,
            budget_action: EnforceAction::Lock,
            ..Default::default()
        }
    }

    /// `remaining_mins` must clamp, not truncate. Both the parent dashboard and the child's own
    /// page derive remaining time from this; `as u32` on an absurd tally wraps to a small number,
    /// which reads as "plenty of budget left" — enforcement inverted, in the UI, silently.
    /// `child_status` used to do exactly that cast while `today_summary` clamped.
    #[test]
    fn remaining_mins_clamps_an_absurd_tally_instead_of_wrapping() {
        let huge = Usage {
            day: Some(day()),
            total_secs: u64::MAX,
            ..Default::default()
        };
        assert_eq!(huge.remaining_mins(60), Some(0), "spent, not 'plenty left'");

        let normal = Usage {
            day: Some(day()),
            total_secs: 40 * 60,
            ..Default::default()
        };
        assert_eq!(normal.remaining_mins(60), Some(20));
        assert_eq!(normal.remaining_mins(0), None, "no budget today");
    }

    /// The two child-facing strings that only the enforcement loop ever builds.
    ///
    /// Found by the first coverage run this project has had: `budget_countdown_message` below was
    /// pinned, but its two neighbours were reachable *only* from `run_rules_enforcer`, which no
    /// test drives — so both Dutch translations shipped with nothing asserting them. A wrong or
    /// empty `Nl` arm would have reached a child's screen with every gate green.
    ///
    /// Pins the property that survives rewording: each language says something, says something
    /// *different* from the others (a copy-pasted English arm is the likely mistake), and names
    /// the number it was given.
    /// The child is at the machine, so the address has to work from there: `localhost`, which
    /// needs no DHCP lease or machine name, is a SAN on the generated certificate, and is admitted
    /// by the LAN gate as loopback. The port is the configured one — `install --port N` moves it,
    /// and a wrong port is worse than no address.
    #[test]
    fn the_child_is_told_where_to_ask_at_an_address_that_works_from_the_machine() {
        for lang in Language::ALL {
            let hint = ask_hint(9443, lang, false).expect("a hint when curfew is not open");
            assert!(
                hint.contains("https://localhost:9443/ask"),
                "{lang:?}: the address must be reachable from the child's own PC: {hint}"
            );
            assert!(
                !hint.contains("8443"),
                "{lang:?}: the port must come from config, not a hardcoded default: {hint}"
            );
        }
        let en = ask_hint(8443, Language::En, false).unwrap();
        let nl = ask_hint(8443, Language::Nl, false).unwrap();
        assert_ne!(en, nl, "one language was never translated");
    }

    /// The reported evening, from the child's side. A grant cannot move bedtime, so while the
    /// window is open "ask for more time" is a promise the system cannot keep — and the parent
    /// would be the one left saying no to a request that was never going to work.
    #[test]
    fn no_one_is_invited_to_ask_while_bedtime_is_shutting_the_machine_down() {
        for lang in Language::ALL {
            assert_eq!(
                ask_hint(8443, lang, true),
                None,
                "{lang:?}: asking cannot help once the curfew window is open"
            );
        }
    }

    /// The dashboard is told the verdict, not just the number — and the verdict is the server's.
    ///
    /// The client must not own the threshold. `RENEW_WARN_DAYS` already has three readers in this
    /// crate and the phone app is a fourth, reading it from `tests/golden/limits.json`; a hard-coded
    /// `30` in `app.js` would be a fifth, in the one place nobody would think to grep. Sending
    /// `cert_expiring` means the browser compares nothing.
    ///
    /// The boundary is asserted rather than a comfortable middle value, because the off-by-one
    /// between `doctor` and the startup log — the defect `cert::renewal_due` was extracted to fix
    /// — lived on exactly this day and nowhere else.
    #[test]
    fn the_dashboard_is_told_whether_the_certificate_is_due_for_renewal() {
        let rules = Rules::default();
        let usage = Usage::default();
        let verdict = |days: Option<u64>| {
            let s = today_summary(
                &rules,
                day(),
                Adjustments::new(0, None),
                &usage,
                None,
                days,
                None,
            );
            (s["cert_days_left"].clone(), s["cert_expiring"].clone())
        };

        let warn_days = crate::cert::RENEW_WARN_DAYS;
        assert_eq!(verdict(Some(warn_days + 1)).1, serde_json::json!(false));
        assert_eq!(
            verdict(Some(warn_days)).1,
            serde_json::json!(true),
            "the boundary day is inside the window — this is the exact day on which `doctor` and \
             the service log used to disagree"
        );
        assert_eq!(
            verdict(Some(0)).1,
            serde_json::json!(true),
            "already expired"
        );

        let (days, expiring) = verdict(None);
        assert_eq!(
            days,
            serde_json::json!(null),
            "an unreadable certificate is `null`, never a number — a client cannot be allowed to \
             render an invented figure as reassurance"
        );
        assert_eq!(
            expiring,
            serde_json::json!(false),
            "and unknown is not an alarm: a missing cert file is `doctor`'s problem to report, \
             not a banner telling a parent their certificate is lapsing when nobody measured it"
        );
    }

    /// Every reason an app can be stopped for says something, in every language, and names the
    /// thing the child needs in order to act on it.
    ///
    /// Walks `Language::ALL` and all three variants, so the matrix cannot be added to on one axis
    /// without the other — a fourth `StopReason` fails here on the day it lands, and so does a
    /// third language. That is the whole reason this crate builds child-facing text in functions
    /// rather than inline: the two strings it ever shipped untranslated were the two written as
    /// bare literals, because a literal has nothing to walk.
    ///
    /// Pins what survives rewording rather than the wording: the app is named, the number is
    /// named where there is one, the group leads where a group is what ran out, and no two
    /// languages agree — a copy-pasted English arm being the likely mistake and an invisible one.
    #[test]
    fn every_reason_an_app_was_closed_is_explained_in_every_language() {
        let reasons = [
            StopReason::Blocked,
            StopReason::AppLimit { limit_mins: 40 },
            StopReason::GroupPool {
                group: "Games".into(),
                limit_mins: 90,
            },
        ];

        for reason in &reasons {
            let said: Vec<String> = Language::ALL
                .iter()
                .map(|&l| app_stopped_message("Minecraft.exe", reason, l))
                .collect();

            for (lang, text) in Language::ALL.iter().zip(&said) {
                assert!(
                    text.contains("Minecraft.exe"),
                    "{lang:?}/{reason:?}: the notice must name the app, or it explains nothing \
                     about the window that just vanished: {text}"
                );
                if let Some(mins) = reason.limit_mins() {
                    assert!(
                        text.contains(&mins.to_string()),
                        "{lang:?}/{reason:?}: the limit that fired is the number the child can \
                         recognise and ask about: {text}"
                    );
                }
                if let Some(group) = reason.group() {
                    assert!(
                        text.starts_with(group),
                        "{lang:?}/{reason:?}: a spent POOL is not a property of the app — leading \
                         with the app sends a parent looking for a per-app limit that does not \
                         exist: {text}"
                    );
                }
            }

            let mut unique = said.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(
                unique.len(),
                said.len(),
                "{reason:?}: two languages produced the same sentence, so one was never \
                 translated: {said:?}"
            );
        }

        // Anti-tautology: the loop above is vacuous if the variant list ever shrinks to one, and
        // the three-variant shape is the thing `StopReason` exists for.
        assert_eq!(
            reasons.len(),
            3,
            "a StopReason variant was added or removed without this"
        );
    }

    /// The announcement retires with the day, not with the process.
    ///
    /// The once-per-day rule is keyed on a set that `decide` clears, and the clear has to happen
    /// **before** `accrue` — which is what performs the rollover and stamps the new day. Read it
    /// afterwards and the comparison is today-against-today, which never fires: every app would
    /// then be announced once per *service lifetime*, so a child who hit a limit on Monday would
    /// be silently killed for the rest of the week.
    #[test]
    fn a_new_day_earns_a_fresh_explanation() {
        let rules = Rules {
            blocklist: vec!["game.exe".into()],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "game.exe")];
        let now = Instant::now();

        let mut t = tk(now, 0);
        t.today = day();
        assert_eq!(
            e.decide(&rules, &procs, t),
            vec![
                RuleAction::Kill(10),
                stopped("game.exe", StopReason::Blocked)
            ]
        );

        let mut same_day = tk(now, 0);
        same_day.today = day();
        assert_eq!(
            e.decide(&rules, &procs, same_day),
            vec![RuleAction::Kill(10)],
            "still the same day: no second notice"
        );

        let mut tomorrow = tk(now, 0);
        tomorrow.today = day().succ_opt().unwrap();
        assert_eq!(
            e.decide(&rules, &procs, tomorrow),
            vec![
                RuleAction::Kill(10),
                stopped("game.exe", StopReason::Blocked)
            ],
            "a new day explains itself again — the rule still applies and they are owed the reason"
        );
    }

    /// The other half of that rule, and the reason it is scoped to "window open" rather than
    /// "bedtime is coming". With twenty minutes until bedtime and screen time gone now, asking is
    /// still worth doing — the child would get the minutes in between.
    #[test]
    fn the_invitation_survives_a_bedtime_that_has_not_arrived() {
        assert!(ask_hint(8443, Language::En, false).is_some());
    }

    /// The hint is appended, never substituted — a child who cannot act on the address still has
    /// to be told what is happening to their machine.
    #[test]
    fn the_countdown_still_says_what_it_always_said() {
        let plain = budget_countdown_message(5, Language::En);
        let with = with_hint(plain.clone(), Some("Need more? https://localhost:8443/ask"));
        assert!(
            with.starts_with(&plain),
            "the warning itself must survive: {with}"
        );
        assert!(with.contains("/ask"));
        assert_eq!(
            with_hint(plain.clone(), None),
            plain,
            "with no hint the message is untouched"
        );
    }

    #[test]
    fn every_language_has_its_own_lock_and_limit_wording() {
        let locks: Vec<String> = Language::ALL
            .iter()
            .map(|&l| lock_warning_message(30, l))
            .collect();
        for (lang, msg) in Language::ALL.iter().zip(&locks) {
            assert!(!msg.trim().is_empty(), "{lang:?} has no lock warning");
            assert!(
                msg.contains("30"),
                "{lang:?} lock warning drops the seconds: {msg}"
            );
        }
        for (i, a) in locks.iter().enumerate() {
            for b in &locks[i + 1..] {
                assert_ne!(
                    a, b,
                    "two languages share a lock warning — one was never translated"
                );
            }
        }

        // The shutdown notice, which until now was a bare English literal. It is the harsher of
        // the two budget endings — `budget_action` picks between this and the lock warning above —
        // and it was the only one of the pair that a Dutch install showed in English.
        let shutdowns: Vec<&str> = Language::ALL.iter().map(|&l| shutdown_message(l)).collect();
        for (lang, msg) in Language::ALL.iter().zip(&shutdowns) {
            assert!(!msg.trim().is_empty(), "{lang:?} has no shutdown notice");
        }
        for (i, a) in shutdowns.iter().enumerate() {
            for b in &shutdowns[i + 1..] {
                assert_ne!(
                    a, b,
                    "two languages share a shutdown notice — one was never translated"
                );
            }
        }

        let limits: Vec<&str> = Language::ALL
            .iter()
            .map(|&l| limit_reached_message(l))
            .collect();
        for (lang, msg) in Language::ALL.iter().zip(&limits) {
            assert!(
                !msg.trim().is_empty(),
                "{lang:?} has no limit-reached message"
            );
        }
        for (i, a) in limits.iter().enumerate() {
            for b in &limits[i + 1..] {
                assert_ne!(
                    a, b,
                    "two languages share a limit message — one was never translated"
                );
            }
        }
    }

    /// Mirror of curfew's `bedtime_messages_read_naturally_at_every_threshold`. Both message
    /// tables hand-write the singular case, so both need pinning — otherwise adding a threshold
    /// breaks one of them and only the other reaches CI.
    #[test]
    fn budget_countdown_messages_read_naturally_at_every_threshold() {
        for m in crate::countdown::WARN_AT_MINS {
            // Both languages, because a translation that pluralises "1 minuten" is exactly the
            // trap the singular arms exist to avoid, and English passing says nothing about Dutch.
            // Derived from `Language::ALL` so a third language cannot be added past this test.
            for lang in Language::ALL {
                let msg = budget_countdown_message(m, lang);
                assert!(
                    msg.contains(&m.to_string()),
                    "{msg} should name the minutes"
                );
                assert!(
                    !msg.contains("1 minutes") && !msg.contains("1 minuten"),
                    "singular must not be pluralised ({lang:?}): {msg}"
                );
                assert!(!msg.is_empty(), "{lang:?} must have a string for {m}");
            }
        }
    }

    /// A limit lowered past a threshold announces the minutes there are, so every number can be
    /// said: 2 to 5 as 5 is, with the advice to save, and more than 5 as 15 is.
    #[test]
    fn minutes_between_the_thresholds_are_worded_like_the_threshold_above_them() {
        let app = WarnedLimit::App {
            app: "Roblox.exe".into(),
            limit_mins: 60,
        };
        for lang in Language::ALL {
            let budget = |m| budget_countdown_message(m, lang);
            let limit = |m| limit_warning_message(&app, m, lang);
            for (few, some, fifteen) in [
                (budget(2), budget(6), budget(15)),
                (limit(2), limit(6), limit(15)),
            ] {
                assert_eq!(some, fifteen.replace("15", "6"), "{lang:?}");
                assert_ne!(few, fifteen.replace("15", "2"), "{lang:?}");
            }
            assert_eq!(budget(2), budget(5).replace('5', "2"), "{lang:?}");
            assert_eq!(limit(2), limit(5).replace('5', "2"), "{lang:?}");
        }
    }

    /// An app's own limit is announced under the app's name, at every threshold, in every
    /// language, with the minutes in it, and the singular kept singular.
    #[test]
    fn a_limit_warning_names_the_limit_in_every_language_at_every_threshold() {
        let app = WarnedLimit::App {
            app: "Roblox.exe".into(),
            limit_mins: 60,
        };
        for lang in Language::ALL {
            for m in crate::countdown::WARN_AT_MINS {
                let text = limit_warning_message(&app, m, lang);
                assert!(text.starts_with("Roblox.exe: "), "{text}");
                assert!(text.contains(&m.to_string()), "{text}");
                assert!(
                    !text.contains("1 minutes") && !text.contains("1 minuten"),
                    "{text}"
                );
            }
        }
        assert_eq!(
            limit_warning_message(&app, 15, Language::En),
            "Roblox.exe: 15 minutes left today."
        );
        assert_eq!(
            limit_warning_message(&app, 5, Language::En),
            "Roblox.exe: 5 minutes left today — good time to save."
        );
        assert_eq!(
            limit_warning_message(&app, 1, Language::En),
            "Roblox.exe: 1 minute left!"
        );
        assert_eq!(
            limit_warning_message(&app, 15, Language::Nl),
            "Roblox.exe: nog 15 minuten vandaag."
        );
        assert_eq!(
            limit_warning_message(&app, 5, Language::Nl),
            "Roblox.exe: nog 5 minuten — sla je werk even op."
        );
        assert_eq!(
            limit_warning_message(&app, 1, Language::Nl),
            "Roblox.exe: nog 1 minuut!"
        );
        assert_eq!(
            limit_warning_message(&app, 15, Language::Tr),
            "Roblox.exe: bugün 15 dakika kaldı."
        );
        assert_eq!(
            limit_warning_message(&app, 5, Language::Tr),
            "Roblox.exe: 5 dakika kaldı — işini kaydetmek için iyi bir zaman."
        );
        assert_eq!(
            limit_warning_message(&app, 1, Language::Tr),
            "Roblox.exe: 1 dakika kaldı!"
        );
    }

    /// A group or `*` limit is named as the parent wrote it, then says which open apps will close
    /// — with the language's own "and", and the verb agreeing with how many there are. An app's
    /// own limit says nothing more: the app it names is the app that closes.
    #[test]
    fn a_shared_limit_says_which_open_apps_will_close() {
        let games = |closes: &[&str]| WarnedLimit::Group {
            name: "Games".into(),
            limit_mins: 90,
            closes: closes.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(
            limit_warning_message(&games(&["Roblox.exe"]), 15, Language::En),
            "Games: 15 minutes left today. Then Roblox.exe closes."
        );
        assert_eq!(
            limit_warning_message(&games(&["Minecraft.exe", "Roblox.exe"]), 5, Language::En),
            "Games: 5 minutes left today — good time to save. Then Minecraft.exe and Roblox.exe \
             close."
        );
        assert_eq!(
            limit_warning_message(&games(&["A.exe", "B.exe", "C.exe"]), 1, Language::Nl),
            "Games: nog 1 minuut! Daarna gaan A.exe, B.exe en C.exe dicht."
        );
        assert_eq!(
            limit_warning_message(&games(&["A.exe"]), 15, Language::Nl),
            "Games: nog 15 minuten vandaag. Daarna gaat A.exe dicht."
        );
        assert_eq!(
            limit_warning_message(&games(&["A.exe", "B.exe"]), 15, Language::Tr),
            "Games: bugün 15 dakika kaldı. Sonra A.exe ve B.exe kapanacak."
        );
        let star = WarnedLimit::Pattern {
            name: "*Roblox*".into(),
            limit_mins: 30,
            closes: vec!["msedge.exe".into()],
        };
        assert_eq!(
            limit_warning_message(&star, 1, Language::En),
            "*Roblox*: 1 minute left! Then msedge.exe closes."
        );
        let app = WarnedLimit::App {
            app: "Roblox.exe".into(),
            limit_mins: 60,
        };
        for lang in Language::ALL {
            for m in crate::countdown::WARN_AT_MINS {
                let text = limit_warning_message(&app, m, lang);
                assert_eq!(text.matches("Roblox.exe").count(), 1, "{text}");
            }
        }
    }

    /// The history row and the closing notice must describe a limit the same way, so the warning
    /// reuses the closing notice's tags: a `*` limit is an app limit there too.
    #[test]
    fn a_warned_limit_reports_the_tags_the_closing_notice_uses() {
        let app = WarnedLimit::App {
            app: "Roblox.exe".into(),
            limit_mins: 60,
        };
        let star = WarnedLimit::Pattern {
            name: "*Roblox*".into(),
            limit_mins: 30,
            closes: vec!["msedge.exe".into(), "RobloxPlayerBeta.exe".into()],
        };
        let group = WarnedLimit::Group {
            name: "Games".into(),
            limit_mins: 90,
            closes: vec!["Minecraft.exe".into()],
        };
        assert_eq!(app.tag(), StopReason::AppLimit { limit_mins: 60 }.tag());
        assert_eq!(star.tag(), "app_limit");
        assert_eq!(
            group.tag(),
            StopReason::GroupPool {
                group: "Games".into(),
                limit_mins: 90
            }
            .tag()
        );
        assert_eq!(
            [app.name(), star.name(), group.name()],
            ["Roblox.exe", "*Roblox*", "Games"]
        );
        assert_eq!(
            [app.limit_mins(), star.limit_mins(), group.limit_mins()],
            [60, 30, 90]
        );
        assert_eq!(app.closes(), ["Roblox.exe"]);
        assert_eq!(star.closes(), ["msedge.exe", "RobloxPlayerBeta.exe"]);
        assert_eq!(group.closes(), ["Minecraft.exe"]);
    }

    /// The child gets advance notice at every threshold, exactly once, *before* the budget runs
    /// out. Without this the screen locking was the first they heard of it — `warn_secs` is a
    /// grace period after exhaustion, not a heads-up before it.
    #[test]
    fn budget_announces_each_countdown_threshold_once() {
        let mut e = RulesEnforcer::new(Usage::default());
        // 40 ticks of 30s == the whole 20-minute budget.
        let announced = countdown_over(&mut e, &budget(20), 0, 40);
        assert_eq!(announced, crate::countdown::WARN_AT_MINS.to_vec());
    }

    /// Granted time must earn a fresh countdown. Otherwise the child gets warnings on the way
    /// down the original budget and then silence through the grant, right up to the lock.
    #[test]
    fn granted_time_earns_a_fresh_countdown() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();
        e.decide(&rules, &[], tk(base, 0)); // 30s
        e.decide(&rules, &[], tk(base, 0)); // 60s → spent
        // The parent grants 20 more minutes; the ladder re-arms with no explicit reset anywhere.
        let announced = countdown_over(&mut e, &rules, 20, 40);
        assert_eq!(announced, vec![15, 5, 1]);
    }

    /// Turning a budget on mid-day must not announce a threshold the child never crossed. With
    /// 8 minutes left on a fresh 10-minute budget, "15 minutes remaining" would be a lie — and
    /// the countdown has no way to know it wasn't already counting before the budget existed.
    #[test]
    fn turning_a_budget_on_mid_day_does_not_announce_a_stale_threshold() {
        let mut e = RulesEnforcer::new(Usage::default());
        // Two minutes of an unlimited day...
        countdown_over(&mut e, &budget(0), 0, 4);
        // ...then a 10-minute budget appears, leaving 8.
        let announced = countdown_over(&mut e, &budget(10), 0, 20);
        assert_eq!(announced, vec![5, 1], "never above 15, so 15 must not fire");
    }

    /// Once the budget is spent the at-zero warning takes over; the countdown must stay quiet
    /// rather than talk over it with "1 minute left" as the screen is locking.
    #[test]
    fn countdown_is_silent_once_the_budget_is_spent() {
        let mut e = RulesEnforcer::new(Usage::default());
        // A 3-minute budget: 6 ticks to spend it, 6 more past exhaustion.
        let announced = countdown_over(&mut e, &budget(3), 0, 12);
        assert_eq!(
            announced,
            vec![1],
            "warned once at a minute left, then silent through exhaustion"
        );
    }

    #[test]
    fn budget_lock_arms_then_locks_after_warn() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();
        // Two ticks reach the 60s budget; the second arms the grace deadline and says so.
        e.decide(&rules, &[], tk(base, 0));
        let armed = e.decide(&rules, &[], tk(base, 0));
        assert_eq!(
            armed,
            vec![RuleAction::LockWarning],
            "the grace notice is the machine's decision, not something the loop infers"
        );
        // Past the warn deadline → lock.
        let locked = e.decide(&rules, &[], tk(base + Duration::from_secs(61), 0));
        assert_eq!(locked, vec![RuleAction::LockScreen]);
    }

    #[test]
    fn budget_shutdown_issues_then_reissues() {
        let rules = Rules {
            daily_budget_mins: 1,
            budget_action: EnforceAction::Shutdown,
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();
        e.decide(&rules, &[], tk(base, 0)); // 30s
        let first = e.decide(&rules, &[], tk(base, 0)); // 60s → over
        assert_eq!(first, vec![RuleAction::Shutdown], "issued with countdown");
        // Still over past deadline+slack (child ran `shutdown /a`) → re-issue with NO countdown.
        // A second warned shutdown just gave them another window to cancel.
        let reissue = e.decide(&rules, &[], tk(base + Duration::from_secs(91), 0));
        assert_eq!(reissue, vec![RuleAction::ShutdownNow]);
        // Repeated cancelling never earns another grace period.
        for i in 1..=5 {
            let t = base + Duration::from_secs(91 + 91 * i);
            assert_eq!(
                e.decide(&rules, &[], tk(t, 0)),
                vec![RuleAction::ShutdownNow],
                "cancel attempt {i} must not earn another countdown"
            );
        }
    }

    #[test]
    fn extra_minutes_raise_the_budget() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        // 60s used, but +1 extra minute → budget is 120s, so not over yet.
        e.decide(&rules, &[], tk(now, 1));
        let a = e.decide(&rules, &[], tk(now, 1));
        assert!(a.is_empty(), "extra minute keeps us under budget");
    }

    #[test]
    fn warn_action_records_but_does_not_enforce() {
        let rules = Rules {
            daily_budget_mins: 1,
            budget_action: EnforceAction::Warn,
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(&rules, &[], tk(now, 0));
        let a = e.decide(&rules, &[], tk(now, 0));
        assert_eq!(a, vec![RuleAction::Warn]);
    }

    #[test]
    fn inactive_ticks_do_not_accrue_time() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        // Two inactive ticks (nobody logged in / screen locked) accrue nothing…
        e.decide(&rules, &[], tk_active(now, 0, false));
        e.decide(&rules, &[], tk_active(now, 0, false));
        assert_eq!(e.usage.total_secs, 0, "no time charged while inactive");
        // …so an active tick afterwards is still well under budget (no lock).
        let a = e.decide(&rules, &[], tk_active(now, 0, true));
        assert!(a.is_empty());
        assert_eq!(e.usage.total_secs, 30);
    }

    #[test]
    fn inactive_over_budget_does_not_enforce_and_rearms_on_return() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();
        // Spend the budget while active, arming the grace deadline.
        e.decide(&rules, &[], tk_active(base, 0, true));
        e.decide(&rules, &[], tk_active(base, 0, true)); // 60s → over, deadline armed
        assert!(e.budget_deadline.is_some());
        // The screen locks (our budget lock, or the child): now inactive. Even well past the
        // old deadline we neither lock nor keep the deadline armed — no in-absentia re-locking.
        let locked = e.decide(
            &rules,
            &[],
            tk_active(base + Duration::from_secs(90), 0, false),
        );
        assert!(locked.is_empty(), "no lock re-issued while inactive");
        assert!(
            e.budget_deadline.is_none(),
            "deadline disarmed while inactive"
        );
        // On return, still over budget and ALREADY warned this episode → lock on the first active
        // tick. This assertion is the inverse of what it used to be: the old code armed a fresh
        // grace here, which made Win+L a complete bypass (lock, wait one tick, unlock, collect
        // another `warn_secs` — forever, never involuntarily locked). Going inactive must not
        // launder the warning.
        let back = e.decide(
            &rules,
            &[],
            tk_active(base + Duration::from_secs(95), 0, true),
        );
        assert_eq!(
            back,
            vec![RuleAction::LockScreen],
            "already warned this episode — returning must re-lock, not re-grant the grace"
        );
    }

    /// The bypass itself: cycle inactive/active repeatedly and assert it buys no free time.
    #[test]
    fn locking_the_screen_does_not_earn_more_time() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();

        // Burn the budget and take the one legitimate warning.
        e.decide(&rules, &[], tk_active(base, 0, true));
        e.decide(&rules, &[], tk_active(base, 0, true));
        assert!(e.budget_deadline.is_some(), "warned once, grace armed");

        // Now the attack: lock (inactive tick) then unlock (active tick), over and over.
        for i in 1..=10 {
            let t = base + Duration::from_secs(100 * i);
            let away = e.decide(&rules, &[], tk_active(t, 0, false));
            assert!(away.is_empty(), "round {i}: never act in absentia");

            let back = e.decide(&rules, &[], tk_active(t + Duration::from_secs(5), 0, true));
            assert_eq!(
                back,
                vec![RuleAction::LockScreen],
                "round {i}: cycling the lock must not buy another grace period"
            );
        }

        // A grant ends the episode, so the next one earns a warning again rather than an
        // instant lock — the guard must not make the tool feel punitive after more time is given.
        let after_grant = e.decide(
            &rules,
            &[],
            tk_active(base + Duration::from_secs(2000), 60, true),
        );
        assert!(
            after_grant.is_empty(),
            "a grant puts them back under budget"
        );
        assert!(!e.episode_warned, "a new episode earns a fresh warning");
    }

    #[test]
    fn blocklist_kills_even_while_inactive() {
        // Kill-on-sight isn't time-based, so it fires regardless of session state.
        let rules = Rules {
            blocklist: vec!["game.exe".into()],
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let procs = [proc(10, "game.exe")];
        let actions = e.decide(&rules, &procs, tk_active(Instant::now(), 0, false));
        assert_eq!(
            actions,
            vec![
                RuleAction::Kill(10),
                stopped("game.exe", StopReason::Blocked)
            ]
        );
    }

    #[test]
    fn under_budget_clears_the_deadline() {
        let rules = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(&rules, &[], tk(now, 0));
        e.decide(&rules, &[], tk(now, 0)); // over → armed
        assert!(e.budget_deadline.is_some());
        // A big grant puts us back under budget → deadline cleared.
        e.decide(&rules, &[], tk(now, 60));
        assert!(e.budget_deadline.is_none());
    }

    #[test]
    fn abort_budget_shutdown_only_on_falling_edge_and_off_curfew() {
        // Still over budget under Shutdown → leave the countdown running.
        assert!(!should_abort_budget_shutdown(true, true, false));
        // Grant lifted us back under budget, curfew inactive → cancel the pending shutdown.
        assert!(should_abort_budget_shutdown(true, false, false));
        // Back under budget, but curfew is active → it's curfew's shutdown now; don't touch it.
        assert!(!should_abort_budget_shutdown(true, false, true));
        // Nothing was pending → nothing to cancel.
        assert!(!should_abort_budget_shutdown(false, false, false));
    }

    #[test]
    fn the_today_card_lists_no_limit_that_cannot_fire() {
        // A blank-named limit is discounted by `has_targets` and dropped by `Targets`, so it can
        // never fire. Listing it on the card would show a parent a limit that does nothing —
        // the same class of untrue statement as the zero-valued limit filtered beside it.
        let rules = Rules {
            app_limits: [("   ".to_string(), 60u32), ("game.exe".to_string(), 30)].into(),
            ..Default::default()
        };
        let usage = Usage {
            day: Some(day()),
            ..Default::default()
        };

        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(1),
            None,
            None,
        );
        let per_app = s["per_app"].as_array().unwrap();

        assert_eq!(
            per_app.len(),
            1,
            "only the limit that could actually fire belongs on the card: {per_app:?}"
        );
        assert_eq!(per_app[0]["name"], "game.exe");
    }

    #[test]
    fn today_summary_reports_used_remaining_and_per_app() {
        let rules = Rules {
            daily_budget_mins: 120,
            app_limits: [("Game.exe".into(), 60), ("chrome.exe".into(), 0)].into(), // 0 = off
            ..Default::default()
        };
        let mut usage = Usage {
            day: Some(day()),
            total_secs: 47 * 60,
            per_app_secs: Default::default(),
            per_group_secs: Default::default(),
            per_group_web_secs: Default::default(),
            foreground_secs: Default::default(),
            page_secs: Default::default(),
            refused: Default::default(),
            unmeasured: false,
            running_secs: Default::default(),
            hour_secs: Default::default(),
            per_app_open: Default::default(),
            per_group_open: Default::default(),
        };
        usage.per_app_secs.insert("game.exe".into(), 20 * 60); // normalized key
        // +30 granted → effective budget 150, used 47 → remaining 103.
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(30, None),
            &usage,
            Some(12),
            None,
            None,
        );
        assert_eq!(s["budget_mins"], 150);
        assert_eq!(s["used_mins"], 47);
        assert_eq!(s["remaining_mins"], 103);
        assert_eq!(s["extra_mins"], 30);
        // Only the limited, non-zero app is listed; its raw name is shown, usage from the
        // normalized tally key.
        let per_app = s["per_app"].as_array().unwrap();
        assert_eq!(per_app.len(), 1);
        assert_eq!(per_app[0]["name"], "Game.exe");
        assert_eq!(per_app[0]["used_mins"], 20);
        assert_eq!(per_app[0]["limit_mins"], 60);
    }

    #[test]
    fn today_summary_has_null_remaining_without_a_budget() {
        let rules = Rules::default(); // no daily budget
        let usage = Usage {
            day: Some(day()),
            total_secs: 90 * 60,
            per_app_secs: Default::default(),
            per_group_secs: Default::default(),
            per_group_web_secs: Default::default(),
            foreground_secs: Default::default(),
            page_secs: Default::default(),
            refused: Default::default(),
            unmeasured: false,
            running_secs: Default::default(),
            hour_secs: Default::default(),
            per_app_open: Default::default(),
            per_group_open: Default::default(),
        };
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(12),
            None,
            None,
        );
        assert_eq!(s["budget_mins"], 0);
        assert_eq!(s["used_mins"], 90);
        assert!(s["remaining_mins"].is_null());
    }

    #[test]
    fn today_summary_ignores_extra_on_an_unlimited_day() {
        // No base budget for the day → a stray granted `extra` must NOT show a phantom budget the
        // enforcer would never apply (card and enforcer must agree).
        let rules = Rules::default(); // no daily budget
        let usage = Usage {
            day: Some(day()),
            total_secs: 10 * 60,
            per_app_secs: Default::default(),
            per_group_secs: Default::default(),
            per_group_web_secs: Default::default(),
            foreground_secs: Default::default(),
            page_secs: Default::default(),
            refused: Default::default(),
            unmeasured: false,
            running_secs: Default::default(),
            hour_secs: Default::default(),
            per_app_open: Default::default(),
            per_group_open: Default::default(),
        };
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(30, None),
            &usage,
            Some(12),
            None,
            None,
        ); // 30 granted, but base is 0
        assert_eq!(s["budget_mins"], 0);
        assert!(s["remaining_mins"].is_null());
    }

    #[test]
    fn today_summary_uses_the_weekday_budget() {
        // day() is Thursday (index 3) → base 90.
        let rules = Rules {
            budget_by_weekday: Some(vec![10, 10, 10, 90, 10, 240, 240]),
            ..Default::default()
        };
        let usage = Usage {
            day: Some(day()),
            total_secs: 30 * 60,
            per_app_secs: Default::default(),
            per_group_secs: Default::default(),
            per_group_web_secs: Default::default(),
            foreground_secs: Default::default(),
            page_secs: Default::default(),
            refused: Default::default(),
            unmeasured: false,
            running_secs: Default::default(),
            hour_secs: Default::default(),
            per_app_open: Default::default(),
            per_group_open: Default::default(),
        };
        let s = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(12),
            None,
            None,
        );
        assert_eq!(s["budget_mins"], 90);
        assert_eq!(s["remaining_mins"], 60);
    }

    /// The field that used to be untestable, and the one that matters most when it's wrong.
    ///
    /// While `today_summary` read the heartbeat globals itself, asserting on `enforcer_age_secs`
    /// would have coupled this test to whatever else in the binary had called `beat()` — so the
    /// impure field was precisely the unasserted one. Both cases below are load-bearing: a stale
    /// age is what the dashboard turns into "enforcement may not be running", and `null` is the
    /// never-reported case, which after one tick's uptime means the loops never started.
    #[test]
    fn today_summary_passes_the_enforcer_heartbeat_through() {
        let rules = Rules::default();
        let usage = Usage {
            day: Some(day()),
            total_secs: 0,
            per_app_secs: Default::default(),
            per_group_secs: Default::default(),
            per_group_web_secs: Default::default(),
            foreground_secs: Default::default(),
            page_secs: Default::default(),
            refused: Default::default(),
            unmeasured: false,
            running_secs: Default::default(),
            hour_secs: Default::default(),
            per_app_open: Default::default(),
            per_group_open: Default::default(),
        };

        let fresh = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(7),
            None,
            None,
        );
        assert_eq!(fresh["enforcer_age_secs"], 7);

        let stale = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            Some(3600),
            None,
            None,
        );
        assert_eq!(stale["enforcer_age_secs"], 3600);

        let never = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            None,
            None,
            None,
        );
        assert!(
            never["enforcer_age_secs"].is_null(),
            "a never-reported enforcer must surface as null, not as a healthy-looking zero"
        );
    }

    #[test]
    fn per_weekday_budget_overrides_the_default() {
        let thu = day(); // 2026-07-09 is a Thursday
        assert_eq!(thu.weekday(), Weekday::Thu);
        let rules = Rules {
            daily_budget_mins: 60,
            budget_by_weekday: Some(vec![30, 30, 30, 30, 30, 120, 120]), // Mon..Sun
            ..Default::default()
        };
        // Thursday uses its override (30), not the everyday default (60).
        assert_eq!(rules.base_budget_for(Weekday::Thu), 30);
        assert_eq!(rules.base_budget_for(Weekday::Sat), 120);
        assert_eq!(
            rules.effective_budget_mins(thu, Adjustments::new(15, None)),
            45
        ); // 30 + 15 granted
        // Without the override, the everyday default applies to every day.
        let plain = Rules {
            daily_budget_mins: 60,
            ..Default::default()
        };
        assert_eq!(plain.base_budget_for(Weekday::Thu), 60);
    }

    #[test]
    fn per_weekday_zero_means_no_budget_that_day() {
        // Weekdays off, weekends 240. day() is a Thursday → 0 → no enforcement.
        let rules = Rules {
            budget_by_weekday: Some(vec![0, 0, 0, 0, 0, 240, 240]),
            budget_action: EnforceAction::Lock,
            ..Default::default()
        };
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(&rules, &[], tk(now, 0));
        let a = e.decide(&rules, &[], tk(now, 0));
        assert!(a.is_empty(), "Thursday has no budget → never locks");
        assert!(e.budget_deadline.is_none());
        // But the weekend budgets still make the enforcer active (so it runs on Sat/Sun).
        assert_eq!(rules.tick_mode(), TickMode::Enforce);
    }

    #[test]
    fn pausing_disables_all_rules() {
        let rules = Rules {
            enabled: false,
            daily_budget_mins: 60,
            blocklist: vec!["game.exe".into()],
            ..Default::default()
        };
        // Paused → the loop skips everything, even a configured blocklist.
        assert_eq!(rules.tick_mode(), TickMode::StandDown);
        // Flip it back on → active again.
        let on = Rules {
            enabled: true,
            ..rules
        };
        assert_eq!(on.tick_mode(), TickMode::Enforce);
    }

    // --- Survivors of the first full mutation sweep (2026-10-05), `docs/DECLINED-OPTIONS.md` O109.
    // Each test below names the mutants it was written to kill; each was watched surviving
    // without it and caught with it.

    /// Every bound in `validate` admits exactly its maximum, all at once.
    ///
    /// Sixteen of `rules.rs`'s survivors were `>` turned into `>=` or `==` here: the tests only
    /// ever tried values far past a limit, so a bound one too tight was indistinguishable from the
    /// right one. A parent setting a seven-day week's worth of minutes, or a list of exactly two
    /// hundred apps, would have been refused with no test saying so.
    #[test]
    fn every_bound_in_validate_admits_exactly_its_maximum() {
        let at_max = Rules {
            warn_secs: MAX_WARN_SECS,
            daily_budget_mins: MAX_BUDGET_MINS,
            budget_by_weekday: Some(vec![MAX_BUDGET_MINS; 7]),
            blocklist: exe_names("blocked", MAX_RULE_ENTRIES),
            app_limits: exe_names("limited", MAX_RULE_ENTRIES)
                .into_iter()
                .map(|name| (name, MAX_BUDGET_MINS))
                .collect(),
            app_groups: (0..MAX_RULE_ENTRIES)
                .map(|i| AppGroup {
                    name: format!("group{i}"),
                    apps: vec![format!("member{i}.exe")],
                    words: Vec::new(),
                    limit_mins: MAX_BUDGET_MINS,
                })
                .collect(),
            ..Rules::default()
        };
        assert_eq!(at_max.validate(), Ok(()));

        // And an ordinary week, which a bound turned into `<` refused outright.
        let week = Rules {
            budget_by_weekday: Some(vec![60, 60, 60, 60, 90, 120, 120]),
            ..Rules::default()
        };
        assert_eq!(week.validate(), Ok(()));
    }

    /// Each bound refuses one past its maximum on its own, with everything else valid.
    ///
    /// On its own is the point: the list and per-limit checks are `||` chains, and three survivors
    /// were `||` turned into `&&` — which still refuses when *every* list is too long and lets any
    /// single one through.
    #[test]
    fn each_bound_in_validate_refuses_one_past_its_maximum_on_its_own() {
        let over = MAX_BUDGET_MINS + 1;
        let group = |limit_mins: u32| AppGroup {
            name: "games".into(),
            apps: vec!["game.exe".into()],
            words: Vec::new(),
            limit_mins,
        };
        let cases: Vec<(&str, Rules)> = vec![
            (
                "warning seconds",
                Rules {
                    warn_secs: MAX_WARN_SECS + 1,
                    ..Rules::default()
                },
            ),
            (
                "the daily limit",
                Rules {
                    daily_budget_mins: over,
                    ..Rules::default()
                },
            ),
            (
                "one weekday's limit",
                Rules {
                    budget_by_weekday: Some(vec![60, 60, 60, over, 60, 60, 60]),
                    ..Rules::default()
                },
            ),
            (
                "one app's limit",
                Rules {
                    app_limits: [("game.exe".to_string(), over)].into(),
                    ..Rules::default()
                },
            ),
            (
                "one group's limit",
                Rules {
                    app_groups: vec![group(over)],
                    ..Rules::default()
                },
            ),
            (
                "the blocklist's length",
                Rules {
                    blocklist: exe_names("blocked", MAX_RULE_ENTRIES + 1),
                    ..Rules::default()
                },
            ),
            (
                "the app limits' length",
                Rules {
                    app_limits: exe_names("limited", MAX_RULE_ENTRIES + 1)
                        .into_iter()
                        .map(|n| (n, 30))
                        .collect(),
                    ..Rules::default()
                },
            ),
            (
                "the groups' length",
                Rules {
                    app_groups: (0..=MAX_RULE_ENTRIES).map(|_| group(30)).collect(),
                    ..Rules::default()
                },
            ),
        ];
        assert_eq!(
            Rules::default().validate(),
            Ok(()),
            "every case starts from the default, so it must be valid for a refusal to mean anything"
        );
        for (what, rules) in cases {
            assert!(rules.validate().is_err(), "{what} one past its maximum");
        }
    }

    /// A week of zero-minute days has no budget; one day with minutes has one.
    ///
    /// Kills `m > 0` turned into `>=` or `==` in `has_any_budget`: both read a week of zeros as a
    /// budget, which flips a household that set nothing into enforcing mode.
    #[test]
    fn a_week_of_zero_minute_days_is_no_budget_at_all() {
        let week = |days: Vec<u32>| Rules {
            budget_by_weekday: Some(days),
            ..Rules::default()
        };
        assert_eq!(week(vec![0; 7]).tick_mode(), TickMode::Measure);
        assert_eq!(
            week(vec![0, 0, 45, 0, 0, 0, 0]).tick_mode(),
            TickMode::Enforce
        );
    }

    /// Yesterday's stored tally reads as an empty day stamped today.
    ///
    /// Kills deleting `day: Some(today)` in what is now `Usage::read_on`: the today card would then
    /// carry no date on the morning after, before the enforcer's first tick of the day.
    #[test]
    fn yesterdays_tally_reads_as_an_empty_day_stamped_today() {
        let yesterday = Usage {
            day: Some(day().pred_opt().unwrap()),
            total_secs: 5_000,
            ..Default::default()
        };
        let read = yesterday.read_on(day());
        assert_eq!(read.day, Some(day()));
        assert_eq!(read.total_secs, 0);

        let todays = Usage {
            day: Some(day()),
            total_secs: 900,
            ..Default::default()
        };
        assert_eq!(
            todays.read_on(day()).total_secs,
            900,
            "today's own tally stands"
        );
    }

    /// A group's minutes on the today card are its seconds over sixty, rounded down.
    ///
    /// Kills `/ 60` turned into `% 60` or `* 60`. 1,810 seconds is chosen so the three disagree:
    /// 30, 10 and 108,600.
    #[test]
    fn the_today_card_shows_a_groups_used_minutes() {
        let rules = Rules {
            app_groups: vec![AppGroup {
                name: "games".into(),
                apps: vec!["game.exe".into()],
                words: Vec::new(),
                limit_mins: 60,
            }],
            ..Rules::default()
        };
        let usage = Usage {
            day: Some(day()),
            per_group_secs: [("games".to_string(), 1_810)].into(),
            ..Default::default()
        };
        let summary = today_summary(
            &rules,
            day(),
            Adjustments::new(0, None),
            &usage,
            None,
            None,
            None,
        );
        assert_eq!(summary["groups"][0]["used_mins"], 30);
    }

    /// A stop reason carries its limit and its group only where it has them.
    ///
    /// Kills the accessor mutants: both feed the `app_stopped` record, and nothing read them back.
    #[test]
    fn a_stop_reason_names_its_limit_and_group_only_where_it_has_them() {
        let pool = StopReason::GroupPool {
            group: "games".into(),
            limit_mins: 45,
        };
        assert_eq!(pool.limit_mins(), Some(45));
        assert_eq!(pool.group(), Some("games"));

        let app = StopReason::AppLimit { limit_mins: 30 };
        assert_eq!(app.limit_mins(), Some(30));
        assert_eq!(app.group(), None);

        assert_eq!(StopReason::Blocked.limit_mins(), None);
        assert_eq!(StopReason::Blocked.group(), None);
    }

    /// Nothing locks or powers off before its grace has run — checked a second before each
    /// deadline, which is the tick every existing test skipped.
    ///
    /// `budget_lock_arms_then_locks_after_warn` and `budget_shutdown_issues_then_reissues` only
    /// look after a deadline has passed, so a deadline set in the past (`t.now - t.warn`) or a
    /// guard that always fires both passed them. Six survivors: the lock deadline and its guard,
    /// the shutdown deadline, its slack and its guard, and the re-issued deadline.
    #[test]
    fn nothing_locks_or_powers_off_before_its_grace_has_run() {
        let second = Duration::from_secs(1);
        let base = Instant::now();

        let lock = budget(1);
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(&lock, &[], tk(base, 0));
        assert_eq!(
            e.decide(&lock, &[], tk(base, 0)),
            vec![RuleAction::LockWarning]
        );
        assert_eq!(
            e.decide(&lock, &[], tk(base + WARN - second, 0)),
            vec![],
            "a second before the grace ends"
        );
        assert_eq!(
            e.decide(&lock, &[], tk(base + WARN, 0)),
            vec![RuleAction::LockScreen]
        );

        let off = Rules {
            budget_action: EnforceAction::Shutdown,
            ..budget(1)
        };
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(&off, &[], tk(base, 0));
        assert_eq!(e.decide(&off, &[], tk(base, 0)), vec![RuleAction::Shutdown]);
        assert_eq!(
            e.decide(&off, &[], tk(base + WARN + SLACK - second, 0)),
            vec![],
            "a second before the countdown and its slack have run"
        );
        let reissued = base + WARN + SLACK;
        assert_eq!(
            e.decide(&off, &[], tk(reissued, 0)),
            vec![RuleAction::ShutdownNow]
        );
        assert_eq!(
            e.decide(&off, &[], tk(reissued + second, 0)),
            vec![],
            "a re-issued shutdown waits its own countdown and slack again"
        );
        assert_eq!(
            e.decide(&off, &[], tk(reissued + WARN + SLACK, 0)),
            vec![RuleAction::ShutdownNow]
        );
    }

    /// Stepping away just above a warning does not cost the warning.
    ///
    /// Kills `budget_mins == 0` turned into `!=` on the inactive branch: that resets the countdown
    /// on every tick away, so the first tick back primes it silently and a threshold crossed on
    /// that tick is never announced. Seventeen minutes: two active ticks leave sixteen, a tick away
    /// accrues nothing, and the next active tick crosses fifteen.
    #[test]
    fn stepping_away_just_above_a_warning_does_not_cost_the_warning() {
        let rules = budget(17);
        let mut e = RulesEnforcer::new(Usage::default());
        let base = Instant::now();
        assert!(warnings(e.decide(&rules, &[], tk(base, 0))).is_empty());
        assert!(warnings(e.decide(&rules, &[], tk(base, 0))).is_empty());
        assert!(warnings(e.decide(&rules, &[], tk_active(base, 0, false))).is_empty());
        assert_eq!(warnings(e.decide(&rules, &[], tk(base, 0))), vec![15]);
    }

    /// A tick charges the time that passed, up to two intervals.
    ///
    /// Kills `CHECK_INTERVAL * 2` turned into `/ 2`, which charged at most fifteen seconds of a
    /// slow tick — under-counting after any stall. Testable only now that the bound is a function:
    /// in the loop it took a real stall of over fifteen seconds to see.
    #[test]
    fn a_tick_charges_what_passed_up_to_two_intervals() {
        assert_eq!(
            chargeable(Duration::from_secs(45)),
            Duration::from_secs(45),
            "a slow tick is charged in full"
        );
        assert_eq!(
            chargeable(Duration::from_secs(600)),
            Duration::from_secs(60),
            "a ten-minute stall costs two intervals, not ten minutes"
        );
    }

    /// The rules enforcer cancels its own shutdown on the falling edge — unless the curfew is
    /// calling for one, whose shutdown shares Windows' single pending slot.
    ///
    /// Kills deleting the `!` in `maybe_abort_budget_shutdown`'s falling-edge check, which stopped
    /// it reading the curfew at all on a real falling edge and so cancelled bedtime's shutdown
    /// too; and `enabled && is_active_now()` turned into `||`, which treated a curfew that is
    /// switched on but not yet due as calling. The remaining survivor there, `&&` turned into
    /// `||` in the same check, only reads the curfew on ticks where the result cannot change, and
    /// stays in the baseline as equivalent.
    #[tokio::test]
    async fn a_budget_shutdown_is_cancelled_unless_the_curfew_wants_one() {
        let fake = Arc::new(crate::control::FakeControl::new());
        let control: Arc<dyn SystemControl> = fake.clone();
        let log = crate::usage::UsageLog::disabled();
        let now = crate::clock::now();
        let hm = |t: chrono::DateTime<chrono::FixedOffset>| t.format("%H:%M").to_string();
        let config_with = |enabled: bool, from_hours: i64, to_hours: i64| {
            let mut cfg = Config::default();
            cfg.curfew.enabled = enabled;
            cfg.curfew.windows = vec![crate::curfew::Window {
                start: hm(now + chrono::Duration::hours(from_hours)),
                end: hm(now + chrono::Duration::hours(to_hours)),
                days: Default::default(),
            }];
            Arc::new(RwLock::new(cfg))
        };
        // (curfew switched on, its window in hours from now, aborts the falling edge causes, why)
        let cases = [
            (
                true,
                (-2, 2),
                0,
                "bedtime is calling for a shutdown, so the budget's falling edge must leave it alone",
            ),
            (
                true,
                (2, 3),
                1,
                "a curfew switched on but not yet due is not calling for anything",
            ),
            (false, (-2, 2), 1, "nor is one switched off"),
        ];
        for (enabled, (from_hours, to_hours), aborts, why) in cases {
            let config = config_with(enabled, from_hours, to_hours);
            let before = fake.aborted_shutdowns();
            maybe_abort_budget_shutdown(
                &control,
                &config,
                &log,
                true,
                false,
                serde_json::json!({}),
            )
            .await;
            assert_eq!(fake.aborted_shutdowns() - before, aborts, "{why}");
        }
    }

    /// The schedule's budget at each of the next minutes, as the loop reads it: `before` until a
    /// routine with a `limit`-minute budget starts `in_mins` from now.
    fn ahead(before: u32, in_mins: u32, limit: u32) -> Vec<(u32, u32)> {
        (1..=crate::countdown::LOOKAHEAD_MINS + 1)
            .map(|m| (m, if m >= in_mins { limit } else { before }))
            .collect()
    }

    /// A tick that sees the schedule `coming` ahead of it.
    fn tk_ahead(now: Instant, coming: Vec<(u32, u32)>, active: bool) -> Tick {
        Tick {
            coming_budgets: coming,
            ..tk_active(now, 0, active)
        }
    }

    /// An enforcer whose day has `mins` minutes on it.
    fn used(mins: u64) -> RulesEnforcer {
        RulesEnforcer::new(Usage {
            day: Some(day()),
            total_secs: mins * 60,
            ..Default::default()
        })
    }

    /// What the enforcer says as a routine with a `limit`-minute budget comes nearer, `before`
    /// being the limit in force until it starts.
    fn as_it_nears(
        e: &mut RulesEnforcer,
        before: u32,
        limit: u32,
        steps: &[u32],
        active: bool,
    ) -> Vec<u32> {
        let base = Instant::now();
        steps
            .iter()
            .flat_map(|&in_mins| {
                e.decide(
                    &budget(before),
                    &[],
                    tk_ahead(base, ahead(before, in_mins, limit), active),
                )
            })
            .filter_map(|a| match a {
                RuleAction::TimeWarning(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// A routine about to cut today's limit below what is already used is counted down to, so the
    /// lock it brings is not the first the child hears of it, as the README promises: 70 minutes
    /// into a 120-minute day, with a 60-minute routine approaching.
    #[test]
    fn a_routine_about_to_cut_the_limit_below_what_is_used_is_counted_down_to() {
        let mut e = used(70);
        assert_eq!(
            as_it_nears(&mut e, 120, 60, &[17, 16, 15, 5, 1], true),
            vec![15, 5, 1]
        );
        // When it starts, the lock warning follows the countdown rather than replacing it.
        let at_start = e.decide(
            &budget(60),
            &[],
            tk_ahead(Instant::now(), ahead(60, 1, 60), true),
        );
        assert!(at_start.contains(&RuleAction::LockWarning), "{at_start:?}");
    }

    /// A day whose own rules set no limit hears the same countdown. The schedule is read sixteen
    /// minutes out, one past the countdown's horizon, so the first sighting primes it and fifteen
    /// is a real crossing rather than a first reading that says nothing.
    #[test]
    fn an_unlimited_day_still_hears_a_routine_that_will_cut_in() {
        let mut e = used(75);
        assert_eq!(
            as_it_nears(&mut e, 0, 60, &[20, 16, 15, 5, 1], true),
            vec![15, 5, 1]
        );
    }

    /// A routine that still leaves time adds nothing, and neither does one with no limit at all.
    #[test]
    fn a_routine_that_leaves_time_adds_no_warning() {
        for limit in [120, 0] {
            let mut e = used(30);
            let said = as_it_nears(&mut e, 0, limit, &[16, 15, 5, 1], true);
            assert!(said.is_empty(), "limit {limit}: {said:?}");
        }
    }

    /// Nobody at the machine is warned about anything.
    #[test]
    fn a_routine_nearing_an_empty_room_says_nothing() {
        let mut e = used(75);
        let said = as_it_nears(&mut e, 0, 60, &[16, 15, 5, 1], false);
        assert!(said.is_empty(), "{said:?}");
    }

    /// The cut falls on the first minute at which the time the child will have used meets the
    /// budget then in force, counting the minute it meets it exactly.
    #[test]
    fn the_cut_is_the_first_minute_the_coming_limit_is_met() {
        assert_eq!(
            used(45).mins_until_cut(&ahead(0, 1, 60)),
            Some(15),
            "45 + 15 is exactly 60"
        );
        assert_eq!(used(44).mins_until_cut(&ahead(0, 1, 60)), Some(16));
        assert_eq!(
            used(43).mins_until_cut(&ahead(0, 1, 60)),
            None,
            "60 is out of view"
        );
        assert_eq!(
            used(90).mins_until_cut(&ahead(0, 10, 60)),
            Some(10),
            "over when it starts"
        );
        assert_eq!(
            used(90).mins_until_cut(&ahead(0, 1, 0)),
            None,
            "no limit cuts nothing"
        );
        assert_eq!(used(90).mins_until_cut(&[]), None);
    }

    /// The loop reads the schedule's budget for each of the next sixteen minutes, and stops at
    /// midnight, where a new day's tally starts fresh.
    #[test]
    fn the_budgets_ahead_follow_the_schedule_and_stop_at_midnight() {
        use chrono::TimeZone;
        let cfg = Config {
            rules: budget(120),
            routines: vec![crate::config::Routine {
                name: "Homework".into(),
                rules: budget(60),
                schedule: vec![crate::curfew::Window {
                    start: "16:00".into(),
                    end: "18:00".into(),
                    days: Default::default(),
                }],
            }],
            ..Default::default()
        };
        let at = |h, m| {
            chrono::FixedOffset::east_opt(0)
                .unwrap()
                .with_ymd_and_hms(2026, 7, 9, h, m, 0)
                .unwrap()
        };
        let minutes = |v: &[(u32, u32)]| v.iter().map(|&(m, _)| m).collect::<Vec<_>>();
        let budgets = |v: &[(u32, u32)]| v.iter().map(|&(_, b)| b).collect::<Vec<_>>();

        let afternoon = budgets_ahead(&cfg, at(15, 50), day(), Adjustments::default());
        assert_eq!(minutes(&afternoon), (1..=16).collect::<Vec<_>>());
        assert_eq!(budgets(&afternoon[..9]), vec![120; 9], "15:51 to 15:59");
        assert_eq!(budgets(&afternoon[9..]), vec![60; 7], "16:00 onwards");

        let late = budgets_ahead(&cfg, at(23, 55), day(), Adjustments::default());
        assert_eq!(
            minutes(&late),
            vec![1, 2, 3, 4],
            "00:00 belongs to tomorrow"
        );

        // A routine whose own rules are paused enforces nothing, so it reads as no limit.
        let mut paused = cfg.clone();
        paused.routines[0].rules.enabled = false;
        let afternoon = budgets_ahead(&paused, at(15, 50), day(), Adjustments::default());
        assert_eq!(budgets(&afternoon[9..]), vec![0; 7]);
    }

    // ---- Names in the blocklist and the per-app limits (`words::app_name`) ----

    fn limited(name: &str, mins: u32) -> Rules {
        Rules {
            app_limits: [(name.to_string(), mins)].into(),
            ..Default::default()
        }
    }

    fn blocking(names: &[&str]) -> Rules {
        Rules {
            blocklist: names.iter().map(|n| (*n).to_string()).collect(),
            ..Default::default()
        }
    }

    /// The pids an action list kills, in order.
    fn kills(actions: &[RuleAction]) -> Vec<u32> {
        actions
            .iter()
            .filter_map(|a| match a {
                RuleAction::Kill(pid) => Some(*pid),
                _ => None,
            })
            .collect()
    }

    /// An enforcer on a day already under way: `total_mins` of screen time, and these programs
    /// having run for these minutes before the rules in the test existed.
    fn played(total_mins: u64, ran: &[(&str, u64)]) -> RulesEnforcer {
        RulesEnforcer::new(Usage {
            day: Some(day()),
            total_secs: total_mins * 60,
            running_secs: ran
                .iter()
                .map(|(n, m)| ((*n).to_string(), m * 60))
                .collect(),
            ..Default::default()
        })
    }

    /// The case a parent reported: a limit on "Roblox" left `RobloxPlayerBeta.exe` running all
    /// day. Without a `*` a name is one program, as it always was, so that is still true — and the
    /// program it does name is counted and closed.
    #[test]
    fn a_limit_without_a_star_reaches_only_the_program_it_names() {
        let procs = [proc(1, "RobloxPlayerBeta.exe"), proc(2, "roblox.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        e.decide(&limited("Roblox", 1), &procs, tk(now, 0));
        let a = e.decide(&limited("Roblox", 1), &procs, tk(now, 0));
        assert_eq!(kills(&a), [2]);
        assert_eq!(e.usage.per_app_secs.get("roblox.exe"), Some(&60));
        assert!(!e.usage.per_app_secs.contains_key("robloxplayerbeta.exe"));
    }

    /// `*roblox*` is every program of the child's with the word in its name, and every browser that
    /// showed a page with it, counted as one pool and closed together when it is spent.
    #[test]
    fn a_limit_with_stars_reaches_every_matching_program_and_page() {
        let procs = [
            proc(1, "RobloxPlayerBeta.exe"),
            proc(2, "YellowRoblox.exe"),
            proc(3, "notepad.exe"),
            proc(4, "msedge.exe"),
        ];
        let child = owned(&procs, &[1, 2, 3, 4]);
        let mut e = RulesEnforcer::new(Usage::default());
        let now = Instant::now();
        let rules = limited("*Roblox*", 1);
        let first = e.decide(
            &rules,
            &procs,
            tk_web(now, &[(EDGE_ROBLOX, 10)], child.clone(), true),
        );
        assert!(kills(&first).is_empty(), "{first:?}");
        let a = e.decide(
            &rules,
            &procs,
            tk_web(now, &[(EDGE_ROBLOX, 10)], child, true),
        );
        assert_eq!(
            kills(&a),
            [1, 2, 4],
            "every Roblox program and the browser showing it"
        );
        assert!(a.contains(&stopped(
            "RobloxPlayerBeta.exe",
            StopReason::AppLimit { limit_mins: 1 }
        )));
        assert_eq!(
            e.usage.per_app_secs.get("*roblox*"),
            Some(&60),
            "one pool, once a tick"
        );
    }

    /// With no matching program running, the page alone is charged, never more than the interval.
    #[test]
    fn a_page_alone_charges_a_limit_with_stars() {
        let procs = [proc(4, "msedge.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        let rules = limited("roblox*", 60);
        let tick = |secs| {
            tk_web(
                Instant::now(),
                &[(EDGE_ROBLOX, secs)],
                owned(&procs, &[4]),
                true,
            )
        };
        e.decide(&rules, &procs, tick(20));
        assert_eq!(e.usage.per_app_secs.get("roblox*"), Some(&20));
        e.decide(&rules, &procs, tick(90));
        assert_eq!(
            e.usage.per_app_secs.get("roblox*"),
            Some(&50),
            "capped at the 30s interval"
        );
    }

    /// A pattern reaches only the child's own processes, as a group's word does.
    #[test]
    fn a_limit_with_stars_leaves_other_accounts_programs_alone() {
        let procs = [proc(1, "RobloxPlayerBeta.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        e.usage.day = Some(day());
        e.usage.per_app_secs.insert("*roblox*".into(), 3600);
        let a = e.decide(
            &limited("*roblox*", 1),
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[]), true),
        );
        assert!(kills(&a).is_empty(), "{a:?}");
    }

    /// A blocklist entry with stars closes everything it meets at once; one without is exact, and
    /// may leave off `.exe`.
    #[test]
    fn a_blocklist_entry_with_stars_closes_every_match_and_one_without_is_exact() {
        let procs = [
            proc(1, "RobloxPlayerBeta.exe"),
            proc(2, "notepad.exe"),
            proc(3, "msedge.exe"),
            proc(4, "Minecraft.exe"),
        ];
        let child = owned(&procs, &[1, 2, 3, 4]);
        let mut e = RulesEnforcer::new(Usage::default());
        let a = e.decide(
            &blocking(&["*roblox*", "Minecraft"]),
            &procs,
            tk_web(Instant::now(), &[(EDGE_ROBLOX, 5)], child, true),
        );
        assert_eq!(kills(&a), [1, 3, 4]);
        assert!(a.contains(&stopped("msedge.exe", StopReason::Blocked)));
        let b = e.decide(&blocking(&["Roblox"]), &procs, tk(Instant::now(), 0));
        assert!(
            kills(&b).is_empty(),
            "\"Roblox\" is roblox.exe, which is not running: {b:?}"
        );
    }

    /// The reported case end to end: 200 minutes of Roblox, then a 45-minute limit. The limit is on
    /// the day, so it is already spent, and Roblox is closed at the next check.
    #[test]
    fn a_limit_set_after_the_play_starts_from_what_was_played() {
        let procs = [proc(7, "RobloxPlayerBeta.exe")];
        let child = owned(&procs, &[7]);
        for name in ["*roblox*", "RobloxPlayerBeta.exe", "robloxplayerbeta"] {
            let mut e = played(249, &[("robloxplayerbeta.exe", 200)]);
            let a = e.decide(
                &limited(name, 45),
                &procs,
                tk_web(Instant::now(), &[], child.clone(), true),
            );
            assert_eq!(kills(&a), [7], "{name}");
            assert!(a.contains(&stopped(
                "RobloxPlayerBeta.exe",
                StopReason::AppLimit { limit_mins: 45 }
            )));
        }
        // A limit above what was played closes nothing, and counts on from it.
        let mut e = played(249, &[("robloxplayerbeta.exe", 200)]);
        let a = e.decide(
            &limited("*roblox*", 300),
            &procs,
            tk_web(Instant::now(), &[], child, true),
        );
        assert!(kills(&a).is_empty());
        assert_eq!(e.usage.per_app_secs.get("*roblox*"), Some(&(200 * 60 + 30)));
    }

    /// Several matching programs can run at once, so their sum can exceed the time that passed; the
    /// day's screen time is the most a pool can start from. Exactly at it is kept.
    #[test]
    fn a_pool_starts_from_no_more_than_the_days_screen_time() {
        let idle = || tk_active(Instant::now(), 0, false);
        let mut e = played(150, &[("game1.exe", 100), ("game2.exe", 100)]);
        e.decide(&limited("game*", 600), &[], idle());
        assert_eq!(e.usage.per_app_secs.get("game*"), Some(&(150 * 60)));
        let mut e = played(150, &[("game1.exe", 100), ("game2.exe", 50)]);
        e.decide(&limited("game*", 600), &[], idle());
        assert_eq!(
            e.usage.per_app_secs.get("game*"),
            Some(&(150 * 60)),
            "at the day's total"
        );
        let mut e = played(150, &[("game1.exe", 100), ("game2.exe", 49)]);
        e.decide(&limited("game*", 600), &[], idle());
        assert_eq!(e.usage.per_app_secs.get("game*"), Some(&(149 * 60)));
    }

    /// A pool already counting keeps its count; one that reaches nothing that ran gets no entry.
    #[test]
    fn a_pool_with_a_count_is_not_started_again() {
        let idle = || tk_active(Instant::now(), 0, false);
        let mut e = played(249, &[("robloxplayerbeta.exe", 200)]);
        e.usage.per_app_secs.insert("*roblox*".into(), 10 * 60);
        e.decide(&limited("*roblox*", 600), &[], idle());
        assert_eq!(e.usage.per_app_secs.get("*roblox*"), Some(&(10 * 60)));
        e.decide(&limited("*minecraft*", 600), &[], idle());
        assert!(!e.usage.per_app_secs.contains_key("*minecraft*"));
    }

    /// Yesterday's running time is not today's: on a new day every pool starts from nothing.
    #[test]
    fn a_new_day_starts_no_pool_from_yesterday() {
        let mut e = played(249, &[("robloxplayerbeta.exe", 200)]);
        e.usage.day = day().pred_opt();
        let procs = [proc(7, "RobloxPlayerBeta.exe")];
        let a = e.decide(
            &limited("*roblox*", 45),
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[7]), true),
        );
        assert!(kills(&a).is_empty(), "{a:?}");
        assert_eq!(e.usage.per_app_secs.get("*roblox*"), Some(&30));
        assert_eq!(e.usage.running_secs.get("robloxplayerbeta.exe"), Some(&30));
    }

    /// A group set up after the play starts from it too.
    #[test]
    fn a_group_set_up_after_the_play_starts_from_what_its_members_ran() {
        let rules = Rules {
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec!["Minecraft.exe".into()],
                words: vec!["roblox".into()],
                limit_mins: 30,
            }],
            ..Default::default()
        };
        let mut e = played(
            100,
            &[
                ("minecraft.exe", 20),
                ("robloxplayerbeta.exe", 15),
                ("notepad.exe", 50),
            ],
        );
        e.decide(&rules, &[], tk_active(Instant::now(), 0, false));
        assert_eq!(e.usage.per_group_secs.get("Games"), Some(&(35 * 60)));
    }

    /// The day's running count: the child's programs, once per name however many copies run, only
    /// while somebody is at the machine, and nothing when the snapshot is unknown.
    #[test]
    fn the_running_count_holds_each_of_the_childs_programs_while_in_use() {
        let child = Some(BTreeMap::from([
            (1, "Game.exe".to_string()),
            (2, "game.exe".to_string()),
            (3, "Notes.exe".to_string()),
        ]));
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &Rules::default(),
            &[],
            tk_web(Instant::now(), &[], child.clone(), false),
        );
        assert!(
            e.usage.running_secs.is_empty(),
            "an idle check adds no entry, not even a zero: {:?}",
            e.usage.running_secs
        );
        e.decide(
            &Rules::default(),
            &[],
            tk_web(Instant::now(), &[], child.clone(), true),
        );
        let counted = BTreeMap::from([("game.exe".to_string(), 30), ("notes.exe".to_string(), 30)]);
        assert_eq!(e.usage.running_secs, counted);
        e.decide(
            &Rules::default(),
            &[],
            tk_web(Instant::now(), &[], child, false),
        );
        e.decide(
            &Rules::default(),
            &[],
            tk_web(Instant::now(), &[], None, true),
        );
        assert_eq!(
            e.usage.running_secs, counted,
            "idle, or nobody known to be running"
        );
    }

    /// Patterns need the owner snapshot; exact names do not.
    #[test]
    fn a_pattern_in_either_list_needs_process_owners() {
        assert!(limited("*roblox*", 30).has_words());
        assert!(blocking(&["roblox*"]).has_words());
        assert!(!limited("Roblox", 30).has_words());
        assert!(!blocking(&["Roblox"]).has_words());
    }

    /// A pattern that would reach nearly everything is refused at the door, naming itself; a plain
    /// name and a good pattern are not.
    #[test]
    fn a_pattern_too_broad_or_malformed_is_refused_when_saved() {
        for bad in [
            blocking(&["*"]),
            limited("*ro*", 30),
            blocking(&["rob*lox"]),
        ] {
            let err = bad.validate().unwrap_err();
            assert!(err.contains('*'), "{err}");
        }
        for good in [
            limited("Roblox", 30),
            limited("*roblox*", 30),
            blocking(&["roblox*", "game.exe"]),
        ] {
            assert_eq!(good.validate(), Ok(()));
        }
    }

    /// The today card reads a pattern's count under the pattern.
    #[test]
    fn the_today_card_reads_a_limit_with_stars_under_its_pattern() {
        let mut usage = Usage {
            day: Some(day()),
            ..Default::default()
        };
        usage.per_app_secs.insert("*roblox*".into(), 50 * 60);
        let s = today_summary(
            &limited("*Roblox*", 45),
            day(),
            Adjustments::default(),
            &usage,
            None,
            None,
            None,
        );
        assert_eq!(
            s["per_app"],
            serde_json::json!([{ "name": "*Roblox*", "used_mins": 50, "limit_mins": 45 }])
        );
    }

    /// What the dashboard asks about before saving: a limit or group the save would leave already
    /// used up, and not one that was used up before it.
    #[test]
    fn saving_names_the_limits_it_leaves_already_used_up() {
        let usage = played(249, &[("robloxplayerbeta.exe", 200)]).usage;
        let none = BTreeSet::new();
        let roblox = |limit_mins| SpentOnSave {
            name: "*roblox*".into(),
            used_mins: 200,
            limit_mins,
        };
        assert_eq!(
            spent_on_save(&Rules::default(), &limited("*roblox*", 45), &usage, &none),
            [roblox(45)]
        );
        assert_eq!(
            spent_on_save(&Rules::default(), &limited("*roblox*", 200), &usage, &none),
            [roblox(200)],
            "exactly at the limit is used up"
        );
        assert!(
            spent_on_save(&Rules::default(), &limited("*roblox*", 201), &usage, &none).is_empty()
        );
        assert!(
            spent_on_save(
                &limited("*roblox*", 30),
                &limited("*roblox*", 45),
                &usage,
                &none
            )
            .is_empty(),
            "already used up before the save"
        );
        assert!(spent_on_save(&Rules::default(), &limited("Roblox", 45), &usage, &none).is_empty());
        // A limit of 0 is off: never used up, before the save or after it.
        assert!(
            spent_on_save(&Rules::default(), &limited("*roblox*", 0), &usage, &none).is_empty()
        );
        assert_eq!(
            spent_on_save(
                &limited("*roblox*", 0),
                &limited("*roblox*", 45),
                &usage,
                &none
            ),
            [roblox(45)]
        );
        let group = Rules {
            app_groups: vec![AppGroup {
                name: "Games".into(),
                apps: vec![],
                words: vec!["roblox".into()],
                limit_mins: 60,
            }],
            ..Default::default()
        };
        assert_eq!(
            spent_on_save(&Rules::default(), &group, &usage, &none),
            [SpentOnSave {
                name: "Games".into(),
                used_mins: 200,
                limit_mins: 60
            }]
        );
        assert!(
            spent_on_save(&group, &group, &usage, &none).is_empty(),
            "a group already used up before the save is not named"
        );
        let mut roomy = group.clone();
        roomy.app_groups[0].limit_mins = 300;
        assert!(
            spent_on_save(&Rules::default(), &roomy, &usage, &none).is_empty(),
            "a group with time left is not named"
        );
    }

    /// Two spellings of one pattern are one pool, charged once a tick and held to the stricter
    /// limit, and they take no other pattern's place.
    #[test]
    fn two_spellings_of_one_pattern_are_one_pool() {
        let rules = Rules {
            app_limits: [
                ("*ROBLOX*".to_string(), 30),
                ("*roblox*".to_string(), 45),
                ("game*".to_string(), 60),
            ]
            .into(),
            ..Default::default()
        };
        let procs = [proc(1, "RobloxPlayerBeta.exe"), proc(2, "GameMaker.exe")];
        let mut e = RulesEnforcer::new(Usage::default());
        e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[1, 2]), true),
        );
        assert_eq!(
            e.usage.per_app_secs.get("*roblox*"),
            Some(&30),
            "charged once"
        );
        assert_eq!(e.usage.per_app_secs.get("game*"), Some(&30));
        e.usage.per_app_secs.insert("*roblox*".into(), 30 * 60);
        e.usage.per_app_secs.insert("game*".into(), 60 * 60);
        let a = e.decide(
            &rules,
            &procs,
            tk_web(Instant::now(), &[], owned(&procs, &[1, 2]), true),
        );
        assert_eq!(
            kills(&a),
            [1, 2],
            "the stricter 30 minutes holds, and game* still counts"
        );
    }
}
