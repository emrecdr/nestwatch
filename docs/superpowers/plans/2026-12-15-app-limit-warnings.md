# App-Limit Warnings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Warn the child 15, 5 and 1 minutes before an app limit, a `*` limit or a group limit
closes an app, the way the PC's own budget already warns.

**Architecture:** `RulesEnforcer` gains one `countdown::Countdown` per configured limit, fed each
tick with that limit's remaining minutes. A downward crossing emits a new
`RuleAction::LimitWarning`, unless the apps it covers are closed or the PC's own time (budget or
bedtime) ends at or before it. `run_rules_enforcer` turns the action into a child notice in the
configured language and, when the notice is delivered, an `app_countdown` row in the usage
history.

**Tech Stack:** Rust 2024; tests with `cargo test`; `tokio` for the loop-level test.

**Spec:** `docs/superpowers/specs/2026-12-15-app-limit-warnings-design.md`

**As built:** this is the plan as written before the build. The spec records what shipped,
including what changed on the way: nothing is said while nobody is at the PC; an app closed in
the same check is never named; same-named groups count down apart; an app's own limit also gives
way to a group or `*` limit that closes the app at or before it; and the dashboard's Usage history
card shows each countdown row's limit and minutes left. `Curfew::mins_until_closed` below is now
`Curfew::mins_until_bedtime`.

## Global Constraints

- Thresholds are `crate::countdown::WARN_AT_MINS` (15, 5, 1), read from there and never restated.
- An app still closes exactly at its limit. No grace minute, and no new setting.
- Blocked apps (the blocklist) get no warning.
- Skip a limit's warning when the PC's time ends **at or before** the limit's remaining time. The
  PC's time is the daily budget, only when its action is `Lock` or `Shutdown`, together with a
  coming routine's cut, and bedtime. Bedtime counts as 0 while the window is open.
- Remaining minutes are rounded down: `(limit_secs - used_secs) / 60`.
- `decide` stays pure: bedtime arrives as a `Tick` field.
- Child-facing text only through a `*_message(.., lang)` function, with a test over
  `Language::ALL`. `tests/translated_strings.rs` must stay green.
- History event name `app_countdown`, recorded only when `notify_child` returned `true`.
- No commits unless the owner asks in that turn. Skip every commit step until then.
- Gates before done: `cargo fmt --all -- --check`; `cargo clippy --all-targets --locked -- -D
  warnings`; the same with `--target x86_64-pc-windows-gnu`; `cargo test --all-targets --locked`;
  `cd web && npm test`; Windows rustdoc at exactly 38 warnings. Never pipe a gate's output.

## Review Focus

1. **A `Warn`-action budget that is spent does not end the PC**, so app warnings must still come.
   Pinned in Task 3 (`a_warn_only_budget_does_not_count_as_the_pc_ending`).
2. **A tie between the PC's time and a limit's.** Equal skips, one more minute on the PC warns.
   Both sides are pinned in Task 3, or a `<=` to `<` mutant survives.
3. **A parent lowers a limit while the app is closed**, so remaining jumps across 15 with nothing
   open. Expect no popup naming nothing. Pinned in Task 3
   (`a_limit_lowered_while_its_app_is_closed_says_nothing`).
4. **A parent lowers a limit below what is already used, while the app is open.** Expect the kill
   and its closing notice, and no "1 minute left" in the same tick. Pinned in Task 3
   (`a_spent_limit_says_nothing_beside_its_closing_notice`).
5. **Two processes of one program, or two casings**, must not be listed twice in "Then … close".
   Pinned in Task 3 (`a_group_warns_once_for_its_pool_and_names_each_open_app_once`).

---

### Task 1: Bedtime as minutes, on every tick

**Files:**
- Modify: `src/curfew.rs` (beside `mins_until_active`, ~line 173; tests module)
- Modify: `src/rules.rs`: `Tick` (~line 1100); the `Tick` literal in `run_rules_enforcer`
  (~line 2372); every test `Tick` literal (`tk_active`, ~2967; and those at ~3710, 3724, 3745,
  3754, 4905, 5419 and 7010)

