//! `nestwatch doctor` — one screen that answers "is this actually working?".
//!
//! Before this existed, the only way to check an install was `docs/WINDOWS-TESTING.md`: ~50
//! manual checkboxes across `sc query`, `sc qc`, `netsh`, `dir` and `type`. That's a reasonable
//! acceptance test to run once; it is *not* a reasonable answer to "something seems off".
//!
//! Every check here is cheap, read-only, and reports a **fix** alongside any problem — the point
//! is to be actionable by a parent, not to produce a compliance report. Nothing here can change
//! the system.
//!
//! Deliberately *not* checked: the certificate's SANs (would need an X.509 parser for a single
//! diagnostic line).
//!
//! Note the enforcer-liveness check only means anything when run **against a live service** — a
//! one-shot CLI process has its own (never-beating) heartbeat cells, so it reports "not running"
//! from a separate process by construction. It is reported as a warning, not a failure, for that
//! reason; the dashboard banner is the reliable signal.

use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use anyhow::Result;
use serde_json::Value;

use crate::config::{self, Config};

/// The remediation a parent is told most often; one copy so the wording can't drift, and so a
/// change can't land in only the two non-Windows copies.
const RUN_INSTALL: &str = "Run `nestwatch install` from an elevated console.";

/// How long to wait when probing the local listener.
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Whether anything is accepting connections on this port, on this machine.
///
/// A TCP connect rather than parsing a tool's output: `winrm enumerate` and firewall rule names
/// are both localised, and a successful connect is the same evidence on every Windows language.
/// Callers that need the *reason* a connect failed keep their own `match` — this is for the ones
/// that only need the yes/no.
#[cfg(windows)]
fn listening(port: u16) -> bool {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    TcpStream::connect_timeout(&addr, PROBE_TIMEOUT).is_ok()
}

// `Debug` so a failing assertion names the level it got instead of printing nothing useful.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Level {
    Ok,
    Warn,
    Fail,
}

impl Level {
    fn tag(self) -> &'static str {
        match self {
            Level::Ok => "[ok]  ",
            Level::Warn => "[warn]",
            Level::Fail => "[FAIL]",
        }
    }
}

struct Check {
    level: Level,
    text: String,
    /// What to actually do about it. Shown indented under the check.
    fix: Option<String>,
}

#[derive(Default)]
struct Report {
    sections: Vec<(String, Vec<Check>)>,
}

impl Report {
    fn section(&mut self, title: &str) -> &mut Vec<Check> {
        self.sections.push((title.to_string(), Vec::new()));
        &mut self.sections.last_mut().expect("just pushed").1
    }

    fn counts(&self) -> (usize, usize) {
        let all = self.sections.iter().flat_map(|(_, c)| c);
        (
            all.clone().filter(|c| c.level == Level::Warn).count(),
            all.filter(|c| c.level == Level::Fail).count(),
        )
    }

    fn render(&self) -> String {
        // The version leads the report on purpose: `doctor` is what you run when something is
        // wrong on a machine you visit rarely, and "which build is this?" is the first question —
        // including whether a given security fix is present at all.
        let mut out = format!("\nnestwatch doctor — v{}\n", crate::VERSION);
        for (title, checks) in &self.sections {
            let _ = write!(out, "\n  {title}\n");
            for c in checks {
                let _ = writeln!(out, "    {} {}", c.level.tag(), c.text);
                if let Some(fix) = &c.fix {
                    for line in fix.lines() {
                        let _ = writeln!(out, "           {line}");
                    }
                }
            }
        }
        let (warns, fails) = self.counts();
        let summary = match (warns, fails) {
            (0, 0) => "\nAll good.\n".to_string(),
            (w, 0) => format!("\n{w} warning(s).\n"),
            (0, f) => format!("\n{f} problem(s).\n"),
            (w, f) => format!("\n{f} problem(s), {w} warning(s).\n"),
        };
        out.push_str(&summary);
        out
    }
}

fn ok(text: impl Into<String>) -> Check {
    Check {
        level: Level::Ok,
        text: text.into(),
        fix: None,
    }
}

fn warn(text: impl Into<String>, fix: impl Into<String>) -> Check {
    Check {
        level: Level::Warn,
        text: text.into(),
        fix: Some(fix.into()),
    }
}

/// Whether the service still carries its lock, from its permission list as `svclock::read_dacl`
/// read it, or the reason it could not be read.
///
/// Pure, and takes the text rather than reading it, so the three outcomes are tested where the
/// tests run; same shape as [`capture_check`]. Its only caller is in `platform_checks`, on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
fn lock_check(dacl: Result<String, String>) -> Check {
    match dacl {
        Ok(dacl) if crate::protection::lock_intact(&dacl) => {
            ok("HostHealthService is locked: Stop in Services is refused")
        }
        Ok(_) => warn(
            "HostHealthService is not locked: an administrator can stop it",
            "Run `nestwatch install` (asks for your dashboard password) to put the lock back, or \
             just restart the PC.",
        ),
        Err(e) => warn(
            format!("couldn't read HostHealthService's lock ({e})"),
            "Run `nestwatch doctor` from an elevated console.",
        ),
    }
}

/// How many different devices must share one address before it is worth mentioning.
///
/// Three, not two: one person running two browsers on the same PC is ordinary and would make a
/// threshold of two fire on a healthy install. A parent-facing diagnostic that cries wolf gets
/// ignored, which is the failure mode `DECLINED-OPTIONS.md` gives for refusing a coverage gate.
const MASQUERADE_MIN_DEVICES: usize = 3;
/// Does the access log look like a router that rewrites source addresses?
///
/// **Why this is worth a check at all.** `docs/REMOTE-ACCESS.md` records it as the one
/// configuration detail that earns a place above the others: if the router masquerades tunnel
/// traffic, every remote visitor arrives wearing the router's address. `audit.jsonl` then records
/// the router instead of the device — and the audit log's whole job is making access visible — and
/// the per-IP limiter shares one bucket across everyone who arrives that way, so one noisy client
/// throttles the rest.
///
/// **The signal.** On a LAN every device has its own address, so distinct devices produce distinct
/// `src_ip`s. Many *different* user agents arriving from *one* address is therefore not a normal
/// shape; it means something between the device and this machine is rewriting the source.
///
/// **What it cannot tell you**, stated because a diagnostic that overclaims is worse than none:
/// this cannot distinguish a masquerading VPN from any other NAT in the path, and it says nothing
/// at all until devices have actually signed in — a fresh install reports nothing because there is
/// nothing to see, not because the router is fine. It is a prompt to check the router's
/// configuration, never a verdict on it.
///
/// Reads `auth_success` only. `paired` carries a source address but no user agent, so it cannot
/// contribute to a count of *distinct devices* — including it would inflate the number with rows
/// that cannot be told apart.
fn masquerading_router(rows: &[Value]) -> Option<(String, usize)> {
    let mut by_source: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> =
        std::collections::BTreeMap::new();
    for row in rows {
        if row.get("event").and_then(Value::as_str) != Some("auth_success") {
            continue;
        }
        let (Some(ip), Some(agent)) = (
            row.get("src_ip").and_then(Value::as_str),
            row.get("user_agent").and_then(Value::as_str),
        ) else {
            continue;
        };
        by_source.entry(ip).or_default().insert(agent);
    }
    by_source
        .into_iter()
        .filter(|(_, agents)| agents.len() >= MASQUERADE_MIN_DEVICES)
        .max_by_key(|(_, agents)| agents.len())
        .map(|(ip, agents)| (ip.to_owned(), agents.len()))
}

