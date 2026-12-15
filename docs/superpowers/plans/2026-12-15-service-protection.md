# Service Protection Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A child who is a Windows administrator can no longer close the tool the ordinary ways.
Services → Stop, `uninstall` and `install` are refused without the parent's password. The parent
always has two independent ways back: a one-time recovery code, and `install --forgot-password`.

**Architecture:**
- **Pure decisions** live in a new cross-platform module, `src/protection.rs`, unit tested on
  every host:
  - the gate;
  - the recovery code;
  - the lock's permission strings and the check that the lock is intact.
- **Windows API calls** live in a new Windows-only module, `src/svclock.rs`, excluded from mutation
  testing like `src/service.rs`.
- **`src/install.rs`** wires both into `install`, `uninstall` and a new `unlock`, keeping its
  Windows-only functions to plain calls, with no new operators.
- **The service** re-applies its own lock once at start.

**Tech Stack:**
- Rust 2024 crates already in use: `windows` 0.62.2, `windows-service` 0.8.1, `argon2`,
  `getrandom`, `rpassword`.
- The Alpine.js dashboard, `assets/app.js`.
- Node's test runner for `web/test`.
- cargo-mutants 27.1.0.

**Spec:** `docs/superpowers/specs/2026-12-14-service-watchdog-design.md` (approved 2026-12-15).
Read Parts 0–6 before starting. The guard service under *Later* is **not** part of this plan.

## Global Constraints

**Repository practice**
- Git writes need the owner's go-ahead in that turn. A *Commit* step runs only when the owner has
  said to commit; otherwise skip it and carry on, leaving the change in the working tree.
- Stage files by name, never `git add -A`. The tree also holds four unrelated uncommitted files
  (`assets/app.js`, `src/screentime.rs`, `tests/screentime_period.rs`, `web/test/app.test.js`)
  from earlier work: never stage hunks that are not this task's.
- No `Co-Authored-By` trailer.
- Never pipe a gate's output (`cargo test | tail` reports `tail`'s exit code). Redirect to a file,
  print `$?`, then read the file.
- Never `git checkout` a file to undo an experiment; copy it aside first and copy it back.
- **cargo-mutants commands.**
  - The `--list` form builds nothing.
  - A real run must be isolated: `CARGO_TARGET_DIR=<scratch dir> cargo mutants -j 1 …`. Every
    build here shares one target dir.

**Names, values and copy**
- Service name: `HostHealthService` (`crate::service::SERVICE_NAME`).
- The installed binary: `host-health.exe`.
- The lock is **allow-only**: no deny entries, ever. Administrators keep *start* and *write DAC*.
- **Locked permission list:**
  `D:(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)(A;;CCLCSWRPLOCRRCWD;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)`