**Interfaces:**
- Produces: `Curfew::mins_until_closed(&self, now: DateTime<FixedOffset>) -> Option<u32>`, and
  `Tick::bedtime_in: Option<u32>`, which is `Some(0)` while the window is open, `Some(m)` when it
  opens within `LOOKAHEAD_MINS`, and `None` when it is further off or curfew is off.

- [ ] **Step 1: Write the failing test** in `src/curfew.rs` tests, modelled on
  `mins_until_active_counts_down_to_the_window`, using the same fixture curfew:

```rust
#[test]
fn mins_until_closed_is_zero_inside_the_window_and_counts_down_before_it() {
    // inside the window
    assert_eq!(c.mins_until_closed(inside), Some(0));
    // ten minutes before it opens
    assert_eq!(c.mins_until_closed(ten_before), Some(10));
    // further than LOOKAHEAD_MINS before it
    assert_eq!(c.mins_until_closed(an_hour_before), None);
    // curfew switched off, at a time that would otherwise be inside
    assert_eq!(off.mins_until_closed(inside), None);
}
```

- [ ] **Step 2: Run it.** `cargo test --lib -- curfew::tests::mins_until_closed`.
  Expected: it fails to compile, because `mins_until_closed` does not exist yet.
- [ ] **Step 3: Implement `mins_until_closed`.** It returns `Some(0)` when `is_active_at(now)`,
  else `mins_until_active(now)`. Add `pub bedtime_in: Option<u32>` to `Tick`, documented as in
  Interfaces. Set it in `run_rules_enforcer`'s config snapshot to
  `guard.curfew.mins_until_closed(at)`, from the same `at` as `rules_in_force`. Set it to `None` in
  every test literal.
- [ ] **Step 4: Run it.** Run the same test, then `cargo test --lib -- rules::`.
  Expected: PASS, and nothing else changes.

### Task 2: What the warning says

**Files:**
- Modify: `src/rules.rs`, beside `app_stopped_message` (~line 2796), with its tests beside
  `budget_countdown_messages_read_naturally_at_every_threshold` (~line 6056)

**Interfaces:**
- Produces, `pub` in `rules.rs`:

```rust
/// The limit a [`RuleAction::LimitWarning`] counts down for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WarnedLimit {
    /// An app's own limit, naming the app as its process calls itself.
    App { app: String, limit_mins: u32 },
    /// A `*` limit, by its text as the parent wrote it, and the open apps it will close.
    Pattern { name: String, limit_mins: u32, closes: Vec<String> },
    /// A group's pool, by the group's name, and the open apps it will close.
    Group { name: String, limit_mins: u32, closes: Vec<String> },
}
impl WarnedLimit {
    pub fn name(&self) -> &str;        // app, or name
    pub fn closes(&self) -> Vec<String>; // [app] for App
    pub fn limit_mins(&self) -> u32;
    pub fn tag(&self) -> &'static str; // "app_limit" for App and Pattern, "group_pool" for Group — StopReason's tags
}
fn limit_warning_message(limit: &WarnedLimit, mins: u32, lang: Language) -> String;
fn spoken_list(names: &[String], lang: Language) -> String;
```

- **Exact copy.** `{n}` is `limit.name()`. Each body is followed, for `Pattern` and `Group` only,
  by a space and the "then" sentence, where `{list}` is `spoken_list(closes)`:

| lang | 15 (any `m` but 5 and 1) | 5 | 1 | then, one app | then, several |
|---|---|---|---|---|---|
| En | `{n}: {m} minutes left today.` | `{n}: 5 minutes left today — good time to save.` | `{n}: 1 minute left!` | `Then {list} closes.` | `Then {list} close.` |
| Nl | `{n}: nog {m} minuten vandaag.` | `{n}: nog 5 minuten — sla je werk even op.` | `{n}: nog 1 minuut!` | `Daarna gaat {list} dicht.` | `Daarna gaan {list} dicht.` |
| Tr | `{n}: bugün {m} dakika kaldı.` | `{n}: 5 dakika kaldı — işini kaydetmek için iyi bir zaman.` | `{n}: 1 dakika kaldı!` | `Sonra {list} kapanacak.` | `Sonra {list} kapanacak.` |