/// What `doctor` should say about the trusted clock, given what was recorded and what the machine
/// reports now.
///
/// Pure and taking both readings as arguments, for the same reason `clock::decide` is: the zone
/// identity only exists on Windows, so a function that read it itself could not be tested anywhere
/// this suite runs.
///
/// This section exists because nothing reported on the tamper defence at all. `doctor` is what a
/// parent runs to find out whether the controls are actually working, and the clock is what stops
/// the two controls that hold — the budget reset and the curfew window — from being moved by a
/// child with no administrator rights and no prompt. A defence nobody can see the state of is one
/// nobody can tell has stopped applying.
fn clock_check(recorded_zone: Option<&str>, current_zone: Option<&str>, anchored: bool) -> Check {
    const REINSTALL: &str = "Re-run `nestwatch install` from an elevated console. It re-records \
both,\nand preserves your port, curfew and rules.";

    // No offset, no anchor: `clock::now` runs on plain local time whatever zone the file names.
    // Install and re-anchor write the two together, so a zone alone means a hand-edited file, and
    // asking it first is what keeps every arm below from calling that anchored.
    if !anchored {
        return warn(
            "clock NOT anchored — plain local time is in use",
            format!(
                "Changing the time zone needs no administrator rights, so the daily budget \
                 and the\ncurfew window can both be moved by the child until this is \
                 recorded.\n{REINSTALL}"
            ),
        );
    }

    match (recorded_zone, current_zone) {
        (Some(recorded), Some(current)) if recorded == current => ok(format!(
            "clock anchored to this machine's time zone ({recorded})"
        )),
        // The one that matters. Either the PC genuinely moved, or someone changed the zone —
        // and the service is currently ignoring the OS clock because of it, which is correct but
        // is not a state to leave running silently.
        (Some(recorded), Some(current)) => fail(
            format!(
                "time zone changed since install — recorded {recorded}, now {current}. \
                 Screen-time and curfew are using the recorded zone, not this one."
            ),
            "If the PC genuinely moved, re-anchor it: sign in to the dashboard and use\n             `Re-anchor the clock`, or re-run `nestwatch install`. If it did not move,\n             someone changed the time zone — the controls held, and that is what this says.",
        ),
        // Windows could not tell us, or this is a dev build. Not an error; just not the strong check.
        (Some(recorded), None) => ok(format!(
            "clock anchored (zone {recorded} recorded; this platform cannot read the current one)"
        )),
        // Nothing recorded, and this machine cannot report a zone either — so the absence says
        // nothing about when the install happened, and the arm below must not claim it does.
        // Splitting the two is not a nicety: the old single arm fired on a dev host for an
        // install made seconds earlier by the current binary, told the reader it "predates the
        // zone check", and prescribed a re-install that cannot record what cannot be read. A
        // warning that is wrong every time it appears on the machine a developer runs is a
        // warning they learn to skip, and it is real on Windows.
        (None, None) => warn(
            "clock anchored by offset only — this platform reports no time zone",
            // Bare `\n`: the printer already indents every line of a fix by eleven spaces
            // (see `Report::render`), so padding here lands on top of that.
            "Expected off Windows, where there is no zone identity to record: the service\n\
             falls back to the offset check, which is what it always used. On Windows this\n\
             instead means the system call is failing, and is worth a look."
                .to_string(),
        ),
        (None, Some(_)) => warn(
            "clock anchored by offset only — no time zone recorded",
            format!(
                "This install predates the zone check, so it uses the weaker one: an offset \
                 alone\ncannot tell two zones apart, and a child can shift the clock up to two \
                 hours in\nsummer by choosing one that shares the offset.\n{REINSTALL}"
            ),
        ),
    }
}

fn fail(text: impl Into<String>, fix: impl Into<String>) -> Check {
    Check {
        level: Level::Fail,
        text: text.into(),
        fix: Some(fix.into()),
    }
}

/// What `doctor` should say about this machine's ability to capture the screen at all.
///
/// **Three states, never two.** A supported build reports as checked, an unreadable build says it
/// could not be read, and an old build warns. Returning nothing on success would leave the report
/// with no "Screen capture" section, and an absent section reads exactly like a check that never
/// ran — the distinction this product spends real effort keeping everywhere else (`measured` on
/// `DayRow`, `focus_missing`, `Stamp::Missing` against `Stamp::Corrupt`). A parent whose
/// screenshots fail on a *modern* machine needs to see this was checked and was not the cause.
///
/// The unreadable case does **not** warn, matching `preflight::check_windows_build`: a
/// misbehaving syscall must not alarm a parent whose machine is almost certainly fine. But it does
/// not claim support either, because that would report an unmeasured thing as measured.
///
/// Pure, and takes the build rather than reading it, for the same reason [`version_check`] does:
/// the decision is then testable on the machine this is developed on, which is not the machine it
/// runs on. The floor itself stays in [`crate::preflight::capture_build_ok`] — one definition.
///
/// Its only non-test caller is inside `#[cfg(windows)] platform_checks`, so off Windows it is dead
/// by definition, and keeping it compiled here is the point: the decision stays testable where the
/// tests run. Same shape as the helpers in `install.rs`.
#[cfg_attr(not(windows), allow(dead_code))]
fn capture_check(build: u32) -> Check {
    if build == 0 {
        return ok(
            "could not read this Windows build number — assuming it is new enough for screen \
             capture, which is what install assumes too",
        );
    }
    if crate::preflight::capture_build_ok(build) {
        return ok(format!("Windows build {build} supports screen capture"));
    }
    warn(
        format!(
            "Windows build {build} is older than {} (version {}) — screenshots and the live \
             view cannot work on this machine",
            crate::preflight::MIN_CAPTURE_BUILD,
            crate::preflight::MIN_CAPTURE_VERSION
        ),
        "Everything else works normally on this build: screen-time limits, curfew, blocked apps \
         and the whole enforcement half are unaffected. Only the picture of the screen fails. \
         Run Windows Update — any Windows 10 still receiving updates is well past it.",
    )
}

/// What the system drive's BitLocker protection status means for this tool's guarantees.
///
/// Pure and taking the reading as an argument, for the reason [`clock_check`] gives: the WMI class
/// behind it exists only on Windows, so a function that read it itself could be tested nowhere this
/// suite runs.
///
/// # Why this is a check at all
///
/// Everything this tool says about tamper-resistance rests on one sentence, repeated across the
/// README, `SECURITY.md` and the header of `jsonl.rs`: the data directory is locked to SYSTEM and
/// Administrators, so a standard-user child cannot read or delete it. That is true for exactly as
/// long as **Windows is the thing deciding**. Boot a USB stick and NTFS is a filesystem like any
/// other, and the ACL is a note in a metadata field nobody is enforcing.
///
/// The loss is not the password. `config.json` holds an Argon2id hash at the OWASP floor
/// `auth::hash_password` documents, and a strong password survives being copied. It is the **TLS
/// private key**: copy that and you can stand up an impostor dashboard on the LAN whose
/// fingerprint matches the one the parent was told to verify, which is the whole of the
/// trust-on-first-use story in §2 of `SECURITY.md`. Nothing rotates that key but a re-install.
/// Writing `usage_state.json` offline is the cheaper version — the day's tally resets, and the
/// refusal counters cannot record it, because nothing was refused while the machine was off.
///
/// Disk encryption is the only control that closes this, which is what makes it worth a line here
/// rather than a paragraph nobody reads.
///
/// # Why it is a warning and not a failure
///
/// It is a property of the machine, and a parent on Windows Home without the hardware for Device
/// Encryption cannot simply turn it on. A `fail` they cannot act on is one they learn to skim, and
/// the Public-network line further down is the one that must survive that habit.
///
/// Its only non-test caller is inside `#[cfg(windows)] platform_checks`, so off Windows it is dead
/// by definition — kept compiled for the same reason [`capture_check`] is, so the decision stays
/// testable where the tests actually run.
#[cfg_attr(not(windows), allow(dead_code))]
fn disk_encryption_check(protection: Option<u8>) -> Check {
    // Win32_EncryptableVolume.ProtectionStatus: 0 off, 1 on, 2 unknown (volume locked). Numeric on
    // purpose — the same reason the Administrators check queries a SID: `manage-bde -status` prints
    // "Protection On", and that string is localised, so parsing it fails on the Dutch and Turkish
    // installs this product already ships translations for.
    const OFFLINE: &str = "The data folder is locked to SYSTEM and Administrators, which holds \
while Windows\n\
         is running. It is not a defence against starting another operating system from\n\
         a USB stick and reading the disk directly — and that path also copies the TLS\n\
         private key, after which an impostor dashboard on your network would show the\n\
         very fingerprint you were told to check.";
    // Both unreadable cases end the same way. Spelled once so that editing the advice cannot
    // silently change it in one arm only — the two were byte-identical and written differently,
    // which reads as a deliberate difference and is not one.
    const BY_HAND: &str = "\nCheck by hand:  manage-bde -status";

    match protection {
        Some(1) => ok("system drive is encrypted — the data folder resists an offline read"),
        Some(0) => warn(
            "system drive is NOT encrypted",
            format!(
                "{OFFLINE}\n\
                 Turn on BitLocker, or Device encryption on Windows Home:\n\
                 Settings > Privacy & security > Device encryption."
            ),
        ),
        // A locked volume. Rare on a running machine, and it is genuinely not an answer either
        // way, so it must not be reported as one.
        Some(_) => warn(
            "cannot tell whether the system drive is encrypted (volume reports 'unknown')",
            format!("{OFFLINE}{BY_HAND}"),
        ),
        // Elevation is what this needs, and `run` only asks when it has it — so reaching here
        // means the query itself failed, on a machine where it should have worked.
        None => warn(
            "couldn't read the system drive's encryption status",
            format!("{OFFLINE}{BY_HAND}"),
        ),
    }
}

/// Compare the build that is *installed* against the build running this check.
///
/// They are routinely different and nothing else on the machine says so. Copying a new binary onto
/// the PC is not installing it, so a parent who downloads an update and runs `doctor` from the
/// download directory gets a clean bill of health about a service still running the old code —
/// which is the report they will trust when deciding whether a fix is present.
///
/// `installed` is whether there is an install for a missing record to describe; on a machine with
/// no config, "no version record" would only repeat "not installed" one line further down.
///
/// The ordering rule ("0.10 is above 0.2") is [`crate::install::classify_install`]'s, reused rather
/// than restated so there is one definition and one set of tests for it.
fn version_check(stamped: &crate::install::Stamp, running: &str, installed: bool) -> Option<Check> {
    use crate::install::InstallKind;

    Some(match crate::install::classify_install(stamped, running) {
        InstallKind::Reinstall => ok(format!("installed version {running} matches this binary")),
        InstallKind::Upgrade { from } => warn(
            format!("this binary is {running} but the installed service is {from}"),
            "Copying the binary onto the machine does not update the service. Run\n\
                 `nestwatch install` from an elevated console to apply it.",
        ),
        InstallKind::Downgrade { from } => warn(
            format!("this binary is {running} — older than the installed service ({from})"),
            "You are probably running an old copy. Check which binary you launched\n\
                 before acting on anything else in this report.",
        ),
        InstallKind::Unknown => warn(
            "the installed-version record is unreadable",
            "Harmless on its own — re-running `nestwatch install` rewrites it.",
        ),
        InstallKind::Fresh if installed => warn(
            "no installed-version record",
            "Expected if this was installed by a build older than the record itself.\n\
                 Re-running `nestwatch install` writes one.",
        ),
        InstallKind::Fresh => return None,
    })
}