- **Unlocked (Windows' default for a new service):**
  `D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)`
- **Forbidden to anyone but SYSTEM:** `DC` (change config), `WP` (stop), `DT` (pause/continue),
  `SD` (delete), `WO` (write owner), and any generic right.
- **Environment variables:**
  - `NESTWATCH_CURRENT_PASSWORD`: the current password **or** recovery code.
  - `NESTWATCH_PASSWORD`: unchanged; the password to **set**.
- **Prompt:** `Current dashboard password (or recovery code): `. At most 3 attempts.
- **Refusal copy:** `Forgot it? Type your recovery code at this prompt instead, or run
  `nestwatch install --forgot-password` to set a new password (this signs every device out).`
- **`unlock` copy:** `Unlocked. You can now stop or change HostHealthService. The lock comes back
  by itself the next time the service starts, or when you run install.`
- **Recovery code:**
  - Made with `token::random(16)`: Crockford base32, 80 bits.
  - Shown as `XXXX-XXXX-XXXX-XXXX` on a line that starts `  Recovery code: `.
  - Stored as `auth::hash_password(code)` in the file `recovery.hash` in the data dir.
  - **Never stored in `config.json`.**
- **Five new audit tags,** all classified `false` in `tests/audit_partition.rs`:
  - `maintenance_refused`
  - `recovery_code_used`
  - `password_reset`
  - `protection_unlocked`
  - `lock_restored`
- **Audit call sites** are spelled `audit.record(` or `state.audit.record(`.
- **Dashboard markup** expressions use no `?.`, `??`, template literals or spread
  (`tests/markup_csp.rs`). New strings go in `en`, `nl` and `tr`.

**Code placement**
- New Windows-only code goes in `src/svclock.rs`.
- Edits inside the existing Windows-only functions of mixed files (`deploy`, `remove_service` and
  `check_existing_service`; `doctor::platform_checks`) are **calls only**: no new `!`, `==`, `&&`,
  `||` or `|`. Every mutant there survives on Linux and would need a baseline line.

## Review Focus

1. **An upgrade over a locked service.**
   - The risk: `deploy` opens the service with stop and change-config rights *before* anything
     else, and that open is refused once locked. `deploy` would then treat an upgrade as a fresh
     install and fail with error 1073.
   - Expected: the lock is lifted with a write-DAC-only handle before that open.
   - Pinned by: the on-PC check in Task 10's §H16 (item 4). No test can reach it off Windows.
2. **A scripted or remote run with no terminal and no `NESTWATCH_CURRENT_PASSWORD`.**
   - The risk: `rpassword` reads the terminal device, not stdin, so it can block where a test
     expects a refusal.
   - Expected: refuse at once, naming the variable.
   - Pinned by: Task 3, `without_a_terminal_or_the_variable_the_gate_refuses_instead_of_waiting`.
3. **A recovery code typed sloppily** (lower case, spaces, `O` for `0`, `I` or `L` for `1`).
   - Expected: it still matches.
   - Pinned by: Task 2, `a_code_typed_with_look_alikes_and_dashes_still_matches`.
4. **Someone adds an entry giving another group the right to stop.**
   - Example: Everyone, which an administrator's token also holds.
   - Expected: the lock is reported as lifted.
   - Pinned by: Task 2, `another_group_granted_stop_is_not_locked`.
5. **A used recovery code must stay used,** even though the running service rewrites
   `config.json` from memory.
   - Expected: the old code is refused on every later run.
   - Pinned by: Task 4, `a_fresh_install_prints_a_recovery_code_that_works_once` and
     `uninstall_accepts_the_recovery_code_and_issues_a_new_one`.

---

### Task 1: The per-push mutation check tolerates known survivors

**Files:**
- Modify: `.github/workflows/ci.yml`, the step *Test the mutants the diff introduces* (about lines
  281–297) and the comment above it.
- Modify: `docs/OPEN-FINDINGS.md`, removing O111 (*"A change inside a Windows-only function can
  never pass the per-push mutation check"*, line 513).

**Interfaces:** none.

- [ ] **Step 1: Change the step's exit handling.**
  - Keep the `timeout` wrapper and the `124` branch as they are.
  - Then:
    - exit `0`, `2` or `3` → run the comparison below;
    - any other status → `exit "$status"`. These mean nothing was tested; the reasons are in
      `mutants-weekly.yml`'s comment above *Test shard*.
  - The comparison is the body of `mutants-weekly.yml`'s *Survivors not already in the baseline*
    step, verbatim: `sed` strips line and column, then `sort`, `comm -23`, and fail on non-empty
    `new.txt`.
  - Rewrite the job comment: name O111's cause in plain words, and say that a gap whose name the
    baseline already lists passes here, but the weekly run still counts every survivor.

- [ ] **Step 2: Verify the comparison against hand-made results.** In the scratch dir, create
  `mutants.out/missed.txt` holding the single line
  `src/install.rs:900:9: replace deploy -> Result<()> with Ok(())` and an empty
  `mutants.out/timeout.txt`. Run the step's comparison block from the repo root with
  `MUT=<that dir>` substituted for `mutants.out`.
  Expected: exit 0, printing `1 survivor(s) … all already in the baseline` (that name is baseline
  line 122). Then add the line `src/install.rs:1:1: replace unlock -> Result<()> with Ok(())`.
  Expected: exit 1, naming that line.

- [ ] **Step 3: Remove O111 from `docs/OPEN-FINDINGS.md`.**
  - End the cut at the next heading of any level.
  - `git diff` must show exactly one removed heading.
  - Search the repo for other mentions: `grep -rn O111 --include=*.md --include=*.rs .`. Reword or
    remove each one, because the finding no longer exists.

- [ ] **Step 4: Run the documentation guards.**
  Run: `cargo test --test doc_claims > "$SCRATCH/t1.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t1.log"`
  Expected: `exit 0`.

- [ ] **Step 5: Commit** (only with the owner's go-ahead).
  `git add .github/workflows/ci.yml docs/OPEN-FINDINGS.md`
  `git commit -m "Let the per-push mutation check pass survivors the baseline already lists"`

---

### Task 2: `src/protection.rs`, the pure decisions

**Files:**
- Create: `src/protection.rs` (with its `#[cfg(test)] mod tests`).
- Modify: `src/lib.rs`, adding `pub mod protection;` in alphabetical order.

**Interfaces:**
- **Consumes:**
  - `crate::token::random(len: usize) -> String` and `crate::token::normalize(&str) -> String`;
  - `crate::auth::verify_password(password: &str, phc_hash: &str) -> bool`;
  - `crate::config::write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()>`.
- **Produces:**
  - Constants: `pub const LOCKED_DACL: &str`, `pub const UNLOCKED_DACL: &str` (Global
    Constraints), and `pub const RECOVERY_FILE: &str = "recovery.hash";`.
  - `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Matched { Password, RecoveryCode }`.
  - `pub fn gate_applies(password_hash: Option<&str>, forgot_password: bool) -> bool`.
  - `pub fn check_secret(supplied: &str, password_hash: &str, recovery_hash: Option<&str>) -> Option<Matched>`.
  - `pub fn new_recovery_code() -> String`: 16 characters, ungrouped.
  - `pub fn format_code(code: &str) -> String`: `XXXX-XXXX-XXXX-XXXX`.
  - `pub fn normalise_code(input: &str) -> String`.
  - `pub fn needs_new_code(existing: Option<&str>, matched: Option<Matched>, forgot_password: bool) -> bool`.
  - `pub fn lock_intact(dacl: &str) -> bool`.
  - `pub fn read_recovery_hash(dir: &Path) -> Option<String>`.
  - `pub fn write_recovery_hash(dir: &Path, phc: &str) -> std::io::Result<()>`.

- [ ] **Step 1: Write the failing tests** in `src/protection.rs`'s test module:

```rust
fn swap(dacl: &str, from: &str, to: &str) -> String {
    assert!(dacl.contains(from), "the fixture must contain {from}");
    dacl.replacen(from, to, 1)
}
const BA_LOCKED: &str = "(A;;CCLCSWRPLOCRRCWD;;;BA)";

#[test] fn windows_default_dacl_is_not_locked() { assert!(!lock_intact(UNLOCKED_DACL)); }
#[test] fn the_locked_dacl_is_locked() { assert!(lock_intact(LOCKED_DACL)); }
#[test] fn ace_order_does_not_matter() {
    let aces: Vec<&str> = LOCKED_DACL[2..].split_inclusive(')').collect();
    let reversed = format!("D:{}", aces.iter().rev().copied().collect::<String>());
    assert!(lock_intact(&reversed));
}
#[test] fn each_forbidden_right_given_back_to_admins_lifts_the_lock() {
    for right in ["DC", "WP", "DT", "SD", "WO", "GA"] {
        let loosened = swap(LOCKED_DACL, BA_LOCKED, &format!("(A;;CCLCSWRPLOCRRCWD{right};;;BA)"));
        assert!(!lock_intact(&loosened), "{right} must count as lifting the lock");
    }
}
#[test] fn another_group_granted_stop_is_not_locked() {
    assert!(!lock_intact(&format!("{LOCKED_DACL}(A;;WP;;;WD)")));
}
#[test] fn a_deny_entry_is_not_our_lock() {
    assert!(!lock_intact(&format!("{LOCKED_DACL}(D;;WP;;;IU)")));
}
#[test] fn system_must_keep_read_and_write_dac() {
    for without in ["(A;;CCDCLCSWRPWPDTLOCRWD;;;SY)", "(A;;CCDCLCSWRPWPDTLOCRRC;;;SY)"] {
        let weak = swap(LOCKED_DACL, "(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)", without);
        assert!(!lock_intact(&weak), "{without}");
    }
}
#[test] fn hex_rights_are_read_like_letters() {
    assert!(lock_intact(&swap(LOCKED_DACL, BA_LOCKED, "(A;;0x6019d;;;BA)")));
    assert!(!lock_intact(&swap(LOCKED_DACL, BA_LOCKED, "(A;;0x601bd;;;BA)")), "0x20 is stop");
}
#[test] fn a_sacl_after_the_dacl_is_ignored() {
    assert!(lock_intact(&format!("{LOCKED_DACL}S:(AU;FA;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;WD)")));
}
#[test] fn the_system_sid_spelled_out_counts_as_system() {
    assert!(lock_intact(&LOCKED_DACL.replace(";;;SY)", ";;;S-1-5-18)")));
}
#[test] fn an_empty_or_garbled_dacl_is_not_locked() {
    for s in ["", "D:", "garbage", "D:(A;;ZZ;;;BA)"] { assert!(!lock_intact(s), "{s:?}"); }
}

#[test] fn the_gate_applies_only_to_a_saved_password_and_not_to_forgot_password() {
    assert!(gate_applies(Some("$argon2id$x"), false));
    assert!(!gate_applies(Some("$argon2id$x"), true));
    assert!(!gate_applies(Some(""), false));
    assert!(!gate_applies(None, false));
}
#[test] fn the_password_and_the_code_each_pass_and_anything_else_does_not() {
    let pw = crate::auth::hash_password("kw7pxq2mzv").unwrap();
    let code = crate::auth::hash_password("7KQ2M9XD4TRWH3PB").unwrap();
    assert_eq!(check_secret("kw7pxq2mzv", &pw, Some(&code)), Some(Matched::Password));
    assert_eq!(check_secret("7KQ2M9XD4TRWH3PB", &pw, Some(&code)), Some(Matched::RecoveryCode));
    assert_eq!(check_secret("wrong-password", &pw, Some(&code)), None);
    assert_eq!(check_secret("7KQ2M9XD4TRWH3PB", &pw, None), None, "no code issued yet");
}
#[test] fn a_code_typed_with_look_alikes_and_dashes_still_matches() {
    assert_eq!(normalise_code("7kq2-m9xd 4trw-h3pb"), "7KQ2M9XD4TRWH3PB");
    assert_eq!(normalise_code("o-i-L"), "011");
    let code = crate::auth::hash_password("70112222333344445").unwrap();
    let pw = crate::auth::hash_password("kw7pxq2mzv").unwrap();
    assert_eq!(check_secret("7oIL-2222-3333-4444-5", &pw, Some(&code)), Some(Matched::RecoveryCode));
}
#[test] fn a_new_code_is_sixteen_characters_of_the_shared_alphabet_and_never_repeats() {
    let (a, b) = (new_recovery_code(), new_recovery_code());
    assert_eq!(a.len(), 16);
    assert!(a.bytes().all(|c| crate::token::ALPHABET.contains(&c)), "{a}");
    assert_ne!(a, b);
}
#[test] fn a_code_is_shown_in_four_groups() {
    assert_eq!(format_code("ABCDEFGHJKMNPQRS"), "ABCD-EFGH-JKMN-PQRS");
}
#[test] fn a_new_code_is_issued_exactly_when_none_exists_one_was_used_or_the_password_was_reset() {
    assert!(needs_new_code(None, None, false));
    assert!(!needs_new_code(Some("h"), None, false));
    assert!(!needs_new_code(Some("h"), Some(Matched::Password), false));
    assert!(needs_new_code(Some("h"), Some(Matched::RecoveryCode), false));
    assert!(needs_new_code(Some("h"), None, true));
}
#[test] fn the_recovery_hash_round_trips_and_an_empty_file_is_none() {
    let dir = crate::testutil::ScratchDir::new("recovery");
    assert_eq!(read_recovery_hash(dir.path()), None);
    write_recovery_hash(dir.path(), "$argon2id$abc").unwrap();
    assert_eq!(read_recovery_hash(dir.path()).as_deref(), Some("$argon2id$abc"));
    std::fs::write(dir.join(RECOVERY_FILE), "  \n").unwrap();
    assert_eq!(read_recovery_hash(dir.path()), None);
}
```

  `crate::testutil::ScratchDir` exists for library tests, so check it offers `path()` and
  `join()`. If a name differs, use its own.

- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test --lib protection:: > "$SCRATCH/t2.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t2.log"`
  Expected: a compile failure naming the missing items.

- [ ] **Step 3: Implement `src/protection.rs`.**
  - **Module docs:** a short paragraph saying what this module decides and that it never touches
    Windows. Point at the spec.
  - **`check_secret`:** try `auth::verify_password(supplied, password_hash)` first. Then, if
    `recovery_hash` is `Some`, try `auth::verify_password(&normalise_code(supplied), h)`.
  - **`normalise_code`:** `token::normalize`, then map `O`→`0`, and `I` or `L`→`1`.
  - **`new_recovery_code`:** `token::random(16)`.
  - **`read_recovery_hash`:** read `dir.join(RECOVERY_FILE)`, trim, and return `None` when
    missing or empty.
  - **`write_recovery_hash`:** `config::write_atomic`.
  - **`lock_intact` algorithm** (not determined by the tests alone):
    1. Take the text after `D:`, up to `S:` or the end. Skip any flag letters before the first
       `(`. No `D:` at all → `false`.
    2. Split into parenthesised entries. Each has six `;`-separated fields: type, flags, rights,
       object, inherited object, SID. An entry that does not have six fields → `false`.
    3. Rights are either hex (`0x…`) or a run of two-letter codes. Use these bits: `CC` 0x1,
       `DC` 0x2, `LC` 0x4, `SW` 0x8, `RP` 0x10, `WP` 0x20, `DT` 0x40, `LO` 0x80, `CR` 0x100,
       `SD` 0x10000, `RC` 0x20000, `WD` 0x40000, `WO` 0x80000. `GA`, `GR`, `GW` and `GX` count as
       forbidden. Any other code → `false`.
    4. `false` if any entry's type is not `A`.
    5. `false` if any entry for a SID other than `SY` / `S-1-5-18` holds any of `DC` | `WP` |
       `DT` | `SD` | `WO` (0xA0062) or a generic right.
    6. `true` only if some `SY` entry holds both `RC` and `WD`.

- [ ] **Step 4: Run them to see them pass,** plus the module's neighbours.
  Run: `cargo test --lib protection:: token:: > "$SCRATCH/t2.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t2.log"`
  Expected: `exit 0`; every test above passes.

- [ ] **Step 5: Check this task's mutants are caught.**
  Run: `CARGO_TARGET_DIR="$SCRATCH/mut-target" cargo mutants -j 1 --file src/protection.rs -- --lib protection:: > "$SCRATCH/t2-mut.log" 2>&1; echo "exit $?"; tail -15 "$SCRATCH/t2-mut.log"`
  The words after `--` go to `cargo test`, so each mutant runs only this module's tests: minutes,
  not the hours the whole suite would take.
  Expected: `exit 0`, with no missed mutants. A missed one means a test is missing: add it, and
  first ask whether any input tells the two versions apart.

- [ ] **Step 6: Commit** (only with the owner's go-ahead).
  `git add src/protection.rs src/lib.rs`
  `git commit -m "Add the protection module: the gate, the recovery code and the lock check"`

---

### Task 3: The password gate on `install` and `uninstall`

**Files:**
- Modify: `src/install.rs`:
  - `install()`: right after the `existing` match, about line 89, before `crate::preflight::gather`;
  - `uninstall()`: right after `ensure_elevated`, before `crate::pairing::clear`;
  - new private functions beside `prompt_with`.
- Modify: `.cargo/mutants.toml`, adding `"replace prompt_for_current_secret -> "` to `exclude_re`.
- Modify: `tests/cli.rs`, inside `mod off_windows`.
- Modify: `tests/audit_partition.rs`: `CLASSIFIED` goes from 40 to 42 entries.

**Interfaces:**
- **Consumes:** Task 2's `gate_applies`, `check_secret`, `Matched` and `read_recovery_hash`;
  `crate::audit::AuditLog`.
- **Produces** (private to `install.rs`; Tasks 4 and 6 call them):
  - `const CURRENT_PASSWORD_VAR: &str = "NESTWATCH_CURRENT_PASSWORD";`
  - `const CURRENT_PROMPT: &str = "Current dashboard password (or recovery code): ";`
  - `const WAYS_BACK: &str`: the refusal copy from Global Constraints.
  - `fn audit_log() -> crate::audit::AuditLog`: `AuditLog::new(config::data_paths().dir.join("audit.jsonl"))`.
  - `fn ask_current_with(ask: impl FnMut(&str) -> std::io::Result<String>, check: impl Fn(&str) -> Option<Matched>) -> Option<Matched>`.
  - `fn prompt_for_current_secret(check: impl Fn(&str) -> Option<Matched>) -> Option<Matched>`.
  - `fn require_current_secret(command: &str, password_hash: &str, recovery_hash: Option<&str>, audit: &AuditLog) -> Result<Matched>`.
  - `fn gate_for(command: &str, audit: &AuditLog) -> Result<Option<Matched>>`, for `uninstall`
    and `unlock`. It loads `Config` and the recovery hash. With no readable config holding a
    password, it prints `No settings with a password were found, so none is asked.` and returns
    `Ok(None)`.

- [ ] **Step 1: Write the failing unit tests** in `src/install.rs`'s test module:

```rust
#[test]
fn the_current_secret_is_asked_at_most_three_times() {
    let mut asked = Vec::new();
    let got = ask_current_with(|p| { asked.push(p.to_string()); Ok("nope".into()) }, |_| None);
    assert_eq!(got, None);
    assert_eq!(asked, vec![CURRENT_PROMPT; 3]);
}
#[test]
fn a_right_answer_on_the_third_try_still_passes() {
    let mut n = 0;
    let got = ask_current_with(
        |_| { n += 1; Ok(if n == 3 { "right".into() } else { "nope".into() }) },
        |s| (s == "right").then_some(Matched::Password),
    );
    assert_eq!((got, n), (Some(Matched::Password), 3));
}
#[test]
fn a_terminal_that_fails_to_read_is_a_refusal_not_a_retry() {
    let mut n = 0;
    let got = ask_current_with(|_| { n += 1; Err(std::io::ErrorKind::UnexpectedEof.into()) }, |_| None);
    assert_eq!((got, n), (None, 1));
}
```

- [ ] **Step 2: Write the failing CLI tests** in `tests/cli.rs`:
  - In `command()`: add `.env_remove("NESTWATCH_CURRENT_PASSWORD")`, so a developer's shell cannot
    leak one in.
  - In the `install()` helper: add `.env("NESTWATCH_CURRENT_PASSWORD", PASSWORD)`, so existing
    reinstall tests keep passing.
  - Add two helpers:
    - `fn gated(data: &Path, args: &[&str], current: Option<&str>) -> Ran`: `command()` plus the
      `install()` helper's `HOSTNAME` / `COMPUTERNAME` / `NESTWATCH_PASSWORD` settings, and
      `NESTWATCH_CURRENT_PASSWORD` set to `current`, or removed when `None`;
    - `fn audit_events(data: &Path) -> Vec<serde_json::Value>`: every parseable line of
      `data/audit.jsonl`.
  - Change `uninstall_keeps_the_settings_unless_purged` to run both uninstalls through
    `gated(…, Some(PASSWORD))`.

```rust
#[test]
fn a_reinstall_with_the_wrong_current_password_changes_nothing() {
    let scratch = ScratchDir::new("cli-gate-install");
    let data = scratch.join("data");
    assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
    let before = std::fs::read(data.join("config.json")).unwrap();
    let ran = gated(&data, &["install"], Some("not-the-password-9"));
    assert_ne!(ran.code, Some(0), "{}", ran.out());
    assert!(ran.stderr.contains("recovery code") && ran.stderr.contains("--forgot-password"), "{}", ran.stderr);
    assert_eq!(std::fs::read(data.join("config.json")).unwrap(), before);
    assert!(audit_events(&data).iter().any(|e| e["event"] == "maintenance_refused" && e["command"] == "install"));
}
#[test]
fn uninstall_with_the_wrong_current_password_removes_nothing() {
    let scratch = ScratchDir::new("cli-gate-uninstall");
    let data = scratch.join("data");
    assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
    let ran = gated(&data, &["uninstall"], Some("not-the-password-9"));
    assert_ne!(ran.code, Some(0));
    assert!(data.join("installed.json").exists(), "the install record must survive a refusal");
    assert!(audit_events(&data).iter().any(|e| e["event"] == "maintenance_refused" && e["command"] == "uninstall"));
}
#[test]
fn without_a_terminal_or_the_variable_the_gate_refuses_instead_of_waiting() {
    let scratch = ScratchDir::new("cli-gate-headless");
    let data = scratch.join("data");
    assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
    let ran = gated(&data, &["uninstall"], None); // stdin is null; `finish` fails the test after 60 s
    assert_ne!(ran.code, Some(0));
    assert!(ran.stderr.contains("NESTWATCH_CURRENT_PASSWORD"), "{}", ran.stderr);
}
```

- [ ] **Step 3: Run them to see them fail.**
  Run: `cargo test --lib install:: > "$SCRATCH/t3a.log" 2>&1; echo "exit $?"; cargo test --test cli > "$SCRATCH/t3b.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t3b.log"`
  Expected: the unit tests fail to compile (missing items), and the three new CLI tests fail.

- [ ] **Step 4: Implement.**
  - **`ask_current_with`:** loops up to 3 times. An `Err` from `ask` returns `None` at once.
    Between failures, while tries remain, it prints `That is neither the password nor the
    recovery code.`.
  - **`prompt_for_current_secret`:** `ask_current_with(|p| rpassword::prompt_password(p), check)`.
  - **`require_current_secret`:**
    1. A non-empty `CURRENT_PASSWORD_VAR` is checked once.
    2. Otherwise, if `!std::io::stdin().is_terminal()`, nothing is asked. The refusal gains the
       line `No terminal to ask on: set NESTWATCH_CURRENT_PASSWORD to your current dashboard
       password or recovery code, and run it again.`
    3. Otherwise it prompts.
    - **On `None`:** `audit.record("maintenance_refused", json!({ "command": command }))`, then
      `bail!("`{command}` needs your current dashboard password.\n{WAYS_BACK}")`, plus the
      no-terminal line where it applies.
    - **On `Some(Matched::RecoveryCode)`:** `audit.record("recovery_code_used", json!({ "command": command }))`.
  - **In `install()`:**
    ```rust
    let audit = audit_log();
    let existing_hash = existing.as_ref().map(|c| c.password_hash.as_str());
    let existing_recovery = protection::read_recovery_hash(&config::data_paths().dir);
    let matched = if protection::gate_applies(existing_hash, false) {
        Some(require_current_secret("install", existing_hash.unwrap_or_default(), existing_recovery.as_deref(), &audit)?)
    } else { None };
    ```
    Task 4 uses `matched` and `existing_recovery`; prefix them with `_` until then.
  - **In `uninstall()`:** `let audit = audit_log(); gate_for("uninstall", &audit)?;`.
  - **`tests/audit_partition.rs`:** add `("\"maintenance_refused\"", false)` and
    `("\"recovery_code_used\"", false)`, with a one-line reason each: *"needs a local
    administrator at a console; not reachable from the LAN"*.
  - **`.cargo/mutants.toml`:** add the `exclude_re` line, with a comment matching
    `prompt_for_password`'s.

- [ ] **Step 5: Run them to see them pass,** with the neighbouring guards.
  Run: `cargo test --lib install:: > "$SCRATCH/t3a.log" 2>&1; echo "exit $?"; cargo test --test cli --test audit_partition --test mutants_config > "$SCRATCH/t3b.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t3b.log"`
  Expected: `exit 0` twice.

- [ ] **Step 6: Commit** (only with the owner's go-ahead).
  `git add src/install.rs .cargo/mutants.toml tests/cli.rs tests/audit_partition.rs`
  `git commit -m "Ask for the current password before install or uninstall changes anything"`

---

### Task 4: The recovery code, and `install --forgot-password`

**Files:**
- Modify: `src/install.rs`:
  - `install()`: the flag, the gate call, the session revocation, printing the code at the end;
  - `gate_for`: replace a used code;
  - `prompt_for_password`'s printed paragraph.
- Modify: `src/lib.rs`: `accepts("install")` gains `"--forgot-password"`, and `print_usage()`
  gains its line.
- Modify: `README.md`, *Command reference* only: one line for `install --forgot-password`.
  `tests/doc_claims.rs` requires every flag in `--help` to be findable there. Full prose is
  Task 10.
- Modify: `tests/cli.rs`.
- Modify: `tests/audit_partition.rs`: 42 → 43 entries.

**Interfaces:**
- **Consumes:**
  - Task 2: `needs_new_code`, `new_recovery_code`, `format_code`, `write_recovery_hash` and
    `read_recovery_hash`.
  - Task 3: `gate_for` and `require_current_secret`.
- **Produces** (private):
  - `fn issue_recovery_code(dir: &Path) -> Result<String>`: makes a code, writes its hash, and
    returns the raw code.
  - `fn print_recovery_code(code: &str)`: prints the block below.
  - `gate_for` now issues and prints a new code when `Matched::RecoveryCode`.

**The printed block** is exact copy:

```text

Write this recovery code down now. It is not shown again:
  Recovery code: XXXX-XXXX-XXXX-XXXX
Type it instead of your password if you ever forget the password. It works once; a new one
is shown whenever it is used. Keep it where your child cannot reach it.
```

- [ ] **Step 1: Write the failing CLI tests.**
  - Add the helper
    `fn code_in(out: &str) -> String { out.lines().find_map(|l| l.strip_prefix("  Recovery code: ")).expect("a recovery code is printed").to_string() }`.
  - Move the session-seeding setup out of
    `a_reinstall_keeps_devices_signed_in_unless_told_to_sign_them_out` into
    `fn seed_session(sessions: &Path)`, and call it from both tests.

```rust
#[test]
fn a_fresh_install_prints_a_recovery_code_that_works_once() {
    let scratch = ScratchDir::new("cli-code-once");
    let data = scratch.join("data");
    let first = install(&data, &["--port", &free_port()]);
    let a = code_in(&first.out());
    assert!(data.join("recovery.hash").exists());
    let sloppy = a.to_lowercase().replace('-', " ");
    let used = gated(&data, &["install"], Some(&sloppy));
    assert_eq!(used.code, Some(0), "{}", used.stderr);
    let b = code_in(&used.out());
    assert_ne!(a, b);
    assert!(audit_events(&data).iter().any(|e| e["event"] == "recovery_code_used" && e["command"] == "install"));
    assert_ne!(gated(&data, &["install"], Some(&a)).code, Some(0), "a used code is refused");
    assert_eq!(gated(&data, &["install"], Some(&b)).code, Some(0), "the new one works");
}
#[test]
fn a_reinstall_with_the_password_keeps_the_recovery_code() {
    let scratch = ScratchDir::new("cli-code-kept");
    let data = scratch.join("data");
    install(&data, &["--port", &free_port()]);
    let hash = std::fs::read(data.join("recovery.hash")).unwrap();
    let again = install(&data, &[]);
    assert!(!again.out().contains("Recovery code:"), "{}", again.out());
    assert_eq!(std::fs::read(data.join("recovery.hash")).unwrap(), hash);
}
#[test]
fn forgot_password_needs_neither_secret_and_signs_every_device_out() {
    use nestwatch::sessionstore::FileSessionStore;
    let scratch = ScratchDir::new("cli-forgot");
    let port = free_port();
    let a = code_in(&install(scratch.path(), &["--port", &port]).out());
    let sessions = scratch.join("sessions.json");
    seed_session(&sessions);
    let mut cmd = command(scratch.path(), &["install", "--forgot-password"]);
    cmd.env("NESTWATCH_PASSWORD", "another-pass-42").env("HOSTNAME", "nw-cli-host").env_remove("COMPUTERNAME");
    let reset = finish(cmd, "install --forgot-password");
    assert_eq!(reset.code, Some(0), "{}", reset.stderr);
    assert!(reset.out().contains("Signed out 1 device."), "{}", reset.out());
    assert_eq!(FileSessionStore::new(sessions).snapshot().len(), 0);
    assert_ne!(code_in(&reset.out()), a);
    let cfg: serde_json::Value = serde_json::from_slice(&std::fs::read(scratch.join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["port"].to_string(), port, "settings survive");
    assert!(audit_events(scratch.path()).iter().any(|e| e["event"] == "password_reset"));
    assert_ne!(gated(scratch.path(), &["install"], Some(&a)).code, Some(0), "the old code is replaced");
    assert_ne!(gated(scratch.path(), &["install"], Some(PASSWORD)).code, Some(0), "the old password is gone");
    assert_eq!(gated(scratch.path(), &["install"], Some("another-pass-42")).code, Some(0));
}
#[test]
fn forgot_password_on_a_fresh_machine_is_a_plain_install() {
    let scratch = ScratchDir::new("cli-forgot-fresh");
    let ran = install(scratch.path(), &["--forgot-password", "--port", &free_port()]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    code_in(&ran.out());
    assert!(!audit_events(scratch.path()).iter().any(|e| e["event"] == "password_reset"));
}
#[test]
fn uninstall_accepts_the_recovery_code_and_issues_a_new_one() {
    let scratch = ScratchDir::new("cli-code-uninstall");
    let data = scratch.join("data");
    let a = code_in(&install(&data, &["--port", &free_port()]).out());
    let ran = gated(&data, &["uninstall"], Some(&a));
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    let b = code_in(&ran.out());
    let stored = std::fs::read_to_string(data.join("recovery.hash")).unwrap();
    assert!(nestwatch::auth::verify_password(&b.replace('-', ""), stored.trim()), "the hash is of the ungrouped code");
    assert!(!nestwatch::auth::verify_password(&a.replace('-', ""), stored.trim()));
}
```

- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test --test cli > "$SCRATCH/t4.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t4.log"`
  Expected: the five new tests fail (no code printed; `--forgot-password` rejected as an unknown
  option).

- [ ] **Step 3: Implement.**
  - **The flag and the gate.**
    - `let forgot = args.iter().any(|a| a == "--forgot-password");`
    - `let reset = forgot && protection::gate_applies(existing_hash, false);`
    - The gate call becomes `gate_applies(existing_hash, forgot)`.
  - **Signing devices out:** `revoke_sessions` becomes `args…"--revoke-sessions" || reset`.
  - **Recording the reset:** after `cfg.save()`,
    `if reset { audit.record("password_reset", json!({})) }`.
  - **Issuing a code.** `let new_code = protection::needs_new_code(existing_recovery.as_deref(), matched, reset);`.
    After the existing fingerprint lines (the last thing `install` prints):
    - if `new_code` is true, call `issue_recovery_code(&paths.dir)` then `print_recovery_code`;
    - on `Err`, print `Could not save a new recovery code ({e}). Your previous code, if you have
      one, still works.` and carry on.
    - Written at the end on purpose, so a run that fails earlier never replaces a code it did not
      show.
  - **`gate_for`:** on `Matched::RecoveryCode`, `print_recovery_code(&issue_recovery_code(&dir)?)`.
  - **`prompt_for_password`'s paragraph** becomes exactly:
    `This password cannot be reset remotely. There is no account behind it and no recovery\nemail.
    If it is lost, there are two ways back, both from an elevated console on this PC:\nthe recovery
    code this install prints at the end, or `nestwatch install --forgot-password`.\nEach device
    asks for it again a month after it signs in, so put it in a password\nmanager now rather than
    trusting memory.\n`
    Update the comment above it to match.
  - **`print_usage()`:** add, aligned with the other install flags:
    `--forgot-password  set a new password without the old one` and, on the next line,
    `(signs every device out; prints a new recovery code)`.
  - **`tests/audit_partition.rs`:** add `("\"password_reset\"", false)`.

- [ ] **Step 4: Run them to see them pass,** with the neighbouring guards.
  Run: `cargo test --lib > "$SCRATCH/t4a.log" 2>&1; echo "exit $?"; cargo test --test cli --test audit_partition --test doc_claims > "$SCRATCH/t4b.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t4b.log"`
  Expected: `exit 0` twice. `every_accepted_option_is_named_in_the_usage_message` and
  `every_command_and_flag_in_the_usage_message_is_findable_in_the_readme` both pass.

- [ ] **Step 5: Commit** (only with the owner's go-ahead).
  `git add src/install.rs src/lib.rs README.md tests/cli.rs tests/audit_partition.rs`
  `git commit -m "Add a one-time recovery code and install --forgot-password"`

---

### Task 5: `src/svclock.rs`, the Windows calls

**Files:**
- Create: `src/svclock.rs`.
- Modify: `src/lib.rs`: `#[cfg(windows)] pub mod svclock;` beside `service`.
- Modify: `Cargo.toml`: add `"Win32_System_Services"` and `"Win32_Security_Authorization"` to the
  `windows` features (line 218), with a comment naming `svclock`.
- Modify: `.cargo/mutants.toml`: `exclude_globs` gains `"src/svclock.rs"`.
  `tests/mutants_config.rs` fails until it does.

**Interfaces:**
- **Consumes:** Task 2's `LOCKED_DACL`, `UNLOCKED_DACL` and `lock_intact`.
- **Produces** (all `pub`, all `anyhow::Result`):
  - `read_dacl(service: &str) -> Result<String>`: the permission list as SDDL, DACL only.
  - `lock(service: &str) -> Result<()>`: applies `LOCKED_DACL`.
  - `lift(service: &str) -> Result<()>`: applies `UNLOCKED_DACL`. `Ok(())` when no such service
    exists (Win32 error 1060).
  - `set_auto_start(service: &str) -> Result<()>`: start type only.
  - `relock_if_lifted(service: &str) -> Result<bool>`: `Ok(true)` when it found the lock lifted
    and put it back.
  - `report(what: &str, result: Result<()>)`: on `Err`, prints
    `Note: could not {what} ({e}). The service still runs; it locks itself the next time it starts.`

- [ ] **Step 1: Implement.** Signatures are in the crate source at
  `~/.cargo/registry/src/index.crates.io-*/windows-0.62.2/src/Windows/Win32/System/Services/mod.rs`
  and `…/Security/Authorization/mod.rs`.
  - **Handles.**
    - A private `struct Handle(SC_HANDLE)` whose `Drop` calls `CloseServiceHandle`.
    - `fn open(service: &str, access: u32) -> Result<Option<Handle>>`:
      `OpenSCManagerW(None, None, SC_MANAGER_CONNECT)`, then `OpenServiceW`. It maps Win32 1060
      to `Ok(None)`.
  - **Access rights.** Declare locally: `READ_CONTROL = 0x0002_0000` and `WRITE_DAC = 0x0004_0000`.
    Their `windows` constants sit in `Win32_Storage_FileSystem`, which is not worth enabling for
    two numbers.
  - **`read_dacl`.** Open with `READ_CONTROL`.
    1. Call `QueryServiceObjectSecurity(h, DACL_SECURITY_INFORMATION.0, None, 0, &mut needed)`,
       expecting `ERROR_INSUFFICIENT_BUFFER`.
    2. Allocate `needed` bytes and call again.
    3. `ConvertSecurityDescriptorToStringSecurityDescriptorW(…, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut pwstr, None)`.
    4. Copy to a `String`, then `LocalFree`.
  - **`lock` and `lift`.** Open with `WRITE_DAC`.
    1. `ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(sddl), SDDL_REVISION_1, &mut psd, None)`.
    2. `SetServiceObjectSecurity(h, DACL_SECURITY_INFORMATION, psd)`.
    3. `LocalFree`.
  - **`set_auto_start`.** Open with `SERVICE_CHANGE_CONFIG`. Call `ChangeServiceConfigW` with
    `SERVICE_AUTO_START`, `SERVICE_NO_CHANGE` for type and error control, and null for every
    string and pointer.
    - **Never** the `windows-service` crate's `change_config`: it re-quotes an already-quoted path
      (spec Part 3).
  - **Module docs:** why this module exists (spec Part 0: Windows-only code kept out of mixed files),
    and that it is excluded from mutation testing and verified on the PC (`docs/WINDOWS-TESTING.md`
    §H16). Write private names in plain backticks, not intra-doc links: the doc build allows exactly
    38 warnings.

- [ ] **Step 2: Cross-build for Windows.**
  Run: `cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings > "$SCRATCH/t5a.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t5a.log"`
  Expected: `exit 0`.

- [ ] **Step 3: Doc links and the exclusion guard.**
  Run: `RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" cargo doc --no-deps --document-private-items --target x86_64-pc-windows-gnu > "$SCRATCH/t5b.log" 2>&1; echo "exit $?"; grep -c '^warning' "$SCRATCH/t5b.log"; cargo test --test mutants_config > "$SCRATCH/t5c.log" 2>&1; echo "exit $?"`
  Expected: `exit 0`, about 38 warnings and zero errors; then `exit 0`.

- [ ] **Step 4: Commit** (only with the owner's go-ahead).
  `git add src/svclock.rs src/lib.rs Cargo.toml Cargo.lock .cargo/mutants.toml`
  `git commit -m "Add svclock: read, lock and lift the service's permissions on Windows"`

---

### Task 6: `nestwatch unlock`, and the service relocks itself at start

**Files:**
- Modify: `src/install.rs`: new `pub fn unlock() -> Result<()>` beside `uninstall`.
- Modify: `src/lib.rs`:
  - dispatch `"unlock" => install::unlock()`;
  - `accepts`: `"unlock" => a(&[], &[])`;
  - `print_usage()`: a `nestwatch unlock` line under `uninstall`;
  - the command list in `every_accepted_option_is_named_in_the_usage_message` gains `"unlock"`.
- Modify: `src/service.rs`: in `run_service`, right after `AppState::new(…)`.
- Modify: `README.md`, *Command reference*: one line for `unlock`.
- Modify: `tests/cli.rs` and `tests/audit_partition.rs` (43 → 45).

**Interfaces:**
- **Consumes:** Task 3's `gate_for` and `audit_log`; Task 5's `svclock::lift` and
  `svclock::relock_if_lifted`.
- **Produces:** `pub fn unlock() -> Result<()>`.

- [ ] **Step 1: Write the failing CLI test.**

```rust
#[test]
fn unlock_asks_for_the_password_first_and_is_windows_only() {
    let scratch = ScratchDir::new("cli-unlock");
    let data = scratch.join("data");
    assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
    let refused = gated(&data, &["unlock"], Some("not-the-password-9"));
    assert_ne!(refused.code, Some(0));
    assert!(audit_events(&data).iter().any(|e| e["event"] == "maintenance_refused" && e["command"] == "unlock"));
    let passed = gated(&data, &["unlock"], Some(PASSWORD));
    assert_ne!(passed.code, Some(0));
    assert!(passed.stderr.contains("only available on Windows"), "{}", passed.stderr);
    assert_eq!(gated(&data, &["unlock", "--now"], Some(PASSWORD)).code, Some(2), "unknown options are refused");
}
```

- [ ] **Step 2: Run it to see it fail.**
  Run: `cargo test --test cli unlock > "$SCRATCH/t6.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t6.log"`
  Expected: FAIL. `unknown command: unlock` exits 2, and no audit row is written.

- [ ] **Step 3: Implement.**
  - **`unlock()`:**
    1. `ensure_elevated("unlock", SERVICE_ELEVATION_REASON)?`
    2. `let audit = audit_log(); gate_for("unlock", &audit)?;`
    3. `#[cfg(windows)]`: `crate::svclock::lift(crate::service::SERVICE_NAME)?;`, then
       `audit.record("protection_unlocked", json!({}));`, then print the `unlock` copy.
    4. `#[cfg(not(windows))]`: `bail!("`unlock` is only available on Windows: there is no service
       here to unlock.")`.

    Keep the Windows block free of operators.
  - **Service self-check,** after `let state = …`:
    ```rust
    match crate::svclock::relock_if_lifted(SERVICE_NAME) {
        Ok(true) => state.audit.record("lock_restored", serde_json::json!({})),
        Ok(false) => {}
        Err(e) => tracing::warn!(error = %e, "could not check the service's own lock"),
    }
    ```
    Add a comment: the installer always locks before it starts the service (Task 7), so this row
    means someone else lifted the lock.
  - **`tests/audit_partition.rs`:** add `("\"protection_unlocked\"", false)` and
    `("\"lock_restored\"", false)`. The second's reason: *"at most one row per service start"*.
  - **`print_usage()`:** `nestwatch unlock        let you stop or change the service (asks for
    your password;` and on the next line, aligned, `it locks again by itself when the service
    next starts)`.

- [ ] **Step 4: Run it to see it pass,** with the neighbouring guards and the Windows build.
  Run: `cargo test --lib > "$SCRATCH/t6a.log" 2>&1; echo "exit $?"; cargo test --test cli --test audit_partition --test doc_claims > "$SCRATCH/t6b.log" 2>&1; echo "exit $?"; cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings > "$SCRATCH/t6c.log" 2>&1; echo "exit $?"`
  Expected: `exit 0` three times.

- [ ] **Step 5: Commit** (only with the owner's go-ahead).
  `git add src/install.rs src/lib.rs src/service.rs README.md tests/cli.rs tests/audit_partition.rs`
  `git commit -m "Add nestwatch unlock, and let the service put its own lock back at start"`

---

### Task 7: The installer locks and lifts the service

**Files:**
- Modify: `src/install.rs`:
  - `deploy` (Windows);
  - `remove_service` (Windows);
  - `describe_service_error`'s 1058 text (about line 1036);
  - the closing `println!` in `deploy` (*"Reminder: this resists a STANDARD user…"*);
  - the module docs, lines 1–12.
- Modify: `src/preflight.rs`:
  - remove the Disabled finding in `check_existing_service` (about lines 581–598);
  - open there with `ServiceAccess::QUERY_STATUS` only;
  - remove `Remedy::EnableService`, its `apply` arm (about line 186) and its row in
    `off_windows_every_remedy_is_refused_by_name` (about line 969);
  - reword the doc comment at about line 557.
- Modify: `.cargo/mutants-baseline.txt`.

**Interfaces:**
- **Consumes:** Task 5's `lift`, `lock`, `set_auto_start` and `report`.
- **Produces:** nothing new.

- [ ] **Step 1: Edit `deploy`.** These are calls only.
  1. **Before** `manager.open_service(SERVICE_NAME, UPDATE_ACCESS)`:
     `crate::svclock::lift(SERVICE_NAME).context("lifting the service's lock before the upgrade; nothing was changed")?;`.
     Comment it with Review Focus 1.
  2. **Staging-failure rollback:** before `svc.start(…)`,
     `crate::svclock::report("lock the service", crate::svclock::lock(SERVICE_NAME));`.
  3. **The `Some(svc)` arm,** in this order:
     - `report("set the service back to automatic start", set_auto_start(SERVICE_NAME))`;
     - `configure_recovery()`;
     - `report("lock the service", lock(SERVICE_NAME))`;
     - `start_and_verify`.
  4. **The `None` arm,** in this order:
     - after `configure_recovery()`: `report("lock the service", lock(SERVICE_NAME))`, then
       `start_and_verify`;
     - in its error branch, before `service.delete()`:
       `report("lift the lock before removing the service", lift(SERVICE_NAME))`.
  5. **Closing line** becomes exactly: `Locked: Stop in Services is refused, even to an
     administrator. Run `nestwatch unlock` (asks for your password) when you need to stop it
     yourself.`

- [ ] **Step 2: Edit `remove_service`.** Before its `open_service(…)`:
  `crate::svclock::report("lift the service's lock", crate::svclock::lift(SERVICE_NAME));`.

- [ ] **Step 3: Edit the texts.**
  - **The 1058 text** becomes: `The service exists but its start type is Disabled, so Windows
    refuses to start it. Re-running install sets it back to automatic start.`. It keeps
    `Disabled`, which `service_errors_are_decoded_not_just_reported` requires.
  - **The module header's** *"Prerequisite for tamper-resistance: the child must be a standard
    user"* paragraph becomes a short statement of the new promise and its limits, pointing at the
    README's *Tamper-resistance* section.

- [ ] **Step 4: Edit `src/preflight.rs`** as listed under Files. Then build both targets.
  Run: `cargo test --lib preflight:: install:: > "$SCRATCH/t7a.log" 2>&1; echo "exit $?"; cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings > "$SCRATCH/t7b.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t7b.log"`
  Expected: `exit 0` twice.

- [ ] **Step 5: Bring the baseline in step with this task.**
  1. **The mutants this task's diff adds:**
     `git diff -- src/install.rs src/preflight.rs > "$SCRATCH/t7.diff"; cargo mutants --list --in-diff "$SCRATCH/t7.diff" | sed -E 's/^([^:]+):[0-9]+:[0-9]+: /\1: /' | sort > "$SCRATCH/t7-new.txt"`.
     Add every line that falls in a Windows-only function (`deploy`, `remove_service`,
     `check_existing_service`, `apply`) and is not already in the baseline. Steps 1–2 add no
     operators, so expect few or none.
  2. **Lines that no longer exist:** for each of the two files, compare the baseline's lines for
     that file with
     `cargo mutants --list --file <file> | sed -E 's/^([^:]+):[0-9]+:[0-9]+: /\1: /' | sort`
     using `comm -23`. Delete what the baseline still lists but the list no longer produces. The
     removed Disabled check is expected to retire one
     `replace == with != in check_existing_service` and the two `| with &` / `| with ^` lines in
     `check_existing_service`.
  3. **The commit message names** every line added and removed.

- [ ] **Step 6: Run the suite.**
  Run: `cargo test --all-targets > "$SCRATCH/t7c.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t7c.log"`
  Expected: `exit 0`.

- [ ] **Step 7: Commit** (only with the owner's go-ahead).
  `git add src/install.rs src/preflight.rs .cargo/mutants-baseline.txt`
  `git commit -m "Lock the service at install, lift it for upgrades and uninstall"`

---

### Task 8: `doctor` reports the lock, and its advice works under it

**Files:**
- Modify: `src/doctor.rs`:
  - a new `fn lock_check(dacl: Result<String, String>) -> Check` beside `capture_check`, marked
    `#[cfg_attr(not(windows), allow(dead_code))]`;
  - a call in `platform_checks`' *Service* block;
  - the `earned_time_check` fix text (about line 568);
  - the *Accounts* texts (about lines 1021–1030).
- Modify: `.cargo/mutants-baseline.txt` if Step 5 finds new lines.

**Interfaces:**
- **Consumes:** Task 2's `lock_intact`; Task 5's `svclock::read_dacl`.
- **Produces:** `fn lock_check(dacl: Result<String, String>) -> Check`.

- [ ] **Step 1: Write the failing tests** in `doctor.rs`'s test module:

```rust
#[test]
fn the_lock_check_says_locked_unlocked_or_unreadable() {
    use crate::protection::{LOCKED_DACL, UNLOCKED_DACL};
    let locked = lock_check(Ok(LOCKED_DACL.into()));
    assert!(matches!(locked.level, Level::Ok), "{}", locked.text);
    let open = lock_check(Ok(UNLOCKED_DACL.into()));
    assert!(matches!(open.level, Level::Warn));
    assert!(open.fix.as_deref().unwrap().contains("nestwatch install"));
    let unread = lock_check(Err("Access is denied. (os error 5)".into()));
    assert!(matches!(unread.level, Level::Warn));
    assert!(unread.text.contains("Access is denied"));
    assert!(unread.fix.as_deref().unwrap().contains("elevated"));
}
```

  Also extend the existing test of `earned_time_check`'s stalled branch: its fix now contains
  `nestwatch unlock`. Find the test by searching for `earned-time checks stopped`.

- [ ] **Step 2: Run them to see them fail.**
  Run: `cargo test --lib doctor:: > "$SCRATCH/t8.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t8.log"`
  Expected: a compile failure (`lock_check` missing), then a failing `nestwatch unlock` assertion.

- [ ] **Step 3: Implement.** The copy is exact.
  - **Locked:** `ok("HostHealthService is locked: Stop in Services is refused")`.
  - **Lifted:** `warn("HostHealthService is not locked: an administrator can stop it", "Run `nestwatch install` (asks for your dashboard password) to put the lock back, or just restart the PC.")`.
  - **Unreadable:** `warn(format!("couldn't read HostHealthService's lock ({e})"), "Run `nestwatch doctor` from an elevated console.")`.
  - **In `platform_checks`:**
    - compute `let installed = status.is_ok();` before the `match`;
    - after it, `if installed { checks.push(lock_check(crate::svclock::read_dacl(SERVICE_NAME).map_err(|e| e.to_string()))) }`.
  - **The earned-time fix:** `{cost} Restart the service:\nnestwatch unlock\nsc stop HostHealthService && sc start HostHealthService\n(the lock comes back by itself when it starts)`.
  - **The *Accounts* texts** (my call, under the spec's G6): the owner's child is an administrator
    by design.
    - The `ok` line ends `(an administrator can still look up how to stop the service; see the
      README's Tamper-resistance section)`.
    - The `warn` fix reads `Check by hand:\nGet-LocalGroupMember -SID S-1-5-32-544`.
    - Update the comment above (*"Tamper-resistance is void if the child is a local
      administrator"*) to the narrower claim.

- [ ] **Step 4: Run them to see them pass,** with the Windows build.
  Run: `cargo test --lib doctor:: > "$SCRATCH/t8.log" 2>&1; echo "exit $?"; cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings > "$SCRATCH/t8b.log" 2>&1; echo "exit $?"`
  Expected: `exit 0` twice.

- [ ] **Step 5: Baseline.** As in Task 7 Step 5, for `src/doctor.rs`. Expect nothing new,
  because the `platform_checks` edits are a call and a method guard. Add any Windows-only line the
  list does show, and name it in the commit message.

- [ ] **Step 6: Commit** (only with the owner's go-ahead).
  `git add src/doctor.rs .cargo/mutants-baseline.txt`
  `git commit -m "doctor: report whether the service is locked, and give advice that works under it"`

---

### Task 9: *Recent access* names the five events

**Files:**
- Modify: `assets/app.js`:
  - a `LOCAL_EVENT_KEYS` constant beside `UI`;
  - methods `auditLabel(e)` and `auditSource(e)` beside `t()`;
  - six strings in each of `en`, `nl` and `tr`.
- Modify: `assets/index.html`, about lines 1611–1612.
- Test: `web/test/app.test.js`.

**Interfaces:**
- **Produces:** `auditLabel(e) -> string` and `auditSource(e) -> string`.

**English strings,** exact. The builder writes `nl` and `tr` (spec: *Left to the builder*):
- `evMaintenanceRefused`: `Wrong password at the PC ({})`
- `evRecoveryCodeUsed`: `Recovery code used at the PC ({})`
- `evPasswordReset`: `Password reset at the PC; every device signed out`
- `evProtectionUnlocked`: `Service unlocked at the PC`
- `evLockRestored`: `Service lock was off; put back when it started`
- `thisPc`: `This PC`

- [ ] **Step 1: Write the failing tests.**

```js
test("Recent access names the PC's own events and says where they came from", () => {
  const app = withState({ lang: "en" });
  assert.equal(app.auditLabel({ event: "maintenance_refused", command: "uninstall" }), "Wrong password at the PC (uninstall)");
  assert.equal(app.auditLabel({ event: "recovery_code_used" }), "Recovery code used at the PC (?)");
  assert.equal(app.auditLabel({ event: "lock_restored" }), "Service lock was off; put back when it started");
  assert.equal(app.auditLabel({ event: "auth_success" }), "auth_success", "other events keep their tag");
  assert.equal(app.auditSource({ event: "password_reset" }), "This PC");
  assert.equal(app.auditSource({ event: "auth_success", src_ip: "192.168.1.5" }), "192.168.1.5");
  assert.equal(app.auditSource({ event: "auth_success" }), "—");
});

test("the PC's own events are named in the dashboard's language", () => {
  const app = withState({ lang: "nl" });
  assert.notEqual(app.auditSource({ event: "lock_restored" }), "This PC");
  assert.notEqual(app.auditLabel({ event: "protection_unlocked" }), "Service unlocked at the PC");
});
```

- [ ] **Step 2: Run them to see them fail.**
  Run: `cd web && npm test > "$SCRATCH/t9.log" 2>&1; echo "exit $?"; tail -20 "$SCRATCH/t9.log"`
  Expected: FAIL (`app.auditLabel is not a function`).

- [ ] **Step 3: Implement.**
  - **`auditLabel(e)`:** `key ? this.tf(key, e.command || "?") : e.event`, where
    `key = LOCAL_EVENT_KEYS[e.event]`.
  - **`auditSource(e)`:** `e.src_ip || (LOCAL_EVENT_KEYS[e.event] ? this.t("thisPc") : "—")`.
  - **Markup:** `<td x-text="auditLabel(e)"></td>` and
    `<td class="whitespace-nowrap" x-text="auditSource(e)"></td>`.

- [ ] **Step 4: Run them to see them pass,** with the Rust guards that read the markup.
  Run: `cd web && npm test > "$SCRATCH/t9.log" 2>&1; echo "exit $?"; cd .. && cargo test --test markup_csp > "$SCRATCH/t9b.log" 2>&1; echo "exit $?"`
  Expected: `exit 0` twice. This includes *every key the markup calls t() with is answered by the
  English table* and the per-language table guards.

- [ ] **Step 5: Commit** (only with the owner's go-ahead). Stage only this task's hunks of
  `assets/app.js` and `web/test/app.test.js`: both files carry earlier uncommitted work. Review the
  staged diff before committing.
  `git add -p assets/app.js web/test/app.test.js && git add assets/index.html`
  `git commit -m "Name the PC's own protection events in Recent access"`

---

### Task 10: Documentation and the Windows checklist

**Files:**
- Modify: `README.md`, `docs/SECURITY.md`, `docs/WINDOWS-TESTING.md`, `docs/OPEN-FINDINGS.md`
  (the checklist counts only) and `CHANGELOG.md` (`## [Unreleased]`).
- Modify: `src/service.rs`, module docs lines 3–4.

- [ ] **Step 1: `README.md`.**
  - **Rewrite *Tamper-resistance — and its limits*** (line 152) for a child who is an
    administrator:
    - what is refused now (spec table *How it can be closed today*);
    - the two ways back;
    - *Remaining limits*, verbatim in substance;
    - that the repository is public.
  - **Rewrite *If you forget the password*** (line 253) in this order:
    1. the recovery code;
    2. `install --forgot-password`, including that it signs every device out;
    3. what deleting `config.json` resets, as a limit rather than a route.
  - **Document `NESTWATCH_CURRENT_PASSWORD`** next to `NESTWATCH_PASSWORD`, and that a headless
    install prints the recovery code to its log.

- [ ] **Step 2: `docs/SECURITY.md`.** Lines 13, 166 and 631–632 say a child with administrator
  rights is out of scope. Replace them with the narrower promise: *"raises the bar against an
  administrator who is not determined"*, and link the README's limits.

- [ ] **Step 3: `docs/WINDOWS-TESTING.md`.**
  - **Prefix every step that stops the service** with `nestwatch unlock` (about 10, found with
    `grep -n -i -E 'sc stop|Stop-Service|net stop'`).
  - **Add `### H16. The service lock, the password gate and the two ways back (new in the next
    release)`**, after §H15. It holds the spec's ten *On the PC* checks as `- [ ]` items. Item 1
    records `sc sdshow HostHealthService` before and after, and asks for the two strings to be
    compared with Global Constraints.

- [ ] **Step 4: Update the counts the checklist test demands.**
  Run: `cargo test --test doc_claims > "$SCRATCH/t10.log" 2>&1; echo "exit $?"; tail -30 "$SCRATCH/t10.log"`
  Expected first: FAIL, naming the new counts. The current ones are `88 items across §H1–§H15`
  and 266 boxes; adding ten items gives `98 items across §H1–§H16` and 276 boxes. Edit every
  sentence the failure names: README, OPEN-FINDINGS, WINDOWS-TESTING, *"The full list is … items"*,
  *"… boxes"*, *"carries … items"*. Re-run until `exit 0`.

- [ ] **Step 5: `CHANGELOG.md` and `src/service.rs`.**
  - **`CHANGELOG.md`:** under `## [Unreleased]`, one entry each for the lock, the gate, the
    recovery code, `--forgot-password`, `unlock` and the doctor check, in the file's existing
    style.
  - **`src/service.rs` header:** *"A standard (non-admin) user cannot stop or delete a SYSTEM
    service"* gains a sentence on the lock.

- [ ] **Step 6: Commit** (only with the owner's go-ahead).
  `git add README.md docs/SECURITY.md docs/WINDOWS-TESTING.md docs/OPEN-FINDINGS.md CHANGELOG.md src/service.rs`
  `git commit -m "Document the lock, the password gate and the two ways back"`

---

### Task 11: The whole-branch gate

- [ ] **Step 1: Formatting, lints and every test, on this host.**
  Run: `cargo fmt --all -- --check > "$SCRATCH/f.log" 2>&1; echo "fmt $?"; cargo clippy --all-targets -- -D warnings > "$SCRATCH/c.log" 2>&1; echo "clippy $?"; cargo test --all-targets --locked > "$SCRATCH/t.log" 2>&1; echo "test $?"; (cd web && npm test > "$SCRATCH/w.log" 2>&1; echo "web $?")`
  Expected: `0` four times. On a red build or link failure, first rule out the shared target
  dir's known false failures (memory `shared-cargo-target-dir`), then debug.

- [ ] **Step 2: The Windows target.**
  Run: `cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings > "$SCRATCH/cw.log" 2>&1; echo "clippy-win $?"; RUSTDOCFLAGS="-D rustdoc::broken_intra_doc_links" cargo doc --no-deps --document-private-items --target x86_64-pc-windows-gnu > "$SCRATCH/dw.log" 2>&1; echo "doc-win $?"; grep -c '^warning' "$SCRATCH/dw.log"`
  Expected: `0`, then `0` with about 38 warnings.

- [ ] **Step 3: The mutation check CI will run,** isolated, then compared exactly as Task 1's step
  does.
  Run: `git diff "$(git merge-base main HEAD)"...HEAD -- '*.rs' > "$SCRATCH/branch.diff"; CARGO_TARGET_DIR="$SCRATCH/mut-target" cargo mutants -j 1 --no-shuffle --in-diff "$SCRATCH/branch.diff" --output "$SCRATCH" > "$SCRATCH/m.log" 2>&1; echo "mutants $?"`.
  Then run Task 1's comparison against `$SCRATCH/mutants.out`.
  Expected: `mutants` exits 0, 2 or 3, and the comparison reports no new survivors.
  - **A cross-platform survivor** is a missing test: write it, or delete dead code if no input
    tells the versions apart.
  - **A Windows-only survivor** goes in the baseline.

- [ ] **Step 4: Report to the owner** before any push:
  - what passed;
  - the baseline lines added and removed;
  - that §H16 is the on-PC proof still to run.