- `spoken_list` joins with `, ` and puts the language's "and" before the last name: En ` and `,
  Nl ` en `, Tr ` ve `. One name is returned as it is.

- [ ] **Step 1: Write the failing tests.**

```rust
#[test]
fn a_limit_warning_names_the_limit_in_every_language_at_every_threshold() {
    let app = WarnedLimit::App { app: "Roblox.exe".into(), limit_mins: 60 };
    for lang in Language::ALL { for m in crate::countdown::WARN_AT_MINS {
        let text = limit_warning_message(&app, m, lang);
        assert!(text.starts_with("Roblox.exe: "), "{text}");
        assert!(text.contains(&m.to_string()), "{text}");
    }}
    assert_eq!(limit_warning_message(&app, 5, Language::En),
               "Roblox.exe: 5 minutes left today — good time to save.");
    assert_eq!(limit_warning_message(&app, 1, Language::Nl), "Roblox.exe: nog 1 minuut!");
    assert_eq!(limit_warning_message(&app, 15, Language::Tr), "Roblox.exe: bugün 15 dakika kaldı.");
}

#[test]
fn a_shared_limit_says_which_open_apps_will_close() {
    let games = |closes: &[&str]| WarnedLimit::Group { name: "Games".into(), limit_mins: 90,
        closes: closes.iter().map(|s| s.to_string()).collect() };
    assert_eq!(limit_warning_message(&games(&["Roblox.exe"]), 15, Language::En),
               "Games: 15 minutes left today. Then Roblox.exe closes.");
    assert_eq!(limit_warning_message(&games(&["Minecraft.exe", "Roblox.exe"]), 5, Language::En),
               "Games: 5 minutes left today — good time to save. Then Minecraft.exe and Roblox.exe close.");
    assert_eq!(limit_warning_message(&games(&["A.exe", "B.exe", "C.exe"]), 1, Language::Nl),
               "Games: nog 1 minuut! Daarna gaan A.exe, B.exe en C.exe dicht.");
    assert!(limit_warning_message(&games(&["A.exe", "B.exe"]), 15, Language::Tr).ends_with("Sonra A.exe ve B.exe kapanacak."));
    // An app's own limit never adds a "then" sentence, in any language.
    let app = WarnedLimit::App { app: "Roblox.exe".into(), limit_mins: 60 };
    for lang in Language::ALL { for m in crate::countdown::WARN_AT_MINS {
        assert_eq!(limit_warning_message(&app, m, lang).matches("Roblox.exe").count(), 1);
    }}
}

#[test]
fn a_warned_limit_reports_the_tags_the_closing_notice_uses() {
    // App, Pattern -> "app_limit"; Group -> "group_pool"; closes() of App is [app];
    // name() and limit_mins() of each variant.
}
```

- [ ] **Step 2: Run them.** `cargo test --lib -- rules::tests::a_limit_warning rules::tests::a_shared_limit rules::tests::a_warned_limit`.
  Expected: compile failure, because none of these exist yet.
- [ ] **Step 3: Implement `WarnedLimit`, its four methods, `spoken_list` and `limit_warning_message`**
  exactly as the copy table says. Allow `dead_code` on the message until Task 4 calls it, or land
  Tasks 2 to 4 before the first full clippy run.
- [ ] **Step 4: Run them.** Run the three tests, then
  `cargo test --test translated_strings`. Expected: PASS.

### Task 3: The countdown per limit, in `decide`

**Files:**
- Modify: `src/rules.rs`:
  - `PatternLimit` (~line 547): add `name: String`, the rule text trimmed, first spelling kept;
  - `Targets::from_rules` (~line 607): fill `name`;
  - `RuleAction` (~line 1197): add a variant;
  - `RulesEnforcer` (~line 1288) and `new` (~line 1355): add the countdowns;
  - `decide` (~line 1484): the new step.
- Test: `src/rules.rs` tests module, near `app_limit_kills_when_exceeded` (~line 5662).