/// The Enforcement section for an installed config: what is set to be enforced, whether anything
/// can be seen running it, the earned-time line, and whether the child is warned first.
///
/// Pure, taking the probe scheduler's age as an argument, for the same reason [`clock_check`] is:
/// every line here is a reading of the config, and built inside `run` it could be tested only by
/// running the whole report against a real data folder (`O109`).
fn enforcement_checks(cfg: &Config, probe_age: Option<i64>) -> Vec<Check> {
    let mut checks = Vec::new();
    let curfew_on = cfg.curfew.enabled;
    let rules_on = cfg.rules.enabled;
    // `has_targets` alone, so the "configured but paused" branch below stays
    // reachable. Folding `enabled` in here — as the since-removed `any_configured`
    // did — made that branch dead and reported a fully configured, paused install as
    // "nothing is being enforced yet", advising the parent to add limits they already
    // had. `tick_mode` is the predicate that answers both questions at once, and the
    // branch below uses it where the *counting* claim has to be right.
    let configured = cfg.rules.has_targets();

    if !curfew_on && !configured {
        // Split on `tick_mode`, because "counting screen time" is true on one of these
        // two paths and not the other, and this line is the most-read statement the
        // product makes about it. A paused install with nothing configured counts
        // nothing — it used to be told, here, that it was counting.
        checks.push(match cfg.rules.tick_mode() {
            crate::rules::TickMode::Measure => warn(
                "nothing is being enforced yet",
                "Nestwatch is running and counting screen time, but no limits exist.\n\
                 Open the dashboard and set a daily limit, or turn on Curfew.",
            ),
            _ => warn(
                "nothing is being enforced, and nothing is being counted",
                "Screen-time rules are paused, so Nestwatch is not recording screen\n\
                 time either. Turn Enforcing back on in the dashboard to resume\n\
                 tracking, then set a daily limit or turn on Curfew.",
            ),
        });
    } else {
        if configured && rules_on {
            checks.push(ok(format!(
                "screen-time rules active (daily limit {} min, {} blocked app(s), \
                 {} per-app limit(s))",
                cfg.rules.daily_budget_mins,
                cfg.rules.blocklist.len(),
                cfg.rules.app_limits.len()
            )));
        } else if configured && !rules_on {
            checks.push(warn(
                "screen-time rules are configured but PAUSED",
                "Flip Enforcing back on in the dashboard when the break is over.",
            ));
        }
        if curfew_on {
            checks.push(ok("curfew is on"));
        } else {
            checks.push(warn(
                "curfew is off",
                "Set a bedtime window in the dashboard if you want one.",
            ));
        }
    }

    // Liveness, and why no reading stands behind it. The enforcers stamp an in-memory heartbeat,
    // and `doctor` is a process of its own in which none of them runs, so the reading here was
    // always empty: the "checked in" and "stopped" lines it once chose between could never print
    // (`O109`). The dashboard's Today card asks the running service.
    checks.push(warn(
        "no enforcement check-in seen from this process",
        "Expected when running `doctor` as a one-off — the live service keeps its\n\
         own heartbeat. Check the dashboard's Today card, which reads the running\n\
         service's value.",
    ));

    // The probe scheduler, asked separately — see `earned_time_check`.
    checks.extend(earned_time_check(&cfg.providers, probe_age));

    if configured && cfg.rules.warn_secs == 0 {
        checks.push(warn(
            "the child gets no warning before enforcement fires",
            "Set a warning of 30-60 seconds in the dashboard so a lock isn't a\n\
             surprise mid-sentence.",
        ));
    }
    checks
}