**Interfaces:**
- Consumes: `Tick::bedtime_in` (Task 1); `WarnedLimit` (Task 2).
- Produces: `RuleAction::LimitWarning { limit: WarnedLimit, mins: u32 }`, where `mins` is one of
  `WARN_AT_MINS`.
- Private:
  - `enum LimitKey { App(String), Pattern(String), Group(String) }`, deriving `Ord`. It keeps a
    group named like an app on its own countdown.
  - Field `limit_countdowns: BTreeMap<LimitKey, Countdown>` on `RulesEnforcer`.
  - `fn pc_ends_in(&self, rules: &Rules, budget_mins: u32, t: &Tick) -> Option<u32>`: the minimum
    of three readings, each counted only when it applies:
    - the budget's remaining minutes, read like the PC countdown and cut by
      `mins_until_cut(&t.coming_budgets)`, only when `budget_mins > 0` and the action is not
      `Warn`;
    - `mins_until_cut` on its own when `budget_mins == 0` and the action is not `Warn`;
    - `t.bedtime_in`.

**The new step in `decide`.** Move `let budget_mins = …` up to just after the kill loop, and add
this step there, before the budget section, so a tick's actions run kills, then limit warnings,
then budget actions. Visit limits in a fixed order: `targets.app_limits` (map order), then
`pattern_limits` (config order), then `groups` (config order). For each limit:

1. Compute `used` and `limit_secs = limit_mins * 60`:
   - an app limit reads `per_app_secs[key]`;
   - a pattern limit reads `per_app_secs[l.key]`;
   - a group reads `per_group_secs[name]`.
2. If `used >= limit_secs`, `reset()` its countdown and go on (it is spent).
3. Otherwise `left = ((limit_secs - used) / 60) as u32`, and `crossed = countdown.observe(left)`.
   Always observe, even when the warning will be skipped.
4. List the open apps it covers, in this tick's `procs`, by the same tests the kill loop uses:
   - an app limit: processes whose `norm(name) == key`;
   - a pattern limit: `reaches(&l.matched, pid, &n)`;
   - a group: its `member` test.

   Factor `member` into a closure over `(group, proc)` that both places call. Keep each display
   name once, deduplicated by `norm`, the first spelling seen, sorted by `norm`.
5. Push `LimitWarning` only when `crossed` is `Some`, at least one app is open, and
   `pc_ends_in(..)` is `None` or `> left`.

Finally, `retain` only the keys of limits configured this tick.

- [ ] **Step 1: Write the failing tests.** Use the module's helpers: `proc`, `tk`, `tk_active`,
  `limited`, `owned`, `tk_web`, `day()`, and `Usage { day: Some(day()), .. }` to start a day
  under way. Add a helper
  `fn limit_warnings(a: impl IntoIterator<Item = RuleAction>) -> Vec<(String, u32)>` returning
  `(limit.name(), mins)`.

```rust
#[test] fn an_app_limit_warns_at_15_5_and_1_minutes_on_the_way_down()
// limit "game.exe" 20 min, procs [proc(10, "Game.exe")], fresh usage, 40 ticks of tk(now, 0):
// limit_warnings == [("Game.exe",15), ("Game.exe",5), ("Game.exe",1)]; the 40th tick kills.

#[test] fn a_closed_app_is_never_warned()
// the same rules, procs [] for 40 ticks: no LimitWarning.

#[test] fn a_limit_lowered_while_its_app_is_closed_says_nothing()
// used 10 min of a 30-min limit, app closed: tick at 30, then at 20 (crosses 15 with nothing
// open) -> no LimitWarning. Reopen it and lower to 15 -> no "15" either (already crossed); and
// at 5 -> ("Game.exe", 5).

#[test] fn a_spent_limit_says_nothing_beside_its_closing_notice()
// app open with 2 min left; the parent lowers the limit below used -> actions == [Kill, AppStopped],
// no LimitWarning. Raise it to used + 10 min -> the first tick primes silently; descending to 5 warns 5.

#[test] fn a_group_warns_once_for_its_pool_and_names_each_open_app_once()
// group "Games" 20 min, apps ["Minecraft.exe","roblox.exe","tetris.exe"]; procs
// [proc(1,"Minecraft.exe"), proc(2,"minecraft.exe"), proc(3,"roblox.exe")] -> each threshold once,
// limit == WarnedLimit::Group{ name:"Games", limit_mins:20,
//   closes: vec!["Minecraft.exe","roblox.exe"] }  (tetris not open; minecraft once)

#[test] fn a_star_limit_warns_by_its_own_name_and_names_what_closes()
// limited("*Roblox*", 20) with procs/child/tk_web as in
// a_limit_with_stars_reaches_every_matching_program_and_page -> WarnedLimit::Pattern{ name:"*Roblox*",
//   closes contains "RobloxPlayerBeta.exe" and "msedge.exe" }.

#[test] fn no_app_warning_when_the_pcs_budget_ends_first()
// Lock budget 30, used 0; app limit 40 on an open app: TimeWarning 15/5/1 come; no LimitWarning.

#[test] fn on_a_tie_the_pc_warns_and_one_minute_more_lets_the_app_warn()
// Both sides of the bound, through pc_ends_in:
//  * the app's `left` equals the PC's remaining at the crossing tick -> no LimitWarning;
//  * the PC has one minute more -> the LimitWarning comes.

#[test] fn a_warn_only_budget_does_not_count_as_the_pc_ending()
// budget_action Warn, budget already spent; app open with a 20-min limit -> 15/5/1 LimitWarnings come.

#[test] fn no_app_warning_when_bedtime_comes_first()
// tick with bedtime_in Some(3) while the app crosses 5 -> skipped; Some(0) -> skipped;
// None -> warns. (Set bedtime_in on the Tick from tk().)

#[test] fn more_time_for_an_app_re_arms_its_warnings()
// after 15 and 5 were announced, the limit is raised by 30 min -> descending again announces 15.

#[test] fn a_group_named_like_an_app_keeps_its_own_countdown()
// app limit "game.exe" 20 and group named "game.exe" (apps ["game.exe"]) 40: the app's warnings
// come at its own minutes, unaffected by the group's.

#[test] fn a_removed_limit_drops_its_countdown()
// after ticks with two limits, a tick with one -> e.limit_countdowns.len() == 1.

#[test] fn a_restart_partway_down_does_not_replay_an_apps_warnings()
// a new enforcer with 4 min left on the app -> only ("Game.exe", 1).
```

- [ ] **Step 2: Run them.** `cargo test --lib -- rules::tests`.
  Expected: compile failure, because the variant does not exist yet. Then, with an empty step in
  `decide`, each new test fails on its assertion.
- [ ] **Step 3: Implement** the variant, `LimitKey`, the field, `pc_ends_in`, `PatternLimit.name`
  and the step in `decide`, as Interfaces says.
- [ ] **Step 4: Run them.** `cargo test --lib -- rules::tests`. Expected: the new tests pass.
- [ ] **Step 5: Run the whole suite.** `cargo test --all-targets --locked`. An existing test that
  compares exact action lists may now also see a `LimitWarning`. First check against the spec that
  the warning is right. If it is, add it to that test's expected list, never a blanket filter, and
  record a `Ruling:` line in the ledger. If it is wrong, fix the code.

### Task 4: The notice and the history row

**Files:**
- Modify: `src/rules.rs`, the action loop in `run_rules_enforcer`, beside the `TimeWarning` arm
  (~line 2541)
- Create: `tests/enforcer_app_countdown.rs`, modelled on `tests/enforcer_day.rs`, as its own
  binary because `NESTWATCH_DATA_DIR` is process-wide

**Interfaces:**
- Consumes: `RuleAction::LimitWarning` (Task 3); `limit_warning_message` and the
  `WarnedLimit` methods (Task 2).
- Produces: usage-log rows
  `{"event":"app_countdown","limit":<name>,"reason":<tag>,"minutes_remaining":<mins>,"limit_mins":<n>,"closes":[..]}`.

- [ ] **Step 1: Write the failing test.**