/// The probe scheduler's line, or `None` for a household with no probe on a switched-on
/// integration.
///
/// Separate from the enforcement check because it is not enforcement — nothing that check covers
/// stops when this loop dies, and `heartbeat::worst_age_secs` deliberately does not hear it, so the
/// dashboard's warning that enforcement has stopped is never about this loop. Asked only of a
/// household that named a probe, because the loop runs either way and has nothing to say to one
/// that has not asked it to do anything.
///
/// **What a stopped loop costs depends on whether a gate stands behind it.** Without one, only
/// earning stops and the day is the parent's own. With one the gate is lifted — a check that
/// cannot run is not taken as no practice (`probe::providers_not_checking`) — so the child has his
/// normal day without practising, and the sentence names the gates that are open. Where "stopped"
/// starts is [`crate::probe::scheduler_age_is_stale`], the bound the gate itself uses.
fn earned_time_check(
    providers: &std::collections::BTreeMap<String, config::Provider>,
    age: Option<i64>,
) -> Option<Check> {
    let probing: Vec<(&str, &config::Provider)> = providers
        .iter()
        .filter(|(_, p)| p.enabled && p.probe.is_some())
        .map(|(name, p)| (name.as_str(), p))
        .collect();
    if probing.is_empty() {
        return None;
    }
    let named = |gated_only: bool| {
        probing
            .iter()
            .filter(|(_, p)| !gated_only || p.gate.is_some())
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    Some(match age {
        Some(age) if !crate::probe::scheduler_age_is_stale(age) => ok(format!(
            "earned-time checks running ({}), last look {age}s ago",
            named(false)
        )),
        Some(age) => {
            let gated = named(true);
            let cost = if gated.is_empty() {
                "Limits are still being applied — this only stops time being EARNED,\n\
                 so the day stays at its base budget and the child hears nothing\n\
                 about practising."
                    .to_string()
            } else {
                format!(
                    "The practice gate on {gated} is LIFTED while this lasts: a check\n\
                     that cannot run is not taken as no practice, so the child has his\n\
                     normal limits without practising, and nothing is being earned."
                )
            };
            warn(
                format!("earned-time checks stopped {} min ago", age / 60),
                // `unlock` first: under the lock `sc stop` is refused even to an administrator.
                // The lock comes back by itself as the service starts again.
                format!(
                    "{cost} Restart the service:\n\
                     nestwatch unlock\n\
                     sc stop HostHealthService && sc start HostHealthService\n\
                     (the lock comes back by itself when it starts)"
                ),
            )
        }
        None => warn(
            format!("no earned-time check seen yet ({})", named(false)),
            "Expected when running `doctor` as a one-off — the live service keeps\n\
             its own. In the running service it means the loop has not reached its\n\
             first minute, or never will; the Integrations card says which.",
        ),
    })
}

/// The settings file's writer against the running build — see `config::WrittenBy`.
///
/// Only the two outcomes a parent can act on get a line. A file from a newer build means this is
/// a rollback: the settings that build added are kept by the capture map and applied by nothing,
/// which is exactly the silence `O98` filed. An unreadable mark is said as that, never as "newer".
fn written_by_check(status: crate::config::WrittenBy) -> Option<Check> {
    use crate::config::WrittenBy;
    Some(match status {
        WrittenBy::Unversioned | WrittenBy::ThisOrOlder => return None,
        WrittenBy::Newer(writer) => warn(
            format!(
                "config.json was last written by nestwatch {writer} — this is {}",
                crate::VERSION
            ),
            "This build is older than the file. Settings the newer build added are kept but not\n\
             applied here. Install that build again, or expect them to do nothing until you do.",
        ),
        WrittenBy::Unreadable(mark) => warn(
            format!("config.json carries an unreadable version mark ({mark})"),
            "Harmless on its own — the next time a setting is saved, this build rewrites it.",
        ),
    })
}

/// Run every check and print the report. Exits non-zero if anything is outright broken, so it's
/// usable from a script; warnings alone still exit 0.
pub fn run() -> Result<()> {
    let mut report = Report::default();
    let paths = config::data_paths();

    // The data dir is locked to SYSTEM + Administrators, so without elevation `Config::load` and
    // every `Path::exists()` on a file inside it fail with access-denied — which is
    // indistinguishable from "absent" unless we check first. Reporting "not installed" for a
    // perfectly healthy install would be bad enough; the fix it printed was "run install", which
    // regenerates the certificate and invalidates every paired device. So: establish elevation
    // up front and downgrade anything we simply cannot see to a warning.
    let elevated = crate::install::is_elevated();

    // --- Configuration -----------------------------------------------------
    let config = Config::load().ok();
    let port = config
        .as_ref()
        .map(|c| c.port)
        .unwrap_or(config::DEFAULT_PORT);
    {
        let checks = report.section("Configuration");
        match &config {
            Some(_) => checks.push(ok(format!(
                "config.json readable, port {port} ({})",
                paths.dir.display()
            ))),
            None if !elevated => checks.push(warn(
                "can't read the settings from here (not an elevated console)",
                "This is expected — the data folder is locked to Administrators. Re-run from\n\
                 an elevated console for the full report. Nothing below that depends on\n\
                 reading it could be checked.",
            )),
            None if paths.config.exists() => checks.push(fail(
                format!("config.json at {} is unreadable", paths.config.display()),
                "It may be corrupt. Re-run `nestwatch install` from an elevated console —\n\
                 note this regenerates the certificate, so paired devices will warn once more.",
            )),
            None => checks.push(fail("not installed — no config found", RUN_INSTALL)),
        }

        // Only meaningful where the record could actually be read: the data dir is locked to
        // Administrators, so an unelevated run cannot tell "no record" from "cannot see it".
        if (elevated || config.is_some())
            && let Some(check) = version_check(
                &crate::install::read_stamp(),
                crate::VERSION,
                config.is_some(),
            )
        {
            checks.push(check);
        }
        // The file's own writer, beside the install record: the record says what was installed,
        // this says who last wrote the settings — the two differ after a rollback.
        if let Some(check) = config
            .as_ref()
            .and_then(|c| written_by_check(c.written_by_status()))
        {
            checks.push(check);
        }
    }

    // --- Network -----------------------------------------------------------
    {
        let hosts = crate::cert::reachable_hosts();
        // --- Trusted clock -----------------------------------------------------
        {
            let checks = report.section("Trusted clock");
            checks.push(clock_check(
                config.as_ref().and_then(|c| c.tz_zone.as_deref()),
                crate::clock::current_zone_identity().as_deref(),
                config.as_ref().is_some_and(|c| c.tz_offset_mins.is_some()),
            ));
        }

        let checks = report.section("Network");
        match hosts.first() {
            Some(ip) => checks.push(ok(format!("reachable at https://{ip}:{port}"))),
            None => checks.push(warn(
                "couldn't detect a LAN address — this PC looks offline",
                "Connect it to the home Wi-Fi, then run this again.",
            )),
        }
        // Is anything actually listening? A TCP connect proves the service bound the port,
        // without needing an HTTP client or trusting the self-signed cert.
        let local = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        match TcpStream::connect_timeout(&local, PROBE_TIMEOUT) {
            Ok(_) => checks.push(ok(format!("something is listening on port {port}"))),
            Err(e) => checks.push(fail(
                format!("nothing is listening on port {port} ({e})"),
                "The service isn't running or failed to start. Check the newest\n\
                 service.<date>.log in the data folder (readable as Administrator).",
            )),
        }
        // Only meaningful once devices have actually signed in, and silent otherwise — a fresh
        // install has nothing to look at, and saying "looks fine" about an empty log would be a
        // reassurance with no evidence under it.
        let signins = crate::audit::AuditLog::new(paths.dir.join("audit.jsonl")).recent(200, 0);
        if let Some((ip, devices)) = masquerading_router(&signins) {
            checks.push(warn(
                format!(
                    "{devices} different devices have signed in from one address ({ip}) — \
                     something between them and this PC is rewriting the source"
                ),
                "Expected if you reach the dashboard through a VPN whose router masquerades\n\
                 the traffic. It has two costs worth knowing about: the access log records\n\
                 that one address instead of the device, so it can no longer tell your\n\
                 devices apart, and the per-address rate limit is shared, so one busy client\n\
                 slows the others. If your router can route the tunnel rather than masquerade\n\
                 it, prefer that. See docs/REMOTE-ACCESS.md.",
            ));
        }
        platform_network_checks(port, checks);
    }

    // --- Certificate -------------------------------------------------------
    {
        let checks = report.section("Certificate");
        if !elevated && !paths.cert.exists() {
            // Same access-denied-looks-like-missing trap as the config above.
            checks.push(warn(
                "can't inspect the certificate from here (not an elevated console)",
                "Re-run from an elevated console to check its expiry and fingerprint.",
            ));
        } else if !paths.cert.exists() {
            checks.push(fail("no TLS certificate", RUN_INSTALL));
        } else {
            match crate::cert::days_until_expiry(&paths.cert) {
                Some(0) => checks.push(fail(
                    "the certificate has expired",
                    "Run `nestwatch install` to issue a fresh one (the fingerprint changes,\n\
                     so you'll accept the browser warning once more).",
                )),
                Some(d) if crate::cert::renewal_due(d) => checks.push(warn(
                    format!("expires in about {d} days"),
                    "Run `nestwatch install` to refresh it before it lapses.",
                )),
                Some(d) => checks.push(ok(format!("valid for about {d} more days"))),
                None => checks.push(warn(
                    "couldn't read the certificate's age",
                    "Run this from an elevated console — the data folder is locked to\n\
                     SYSTEM and Administrators.",
                )),
            }
            // The first and last groups are what a parent can realistically eyeball; comparing
            // all 32 is known not to work in practice.
            match crate::cert::read_fingerprint(&paths.cert) {
                Ok(fp) => {
                    let groups: Vec<&str> = fp.split(':').collect();
                    match (
                        groups.get(..4),
                        groups.get(groups.len().saturating_sub(4)..),
                    ) {
                        (Some(head), Some(tail)) if groups.len() == 32 => {
                            checks.push(ok(format!(
                                "fingerprint starts {} and ends {}",
                                head.join(":"),
                                tail.join(":")
                            )));
                        }
                        // Don't silently emit nothing — an unreadable fingerprint is a finding.
                        _ => checks.push(warn(
                            "the certificate's fingerprint looks malformed",
                            "Re-run `nestwatch install` from an elevated console to reissue it.",
                        )),
                    }
                }
                Err(e) => checks.push(warn(
                    format!("couldn't read the certificate's fingerprint ({e})"),
                    "Re-run `nestwatch install` from an elevated console to reissue it.",
                )),
            }
        }
    }

    // --- Enforcement -------------------------------------------------------
    {
        let checks = report.section("Enforcement");
        match &config {
            None => checks.push(warn(
                "can't tell — no config",
                "Install first, then run this again.",
            )),
            Some(cfg) => checks.extend(enforcement_checks(
                cfg,
                crate::heartbeat::age_secs(crate::heartbeat::Enforcer::Probe),
            )),
        }
    }

    // --- Platform (Windows service, ACLs, accounts) ------------------------
    platform_checks(&mut report);

    print!("{}", report.render());
    let (_, fails) = report.counts();
    if fails > 0 {
        std::process::exit(1);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Windows-specific checks
// ---------------------------------------------------------------------------

/// The network category of every adapter, one entry each.
///
/// Shared with the installer, which needs the same answer for the same reason and must not reach
/// a different one — the same rule already applied to `firewall_rule_is_subnet_scoped`.
///
/// One line PER ADAPTER on purpose. Hyper-V, WSL, VirtualBox and VPN adapters routinely report
/// Public, so a substring test over the joined output cried wolf about a perfectly good Wi-Fi
/// connection. Empty means the query failed, which is not the same as "Public" and must not be
/// reported as it.
#[cfg(windows)]
pub(crate) fn network_profiles() -> Vec<String> {
    std::process::Command::new(crate::syspath::powershell())
        .args([
            "-NoProfile",
            "-Command",
            "Get-NetConnectionProfile | Select-Object -ExpandProperty NetworkCategory",
        ])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The command that switches every Public adapter to Private.
///
/// One copy, because this string is both **run** — by [`crate::preflight::apply`], when a parent
/// accepts the offered fix — and **printed** as advice, here and in pre-flight's finding. It had
/// become three copies, and this release showed exactly how they rot: doctor's advice gained the
/// command because pre-flight's already had it, updating two of the three. The third would then
/// quietly tell a parent to run something other than what `install --fix` does.
///
/// One line on purpose. Split across two with a trailing `|`, a parent who copies only the first
/// line leaves PowerShell sitting at a continuation prompt with nothing to say why.
#[cfg(windows)]
pub(crate) const MAKE_PRIVATE_PS: &str = "Get-NetConnectionProfile | Where-Object {$_.NetworkCategory -eq 'Public'} | \
     Set-NetConnectionProfile -NetworkCategory Private";

/// Whether every adapter Windows reported sits on a Public profile.
///
/// Takes the profiles instead of reading them, so a caller holding them already does not spawn a
/// second PowerShell. Owning the predicate here is the point: an empty list means the query
/// failed, which is *not* the same as Public, and that rule was previously re-derived at each of
/// the three call sites — one of which relied on an earlier branch to be correct at all.
#[cfg(windows)]
pub(crate) fn all_public(profiles: &[String]) -> bool {
    !profiles.is_empty() && profiles.iter().all(|p| p == "Public")
}

#[cfg(windows)]
fn platform_network_checks(port: u16, checks: &mut Vec<Check>) {
    // Remote administration, if it was ever turned on, and specifically whether it was left in
    // the dangerous shape. Port 5985 is WinRM's plaintext listener: on a workgroup network that
    // means NTLM over HTTP, whose exchange can be captured and cracked offline by anyone on the
    // LAN -- which here is the person being managed. Probed rather than parsed, because
    // `winrm enumerate` output and firewall rule names are both localised.
    //
    // Windows-only, and here rather than in the cross-platform body of `run` for that reason: on
    // a Linux or macOS dev box those ports mean nothing, and anything bound to 5986 would fail a
    // check whose remedy is a Windows command.
    if listening(5985) {
        checks.push(fail(
            "remote management is listening WITHOUT encryption (port 5985)",
            "Anyone on this network can capture the sign-in exchange and crack it\n\
             offline -- including the person using this PC.\n\
             Turn it off:            nestwatch remote-setup --off\n\
             Or set it up properly:  nestwatch remote-setup",
        ));
    }
    // HTTPS remoting is a deliberate choice, not a fault -- but it is an administrative way in,
    // and leaving it on between updates is the common mistake. Report it so it cannot be
    // forgotten about.
    if listening(5986) {
        checks.push(warn(
            "remote management is enabled (HTTPS, port 5986)",
            "Fine while you need it. Turn it off when you are done, so it is not a\n\
             permanent way in:  nestwatch remote-setup --off",
        ));
    }

    // The firewall rule is scoped to private+domain profiles; on a "Public" network it simply
    // never matches, which presents as "I can't connect from my phone" with no other symptom.
    // The per-adapter reading lives in `network_profiles`, shared with the installer's pre-flight.
    let profiles = network_profiles();

    if profiles.is_empty() {
        checks.push(warn(
            "couldn't read the network profile",
            "Check it by hand: Settings > Network & internet > (your Wi-Fi) > it must be\n\
             set to Private, or the firewall rule never matches.",
        ));
    } else if all_public(&profiles) {
        checks.push(warn(
            "this PC's network is set to Public",
            format!(
                "The firewall rule only applies on Private/Domain networks, so other devices\n\
                 can't reach the dashboard. Fix it from an elevated PowerShell:\n\
                 {MAKE_PRIVATE_PS}\n\
                 Or: Settings > Network & internet > (your Wi-Fi) > Network profile type."
            ),
        ));
    } else {
        checks.push(ok(format!(
            "network profile: {} ({} adapter(s))",
            profiles.join(", "),
            profiles.len()
        )));
    }

    // Shared with the installer's own read-back, so the two can't disagree about the rule's
    // name or what "correctly scoped" means.
    if crate::install::firewall_rule_is_subnet_scoped() {
        checks.push(ok(format!(
            "firewall rule '{}' present, scoped to the local subnet",
            crate::install::FIREWALL_RULE
        )));
    } else {
        checks.push(warn(
            format!(
                "the firewall rule '{}' is missing or not subnet-scoped",
                crate::install::FIREWALL_RULE
            ),
            format!(
                "Re-run `nestwatch install --port {port}` from an elevated console.\n\
                 (The app-layer LAN check still blocks off-network clients either way.)"
            ),
        ));
    }
}

#[cfg(not(windows))]
fn platform_network_checks(_port: u16, _checks: &mut Vec<Check>) {}

#[cfg(windows)]
fn platform_checks(report: &mut Report) {
    use std::ffi::OsStr;
    use std::process::Command;

    use windows_service::service::{ServiceAccess, ServiceState};
    use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

    use crate::service::SERVICE_NAME;

    // Whether this machine can capture at all, before anything about the service. A parent whose
    // screenshots never work is looking for exactly this line, and it is the one fact here that no
    // amount of reinstalling changes.
    report
        .section("Screen capture")
        .push(capture_check(crate::preflight::os_build()));

    {
        let checks = report.section("Service");
        let status = ServiceManager::local_computer(None::<&OsStr>, ServiceManagerAccess::CONNECT)
            .and_then(|m| m.open_service(SERVICE_NAME, ServiceAccess::QUERY_STATUS))
            .and_then(|s| s.query_status());
        let installed = status.is_ok();
        match status {
            Ok(s) if s.current_state == ServiceState::Running => {
                checks.push(ok(format!("{SERVICE_NAME} is running")));
            }
            Ok(s) => checks.push(fail(
                format!(
                    "{SERVICE_NAME} is not running (state: {:?})",
                    s.current_state
                ),
                format!(
                    "Start it with `sc start {SERVICE_NAME}` from an elevated console, then\n\
                     check the newest service.<date>.log if it stops again."
                ),
            )),
            Err(_) => checks.push(fail(
                format!("{SERVICE_NAME} is not installed"),
                RUN_INSTALL,
            )),
        }
        // Only for a service that is there: an absent one has no lock, and "not installed" above
        // already says what to do.
        if installed {
            checks.push(lock_check(
                crate::svclock::read_dacl(SERVICE_NAME).map_err(|e| format!("{e:#}")),
            ));
        }
    }

    {
        let checks = report.section("Accounts");
        // Who can get round the lock. A child who is a local administrator is the case the lock
        // was built for, so being listed is no longer a failure — but an administrator who looks
        // up how can still lift it, and the parent should know which accounts those are.
        // Query by SID, not by the name "Administrators" — that name is localized
        // ("Administratoren", "Beheerders", …), so `net localgroup Administrators` fails outright
        // on a non-English Windows. `net`'s non-zero exit was also never checked, so the failure
        // fell into the success branch and printed an empty list under scary wording. The rest of
        // this file already uses well-known SIDs for exactly this reason.
        match Command::new(crate::syspath::powershell())
            .args([
                "-NoProfile",
                "-Command",
                "Get-LocalGroupMember -SID S-1-5-32-544 | Select-Object -ExpandProperty Name",
            ])
            .output()
        {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let admins: Vec<String> = text
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect();
                // Informational, not a warning: a healthy install would otherwise never be able
                // to print "All good." on Windows, which trains the parent to skim past warnings —
                // including the Public-network one that actually matters.
                checks.push(ok(format!(
                    "local administrators: {} (an administrator can still look up how to stop \
                     the service; see the README's Tamper-resistance section)",
                    admins.join(", ")
                )));
            }
            _ => checks.push(warn(
                "couldn't list local administrators",
                "Check by hand:\n\
                 Get-LocalGroupMember -SID S-1-5-32-544",
            )),
        }
    }

    // Only when elevated. The MicrosoftVolumeEncryption namespace is administrator-only, so an
    // unelevated run would report "couldn't read" every single time — a warning that is wrong
    // whenever it appears is one a parent learns to skip, which is the mistake `clock_check`
    // records having already made once on dev hosts. `run` has already said the report is partial.
    if crate::install::is_elevated() {
        // `Where-Object` rather than a WQL `-Filter`, to keep the drive letter out of a quoted
        // query string: `$env:SystemDrive` is `C:` on most machines and is not always C.
        //
        // `Select-Object -ExpandProperty` on a numeric property, matching `network_profiles` — the
        // value crosses this boundary as a number precisely so no localised word has to.
        let status = std::process::Command::new(crate::syspath::powershell())
            .args([
                "-NoProfile",
                "-Command",
                "Get-CimInstance -Namespace root/CIMV2/Security/MicrosoftVolumeEncryption \
                 -ClassName Win32_EncryptableVolume | Where-Object DriveLetter -eq \
                 $env:SystemDrive | Select-Object -ExpandProperty ProtectionStatus",
            ])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| {
                String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .parse::<u8>()
                    .ok()
            });

        report.section("Disk").push(disk_encryption_check(status));
    }
}

#[cfg(not(windows))]
fn platform_checks(report: &mut Report) {
    let checks = report.section("Platform");
    checks.push(ok(
        "running on a non-Windows host (dev mode) — no service, ACL or firewall checks",
    ));
}

#[cfg(test)]
mod tests {

    /// The router-masquerade signal, including the shapes it must stay quiet about.
    ///
    /// A parent-facing warning is only worth having if it does not fire on ordinary use, so the
    /// negative cases carry as much weight here as the positive one.
    mod masquerade {
        use super::super::masquerading_router;
        use serde_json::json;

        fn signin(ip: &str, agent: &str) -> serde_json::Value {
            json!({ "event": "auth_success", "src_ip": ip, "user_agent": agent })
        }

        #[test]
        fn many_devices_behind_one_address_is_reported() {
            let rows = vec![
                signin("192.168.1.1", "Mozilla/5.0 (iPhone)"),
                signin("192.168.1.1", "Mozilla/5.0 (Android)"),
                signin("192.168.1.1", "Mozilla/5.0 (Macintosh)"),
            ];
            assert_eq!(
                masquerading_router(&rows),
                Some(("192.168.1.1".to_owned(), 3)),
                "three different devices cannot honestly share one LAN address"
            );
        }

        #[test]
        fn a_normal_household_is_silent() {
            // Each device on its own LAN address: the ordinary case, and the one that decides
            // whether this check is usable at all.
            let rows = vec![
                signin("192.168.1.20", "Mozilla/5.0 (iPhone)"),
                signin("192.168.1.21", "Mozilla/5.0 (Android)"),
                signin("192.168.1.22", "Mozilla/5.0 (Macintosh)"),
            ];
            assert_eq!(masquerading_router(&rows), None);
        }

        #[test]
        fn two_browsers_on_one_pc_is_not_a_router() {
            // The false positive a threshold of two would have produced. Someone using Chrome and
            // Safari on the same machine is ordinary, and a diagnostic that fires on it gets
            // ignored — which costs more than the check is worth.
            let rows = vec![
                signin("192.168.1.20", "Mozilla/5.0 (Macintosh) Chrome"),
                signin("192.168.1.20", "Mozilla/5.0 (Macintosh) Safari"),
            ];
            assert_eq!(masquerading_router(&rows), None);
        }

        #[test]
        fn repeat_signins_from_one_device_do_not_accumulate() {
            // Counting *rows* rather than distinct agents would make every returning device look
            // like a new one, and the warning would fire on the healthiest install in the house.
            let rows = vec![
                signin("192.168.1.20", "Mozilla/5.0 (iPhone)"),
                signin("192.168.1.20", "Mozilla/5.0 (iPhone)"),
                signin("192.168.1.20", "Mozilla/5.0 (iPhone)"),
                signin("192.168.1.20", "Mozilla/5.0 (iPhone)"),
            ];
            assert_eq!(masquerading_router(&rows), None);
        }

        #[test]
        fn an_empty_log_says_nothing_rather_than_says_fine() {
            assert_eq!(masquerading_router(&[]), None);
        }

        /// Only sign-ins count, even when another event carries the same two fields.
        ///
        /// **This test was rewritten because a mutation survived it.** The first version used
        /// `paired` rows, which carry a source address but no user agent — so deleting the event
        /// filter entirely changed nothing and the test still passed. It was asserting the field
        /// check, under a name that claimed to assert the event filter.
        ///
        /// Today `auth_success` is the only audited event carrying a user agent, so the filter is
        /// redundant *at this moment*. It guards a change that is likely rather than exotic:
        /// adding a user agent to `auth_failure` is obvious forensics, and the moment someone does,
        /// failed guesses would start counting as devices and this warning would fire on an install
        /// under attack rather than one behind a NAT. The rows below are that future, written now.
        #[test]
        fn only_successful_sign_ins_count_as_devices() {
            let rows = vec![
                json!({ "event": "auth_failure", "src_ip": "192.168.1.1",
                        "user_agent": "Mozilla/5.0 (iPhone)" }),
                json!({ "event": "auth_failure", "src_ip": "192.168.1.1",
                        "user_agent": "Mozilla/5.0 (Android)" }),
                json!({ "event": "auth_failure", "src_ip": "192.168.1.1",
                        "user_agent": "Mozilla/5.0 (Macintosh)" }),
                json!({ "event": "paired", "src_ip": "192.168.1.1" }),
            ];
            assert_eq!(
                masquerading_router(&rows),
                None,
                "three failed guesses from one address are an attack, not three devices behind a \
                 router — reporting them as a NAT problem would send a parent to their router \
                 settings while somebody guesses passwords"
            );
        }
    }

    /// Every branch a parent can land on, because this section is read rather than run.
    ///
    /// The `Fail` case is the one that earns the section: a changed zone means the service is
    /// deliberately ignoring the OS clock, which is correct and is not a state to leave running
    /// unseen.
    mod clock {
        use super::super::{Level, clock_check};

        const HOME: &str = "W. Europe Standard Time";

        #[test]
        fn a_matching_zone_is_reported_ok_and_names_it() {
            let c = clock_check(Some(HOME), Some(HOME), true);
            assert_eq!(c.level, Level::Ok);
            assert!(c.text.contains(HOME), "name the zone: {}", c.text);
        }

        #[test]
        fn a_changed_zone_fails_and_says_which_way_it_moved() {
            let c = clock_check(Some(HOME), Some("UTC"), true);
            assert_eq!(
                c.level,
                Level::Fail,
                "a zone change is the exact thing the anchor exists to catch"
            );
            assert!(
                c.text.contains(HOME) && c.text.contains("UTC"),
                "{}",
                c.text
            );
            let fix = c.fix.unwrap_or_default();
            assert!(
                fix.contains("Re-anchor") || fix.contains("re-anchor"),
                "the fix must name the action that resolves it: {fix}"
            );
        }

        #[test]
        fn an_install_predating_the_zone_check_is_warned_not_failed() {
            let c = clock_check(None, Some(HOME), true);
            assert_eq!(c.level, Level::Warn);
            assert!(
                c.fix.unwrap_or_default().contains("two hours"),
                "say what the weaker check actually costs"
            );
        }

        /// The other half of the arm above, and the reason it was split. When the machine cannot
        /// report a zone, "nothing recorded" carries no information about the install's age — so
        /// the report must not name a cause it has not checked, nor prescribe a re-install that
        /// cannot record what cannot be read. This fires on every `doctor` run off Windows.
        #[test]
        fn an_unreadable_zone_is_not_reported_as_an_aged_install() {
            let c = clock_check(None, None, true);
            assert_eq!(c.level, Level::Warn);
            let fix = c.fix.unwrap_or_default();
            assert!(
                !c.text.contains("no time zone recorded") && !fix.contains("predates"),
                "must not blame the install's age when the zone is simply unreadable: {} / {fix}",
                c.text
            );
            assert!(
                !fix.contains("Re-run `nestwatch install`"),
                "re-installing cannot record a zone this platform never reports: {fix}"
            );
        }

        #[test]
        fn no_anchor_at_all_is_warned_with_what_it_leaves_open() {
            let c = clock_check(None, None, false);
            assert_eq!(c.level, Level::Warn);
            assert!(c.text.contains("NOT anchored"), "{}", c.text);
        }

        /// A dev build, or a Windows call that failed. Not an error either way -- the service
        /// falls back to the check it always used.
        #[test]
        fn an_unreadable_current_zone_never_fails() {
            for anchored in [true, false] {
                let c = clock_check(Some(HOME), None, anchored);
                assert_ne!(
                    c.level,
                    Level::Fail,
                    "not being able to read the zone is not a fault (anchored={anchored})"
                );
            }
        }

        /// No offset means no anchor: the service runs on plain local time whatever zone the file
        /// names (`clock::now`). Install and re-anchor always write the two together, so only a
        /// hand-edited file holds a zone alone, and every arm it reached called that anchored, one
        /// of them a zone change "using the recorded zone" (`O109`).
        #[test]
        fn a_zone_without_an_offset_is_not_anchored() {
            for current in [Some(HOME), Some("UTC"), None] {
                let c = clock_check(Some(HOME), current, false);
                assert_eq!(c.level, Level::Warn, "current={current:?}");
                assert!(
                    c.text.contains("NOT anchored"),
                    "current={current:?}: {}",
                    c.text
                );
            }
        }

        /// An install older than both records, on a machine that can read its zone, is not
        /// anchored at all, rather than anchored "by offset only" with no offset to anchor by.
        #[test]
        fn an_install_with_neither_record_is_not_anchored() {
            let c = clock_check(None, Some(HOME), false);
            assert!(c.text.contains("NOT anchored"), "{}", c.text);
        }

        /// An anchored install whose zone the platform cannot read now is fine, and says which zone
        /// it holds: the offset check it falls back to is the one it always used.
        #[test]
        fn an_anchored_zone_the_platform_cannot_read_is_fine() {
            let c = clock_check(Some(HOME), None, true);
            assert_eq!(c.level, Level::Ok);
            assert!(c.text.contains(HOME), "{}", c.text);
        }
    }

    use super::*;

    /// The service lock, three ways: on, off (with how to put it back), and unreadable (with the
    /// error, and the usual reason — a console that is not elevated).
    #[test]
    fn the_lock_check_says_locked_unlocked_or_unreadable() {
        use crate::protection::{LOCKED_DACL, UNLOCKED_DACL};
        let locked = lock_check(Ok(LOCKED_DACL.into()));
        assert_eq!(locked.level, Level::Ok, "{}", locked.text);
        assert!(locked.text.contains("is locked"), "{}", locked.text);
        let open = lock_check(Ok(UNLOCKED_DACL.into()));
        assert_eq!(open.level, Level::Warn, "{}", open.text);
        assert!(open.fix.as_deref().unwrap().contains("nestwatch install"));
        let unread = lock_check(Err("Access is denied. (os error 5)".into()));
        assert_eq!(unread.level, Level::Warn);
        assert!(unread.text.contains("Access is denied"), "{}", unread.text);
        assert!(unread.fix.as_deref().unwrap().contains("elevated"));
    }

    /// `doctor` is where the README sends a parent when something looks wrong, so a green report on
    /// a build that can never capture sends them hunting in the wrong place. `install` mentions it
    /// once, in a console they scroll past; this is the surface they come back to.
    #[test]
    fn doctor_reports_a_windows_build_too_old_to_capture() {
        let c = capture_check(17_763);
        assert_eq!(
            c.level,
            Level::Warn,
            "a caution, not a failure: every other half of the product works on this build"
        );
        assert!(
            c.text.contains("1903"),
            "name the version a parent can check with winver: {}",
            c.text
        );
        assert!(
            c.fix.is_some(),
            "a warn without a fix is just bad news; say what to do"
        );
    }

    /// A supported build must say so, rather than say nothing.
    ///
    /// `doctor` is a checklist, and a section that is simply absent reads exactly like a check that
    /// never ran — which is the distinction this whole product is built on keeping (`measured` on
    /// `DayRow`, `focus_missing`, `Stamp::Missing` vs `Stamp::Corrupt`). A parent whose screenshots
    /// fail on a modern machine needs to see that this was checked and was not the cause.
    #[test]
    fn a_supported_build_is_reported_as_checked_not_as_silence() {
        let c = capture_check(19_045);
        assert_eq!(c.level, Level::Ok);
        assert!(
            c.text.contains("19045"),
            "name the build, so a parent reporting a problem can quote it: {}",
            c.text
        );
    }

    /// An unreadable build is the third state and must not be rendered as either of the other two.
    ///
    /// `capture_build_ok(0)` is `true`, so this does **not** warn — matching `install`, which
    /// deliberately does not block on a syscall that misbehaved. But claiming the build "supports
    /// screen capture" would report an unmeasured thing as measured, which is the exact error the
    /// `Option`s and `measured` flags elsewhere exist to prevent.
    #[test]
    fn an_unreadable_build_says_so_rather_than_claiming_support() {
        let c = capture_check(0);
        assert_eq!(
            c.level,
            Level::Ok,
            "must not alarm: install does not either"
        );
        let s = c.text.to_lowercase();
        assert!(
            s.contains("could not") || s.contains("unknown") || s.contains("unreadable"),
            "say the number could not be read rather than asserting support: {}",
            c.text
        );
        assert!(
            !s.contains("supports screen capture"),
            "an unmeasured build must not be reported as a measured pass: {}",
            c.text
        );
    }

    /// The call site, not the decision — `doctor_reports_a_windows_build_too_old_to_capture` proves
    /// `capture_check` is right, and would stay green if nothing ever called it.
    ///
    /// A source scan because the property is the *existence of a call*, inside a `#[cfg(windows)]`
    /// function this machine cannot execute. `capture_check` keeps its own tests, so deleting the
    /// call would not even raise dead code. This is the same shape as
    /// `rules::tests::standing_down_closes_an_open_session`. Scanners like this are a smell and
    /// their number should not grow — but no unit test can watch a call site inside code this
    /// machine cannot compile.
    #[test]
    fn the_capture_check_reaches_the_report() {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/doctor.rs"),
        )
        .expect("reading src/doctor.rs")
        .replace("\r\n", "\n");
        let windows_checks = src
            .split_once("#[cfg(windows)]\nfn platform_checks(")
            .expect("the Windows platform_checks must exist")
            .1;
        let body = windows_checks
            .split_once("\n#[cfg(not(windows))]")
            .expect("platform_checks must end")
            .0;
        assert!(
            body.contains("capture_check(crate::preflight::os_build())"),
            "doctor must ask whether this machine can capture; without this call the check is \
             dead code and a pre-1903 machine reads as entirely healthy"
        );
        assert!(
            body.contains("checks.push(lock_check("),
            "doctor must report the service lock; without this call `lock_check` is dead code and \
             a lifted lock reads as entirely healthy"
        );
    }

    /// An encrypted system drive is the one state that needs no explanation, so it gets none —
    /// and it must be `Ok`, or a healthy Windows install can never print "All good."
    #[test]
    fn an_encrypted_system_drive_is_reported_as_fine() {
        let c = disk_encryption_check(Some(1));
        assert_eq!(c.level, Level::Ok);
    }

    /// The case the check exists for. The wording has to name what an unencrypted disk actually
    /// costs, because "not encrypted" alone reads as generic security advice on a tool whose whole
    /// pitch is that nothing leaves the house.
    #[test]
    fn an_unencrypted_system_drive_warns_and_names_the_key_that_is_exposed() {
        let c = disk_encryption_check(Some(0));
        assert_eq!(c.level, Level::Warn);
        let fix = c.fix.as_deref().unwrap_or_default();
        assert!(
            fix.contains("private key") && fix.contains("fingerprint"),
            "the fix must say that the TLS key travels with the disk and that the fingerprint a \
             parent verified would still match a copy — that is the loss, not the password hash; \
             got:\n{fix}"
        );
        // "Windows Home", not "Device encryption": the phrase appears twice, once as guidance and
        // once inside the Settings path, so asserting the bare feature name passed even with the
        // guidance deleted. Found by mutating it and watching this test stay green.
        assert!(
            fix.contains("Windows Home"),
            "Windows Home has no BitLocker entry, so naming only BitLocker sends half of all \
             parents looking for a setting they do not have; got:\n{fix}"
        );
    }

    /// Two different unknowns, and neither may be reported as the good answer.
    ///
    /// `Some(2)` is a locked volume; `None` is a query that failed. Both used to be easy to
    /// collapse into "off", which would tell a parent with a perfectly encrypted disk to go and
    /// encrypt it — the false alarm that gets a check deleted.
    #[test]
    fn a_status_that_cannot_be_read_is_never_reported_as_either_answer() {
        for reading in [Some(2), None] {
            let c = disk_encryption_check(reading);
            assert_eq!(c.level, Level::Warn, "reading {reading:?}");
            assert!(
                !c.text.contains("NOT encrypted"),
                "an unreadable status must not be stated as an unencrypted one: {}",
                c.text
            );
            assert!(
                c.fix.as_deref().unwrap_or_default().contains("manage-bde"),
                "a check that cannot answer must hand over the command that can: reading {reading:?}"
            );
        }
    }

    #[test]
    fn the_report_header_names_the_build() {
        let out = Report::default().render();
        assert!(
            out.contains(crate::VERSION),
            "doctor's output must name the build it came from; got:\n{out}"
        );
    }

    /// The case this check exists for: a newer binary sitting beside an older installed service.
    /// Reporting that as healthy is how someone concludes a fix is present when it is not.
    #[test]
    fn a_newer_binary_beside_an_older_service_is_a_warning_that_says_to_install() {
        let c = version_check(
            &crate::install::Stamp::Version("0.2.3".into()),
            "0.10.0",
            true,
        )
        .expect("must report something");
        assert_eq!(c.level, Level::Warn);
        assert!(
            c.text.contains("0.10.0") && c.text.contains("0.2.3"),
            "both versions must appear so it is obvious which is which: {}",
            c.text
        );
        assert!(
            c.fix.as_deref().is_some_and(|f| f.contains("install")),
            "the fix has to name the step that was missed: {:?}",
            c.fix
        );
    }

    #[test]
    fn a_matching_version_is_reported_as_healthy() {
        let c = version_check(
            &crate::install::Stamp::Version("0.2.3".into()),
            "0.2.3",
            true,
        )
        .expect("must report something");
        assert_eq!(c.level, Level::Ok);
    }

    /// Running an old copy makes every other line in the report describe something else. Say so
    /// before the reader acts on the rest of it.
    #[test]
    fn an_older_binary_than_the_installed_service_is_flagged() {
        let c = version_check(
            &crate::install::Stamp::Version("0.3.0".into()),
            "0.2.3",
            true,
        )
        .expect("must report something");
        assert_eq!(c.level, Level::Warn);
        assert!(c.text.contains("older"), "got: {}", c.text);
    }

    /// An unreadable record must not read as "no record" — same distinction `classify_install`
    /// draws, and it has to survive the trip to the report.
    ///
    /// Both routes to `Unknown` are checked: a record that would not parse at all (`Corrupt`) and
    /// one that parsed but holds something this build cannot order.
    #[test]
    fn an_unreadable_record_is_reported_rather_than_passed_over() {
        for stamp in [
            crate::install::Stamp::Corrupt,
            crate::install::Stamp::Version("garbage".into()),
        ] {
            let c = version_check(&stamp, "0.2.3", true).expect("must report something");
            assert_eq!(c.level, Level::Warn);
            assert!(c.text.contains("unreadable"), "got: {}", c.text);

            // The regression this guards. `read_stamp` used to return the placeholder string
            // "(unreadable)" in the version field, which this line then wrapped in parentheses of
            // its own — rendering "the installed-version record is unreadable ((unreadable))". The
            // earlier version of this test asserted only `contains("unreadable")`, so it passed
            // while the output was malformed. Assert the shape, not just the keyword.
            assert!(
                !c.text.contains("(("),
                "doubled parentheses in the report: {}",
                c.text
            );
            assert!(
                !c.text.contains("unreadable ("),
                "a placeholder is being printed where a version belongs: {}",
                c.text
            );
        }
    }

    /// On a machine with nothing installed this would only repeat the "not installed" failure
    /// printed a line above it.
    #[test]
    fn a_machine_with_no_install_gets_no_version_line() {
        assert!(version_check(&crate::install::Stamp::Missing, "0.2.3", false).is_none());
    }

    #[test]
    fn an_install_predating_the_record_is_mentioned_once() {
        let c = version_check(&crate::install::Stamp::Missing, "0.2.3", true)
            .expect("must report something");
        assert_eq!(c.level, Level::Warn);
    }

    #[test]
    fn render_groups_checks_and_counts_them() {
        let mut r = Report::default();
        let s = r.section("Network");
        s.push(ok("reachable"));
        s.push(warn("network is Public", "set it to Private"));
        let s2 = r.section("Service");
        s2.push(fail("not running", "start it"));

        assert_eq!(r.counts(), (1, 1));
        let out = r.render();
        assert!(out.contains("  Network"));
        assert!(out.contains("[ok]   reachable"));
        assert!(out.contains("[warn] network is Public"));
        assert!(out.contains("set it to Private"), "fixes must be shown");
        assert!(out.contains("1 problem(s), 1 warning(s)"));
    }

    #[test]
    fn a_clean_report_says_so() {
        let mut r = Report::default();
        r.section("Network").push(ok("fine"));
        assert_eq!(r.counts(), (0, 0));
        assert!(r.render().contains("All good."));
    }

    #[test]
    fn multi_line_fixes_stay_indented() {
        let mut r = Report::default();
        r.section("X").push(warn("problem", "line one\nline two"));
        let out = r.render();
        assert!(out.contains("           line one"));
        assert!(out.contains("           line two"));
    }

    /// A settings file last written by a newer build is the one case worth a line: the parent
    /// has just run an older build — a rollback, a USB stick, an old install directory — and it
    /// would otherwise rewrite the household's settings and say nothing (`O98`).
    #[test]
    fn a_settings_file_from_a_newer_build_is_warned_about_and_nothing_else_is() {
        use crate::config::WrittenBy;
        assert!(written_by_check(WrittenBy::Unversioned).is_none());
        assert!(written_by_check(WrittenBy::ThisOrOlder).is_none());
        let newer = written_by_check(WrittenBy::Newer("999.0.0".into())).expect("a warning");
        assert_eq!(newer.level, Level::Warn);
        assert!(
            newer.text.contains("999.0.0") && newer.text.contains(crate::VERSION),
            "both versions must appear so it is obvious which is which: {}",
            newer.text
        );
        assert!(
            newer.fix.as_deref().is_some_and(|f| f.contains("kept")),
            "the fix must say the newer settings are kept, not lost: {:?}",
            newer.fix
        );
        let garbage = written_by_check(WrittenBy::Unreadable("sixty".into())).expect("a warning");
        assert_eq!(garbage.level, Level::Warn);
        assert!(
            garbage.text.contains("unreadable") && !garbage.text.contains("newer"),
            "an unreadable mark must not be reported as the future: {}",
            garbage.text
        );
    }

    /// The earned-time check: which households it speaks to, where "stopped" starts, and what it
    /// says a stopped check costs. Five mutants of it survived the backlog sweep while it lived
    /// inline in `run`, which no test reaches.
    mod earned_time {
        use super::super::{Level, earned_time_check};
        use crate::config::{Gate, Probe, Provider};
        use crate::probe::SCHEDULER_STALE_SECS;
        use std::collections::BTreeMap;

        fn provider(enabled: bool, probed: bool, gated: bool) -> Provider {
            Provider {
                enabled,
                minutes: 30,
                daily_cap_mins: None,
                tiers: Vec::new(),
                probe: probed.then(|| Probe {
                    exe: "studygo-probe.exe".into(),
                    every_mins: 15,
                    first_check_after_mins: 0,
                }),
                remind_every_check: false,
                gate: gated.then_some(Gate {
                    allowance_mins: 35,
                    questions: 15,
                    minutes_practised: 30,
                }),
            }
        }

        fn only(name: &str, provider: Provider) -> BTreeMap<String, Provider> {
            BTreeMap::from([(name.to_string(), provider)])
        }

        /// Asked only of a probe that can run: the loop runs either way, and has nothing to say
        /// to a household that has not asked it to do anything.
        #[test]
        fn it_speaks_only_for_a_probe_on_a_switched_on_integration() {
            let fresh = Some(5);
            assert!(earned_time_check(&BTreeMap::new(), fresh).is_none());
            assert!(
                earned_time_check(&only("chores", provider(true, false, false)), fresh).is_none(),
                "an integration that only pushes has no loop here to report on"
            );
            assert!(
                earned_time_check(&only("studygo", provider(false, true, false)), fresh).is_none(),
                "a switched-off probe is never run, so its loop has nothing to say"
            );
            let running = earned_time_check(&only("studygo", provider(true, true, false)), fresh)
                .expect("a probe that runs is reported");
            assert_eq!(running.level, Level::Ok);
            assert!(running.text.contains("studygo"), "{}", running.text);
        }

        /// The bound is the gate's own: three missed ticks is still running, a second past is
        /// stopped, and never is its own case.
        #[test]
        fn it_calls_the_loop_stopped_exactly_where_the_gate_lifts() {
            let probing = only("studygo", provider(true, true, false));
            let level = |age| earned_time_check(&probing, age).expect("reported").level;
            assert_eq!(level(Some(SCHEDULER_STALE_SECS)), Level::Ok);
            assert_eq!(level(Some(SCHEDULER_STALE_SECS + 1)), Level::Warn);
            let never = earned_time_check(&probing, None).expect("reported");
            assert_eq!(never.level, Level::Warn);
            assert!(
                never.text.contains("no earned-time check seen yet"),
                "{}",
                never.text
            );
        }

        /// A stopped check lifts a gate, so the sentence must not say the day is unchanged.
        ///
        /// It said *this only stops time being EARNED* whatever was configured. Without a gate
        /// that is true. With one it leaves out what is happening: a check that cannot run lifts
        /// the gate, so the child has his normal day without practising — which is what the
        /// dashboard's card already says.
        #[test]
        fn a_stopped_check_names_the_gates_it_has_lifted() {
            let stopped = Some(SCHEDULER_STALE_SECS + 60);

            let plain = earned_time_check(&only("chores", provider(true, true, false)), stopped)
                .expect("reported");
            let fix = plain.fix.expect("a stopped loop says what to do");
            assert!(fix.contains("only stops time being EARNED"), "{fix}");
            assert!(
                fix.contains("nestwatch unlock"),
                "under the lock `sc stop` is refused, so the advice must lift it first: {fix}"
            );
            assert!(!fix.contains("gate"), "{fix}");

            let mut both = only("chores", provider(true, true, false));
            both.insert("studygo".into(), provider(true, true, true));
            let gated = earned_time_check(&both, stopped).expect("reported");
            let fix = gated.fix.expect("a stopped loop says what to do");
            assert!(fix.contains("gate on studygo is LIFTED"), "{fix}");
            assert!(
                !fix.contains("chores"),
                "only the gated integration has a gate to lift: {fix}"
            );
            assert!(
                !fix.contains("only stops time being EARNED"),
                "and with a gate open, earning is not the only thing that stopped: {fix}"
            );
            assert!(
                fix.contains("sc start"),
                "and it still says how to restart: {fix}"
            );
        }
    }

    /// The Enforcement section, which no test reached while it was built inside `run`: whether
    /// rules, curfew and the warning are reported as set is a reading of the config alone, and
    /// nine mutants of it survived the backlog sweep (`O109`).
    mod enforcement {
        use super::super::{Check, Level, enforcement_checks};
        use crate::config::Config;

        fn config(curfew: bool, rules_on: bool, limit_mins: u32, warn_secs: u32) -> Config {
            let mut cfg = Config::default();
            cfg.curfew.enabled = curfew;
            cfg.rules.enabled = rules_on;
            cfg.rules.daily_budget_mins = limit_mins;
            cfg.rules.warn_secs = warn_secs;
            cfg
        }

        fn has(checks: &[Check], text: &str) -> bool {
            checks.iter().any(|c| c.text.contains(text))
        }

        /// With nothing set, the line says so, and whether time is still being counted: rules
        /// switched on count with no limit to apply, and paused rules count nothing.
        #[test]
        fn nothing_set_says_so_and_whether_anything_is_counted() {
            let counting = enforcement_checks(&config(false, true, 0, 60), None);
            assert!(has(&counting, "nothing is being enforced yet"));
            assert!(!has(&counting, "nothing is being counted"));

            let paused = enforcement_checks(&config(false, false, 0, 60), None);
            assert!(has(
                &paused,
                "nothing is being enforced, and nothing is being counted"
            ));

            // Said on every run, because `doctor` never shares a process with the enforcers.
            let live = paused
                .iter()
                .find(|c| c.text == "no enforcement check-in seen from this process")
                .expect("the liveness line");
            assert_eq!(live.level, Level::Warn);
        }

        /// A daily limit is reported as active, or as paused, and never as nothing set.
        #[test]
        fn a_set_limit_is_reported_active_or_paused() {
            let active = enforcement_checks(&config(false, true, 120, 60), None);
            assert!(has(
                &active,
                "screen-time rules active (daily limit 120 min, 0 blocked app(s), 0 per-app \
                 limit(s))"
            ));
            assert!(has(&active, "curfew is off"));
            assert!(!has(&active, "nothing is being enforced"));
            assert!(!has(&active, "PAUSED"));

            let paused = enforcement_checks(&config(false, false, 120, 60), None);
            assert!(has(&paused, "screen-time rules are configured but PAUSED"));
            assert!(!has(&paused, "screen-time rules active"));
        }

        /// A curfew alone is enforcement too, and pausing rules that set nothing pauses nothing.
        #[test]
        fn a_curfew_alone_is_reported_without_a_rules_line() {
            for rules_on in [true, false] {
                let checks = enforcement_checks(&config(true, rules_on, 0, 60), None);
                assert!(has(&checks, "curfew is on"), "rules_on={rules_on}");
                assert!(
                    !has(&checks, "nothing is being enforced"),
                    "rules_on={rules_on}"
                );
                assert!(!has(&checks, "screen-time rules"), "rules_on={rules_on}");
            }
        }

        /// No warning before a lock is worth a line only where a limit could fire one, and only
        /// at no warning at all.
        #[test]
        fn no_warning_is_flagged_only_where_a_limit_would_fire() {
            const LINE: &str = "the child gets no warning before enforcement fires";
            assert!(has(
                &enforcement_checks(&config(false, true, 120, 0), None),
                LINE
            ));
            assert!(!has(
                &enforcement_checks(&config(false, true, 120, 30), None),
                LINE
            ));
            assert!(!has(
                &enforcement_checks(&config(true, true, 0, 0), None),
                LINE
            ));
        }
    }
}