```rust
#[tokio::test]
async fn an_app_limit_warns_three_times_in_order_and_records_each_delivered_warning() {
    // enforcer_day.rs's setup. seed_usage with day=today, per_app_secs {"minecraft.exe": 100*60};
    // rules.app_limits {"Minecraft.exe": 120}, budget 0. FakeControl lists Minecraft.exe (pid 1003).
    // First tick primes: no notice. set_app_limit(115) -> notice "Minecraft.exe: 15 minutes left today."
    // (starts_with, since the ask hint follows); 105 -> starts "Minecraft.exe: 5 minutes left today";
    // 101 -> starts "Minecraft.exe: 1 minute left!".
    // events(&log, "app_countdown") minutes_remaining == [15, 5, 1], each with
    // limit "Minecraft.exe", reason "app_limit", limit_mins equal to the limit at that step,
    // closes ["Minecraft.exe"].
}

#[tokio::test]
async fn a_warning_the_os_refused_is_not_recorded() {
    // the same setup, but fake.fail_notifications(..) first; cross 15 -> no app_countdown row.
}
```

  If the two tests cannot share one binary because of the process-wide data folder, put the
  second in its own file, `tests/enforcer_app_countdown_refused.rs`.
- [ ] **Step 2: Run it.** `cargo test --test enforcer_app_countdown`.
  Expected: FAIL, because no notice arrives: the arm does not exist yet.
- [ ] **Step 3: Implement the arm.** Build
  `msg = with_hint(limit_warning_message(&limit, mins, lang), hint.as_deref())`. If
  `notify_child(&control, &msg, lang).await` is true, record `app_countdown` with the fields
  above.
- [ ] **Step 4: Run it.** Run the same test, then `cargo test --test translated_strings`.
  Expected: PASS.

### Task 5: The docs and the Windows checklist

**Files:**
- Modify: `README.md`, the **Warnings** row (line ~92)
- Modify: `CHANGELOG.md`, Unreleased → Added
- Modify: `docs/WINDOWS-TESTING.md`: a new `### H17` after §H16; the count sentence (~line 817)
- Modify: the counts in `README.md` (~line 489) and `docs/OPEN-FINDINGS.md` (~lines 87 and 91)

- [ ] **Step 1: Write the doc text.**
  - **README.** The Warnings row gains one sentence: an app's own limit, a `*` limit and a group
    get the same 15, 5 and 1-minute warnings while their apps are open. A group or `*` limit's
    warning names the apps that will close. There is no warning when the PC's budget or bedtime
    ends first.
  - **CHANGELOG.** One "Added" bullet in the file's style, saying it closes the son's report.
  - **WINDOWS-TESTING.** New section
    `### H17. Warnings before an app's own limit (new in the next release)`, with two items:
    1. An app limit warns at 15, 5 and 1. Set Minecraft's limit to 17 minutes and keep it open.
       Expect three popups, then the closing notice, and three `app_countdown` rows in **Usage
       history**. (Corrected after the build: this said "in the export", but the export's download
       holds the daily totals only; the checklist item says Usage history.)
    2. No warning when the PC ends first. Set a budget shorter than the app's limit. Expect only
       the PC's warnings.
- [ ] **Step 2: Run the count test.** `cargo test --test doc_claims`. Expected: FAIL, naming each
  file whose "N items across §H1–§HN" sentence is now wrong.
- [ ] **Step 3: Update every count it names**, and the box count (276 plus the new items). In
  `docs/WINDOWS-TESTING.md`'s history sentence, add "where it held 98 at §H16's writing".
- [ ] **Step 4: Run every gate** from Global Constraints. Expected: all green, and Windows rustdoc
  at exactly 38 warnings.
- [ ] **Step 5: Run mutation on the diff**, isolated in a scratchpad copy with its own
  `CARGO_TARGET_DIR`:
  `cargo mutants --no-shuffle --in-place --in-diff <diff>`. Compare it against
  `.cargo/mutants-baseline.txt` the way `ci.yml` does, with `LC_ALL=C`. Expected: no new
  survivors.
