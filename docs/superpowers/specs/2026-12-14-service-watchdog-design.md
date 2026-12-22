# Keeping HostHealthService Running When the Child Is an Administrator

Date: 2026-12-14, rewritten 2026-12-15. Status: proposed design.

**What the owner chose on 2026-12-15:**
- First ship: a password gate, a permission lock, and **two independent ways back** when the
  password is forgotten. One is a one-time recovery code; the other is
  `install --forgot-password`. *"If I forget one, I use the other."*
- Decide later about a second "guard" service. Its design is kept under *Later: the guard
  service*.
- Their stated priorities: **least resource use, light and permissive, nothing they can lock
  themselves out of, no steps they must remember.**

This replaces the 2026-12-14 scheduled-task design.

**Changed after 0.14.0 (2026-12-22), from a review of the release:**
- Someone who has just typed the current password may keep it by pressing Enter. Part 1 had `install`
  always ask for the password to set.
- `install` replaces a used recovery code the moment it accepts it, as Part 2 says. As built, it
  waited until the end of the run.
- A `--forgot-password` run that fails partway leaves `reset.pending` in the data folder, and the
  next `install` finishes the reset.
- `lock_intact` also requires that Administrators keep *read control* and *write DAC*, and that
  nobody but they and SYSTEM holds *write DAC*.

## Intent

The owner's son uses the managed PC and **must stay a local Administrator**. The owner's words: *"I
do not want him to find the app and close it."* The owner also said they may forget the password,
and may forget complex steps. Being able to update and reach the tool always matters more than
making it harder to defeat.

So the aim is that the ordinary ways of closing the tool fail, while the parent keeps simple,
memorable ways in.

This is a deliberate change of the product's threat model. `README.md` ("Tamper-resistance — and
its limits") and the installer's closing line (`src/install.rs`, *"this resists a STANDARD user —
ensure your son is not an administrator"*) say it only resists a standard user. That stays true in
principle: a determined administrator can always defeat a software-only tool. What changes is that
it now **raises the bar against an administrator who is not determined and knowledgeable**, and
says so plainly.

## How it can be closed today (measured against the code, 2026-12-15)

| Way, easiest first | Today | After this design |
|---|---|---|
| Task Manager → End task | Restarts within 5 s (`configure_recovery`; Microsoft: past the third failure the last action repeats) | Unchanged |
| Services console → **Stop**, or startup type → Disabled | Stays stopped | *Access is denied* |
| `host-health.exe uninstall` (its own `help` lists it) | Removes everything; only elevation is checked (`src/install.rs:241-242`) | Asks for the password or the recovery code |
| `host-health.exe install` | Sets a new password without the old one (`src/install.rs:141-145`) | Asks for the password or the recovery code. `install --forgot-password` still works without either, but signs every device out, replaces the recovery code and is recorded |
| Edit or delete `config.json` | Rules change or reset | Unchanged; documented as a limit (the parent no longer needs it: see Part 2b) |
| Safe Mode | Nothing of ours runs | Unchanged; a documented limit |

The repository is public, so nothing may rely on a secret other than the parent's own password and
recovery code.

## Goals

- **G1 Password gate.** `uninstall`, and `install` over an existing setup, ask for the parent's
  current dashboard password before changing anything.
- **G2 Two ways back, each enough on its own.** A forgotten password never costs the parent their
  settings:
  - **The recovery code** (Part 2). The installer prints it once; the parent types it in place of
    the password. It is quiet: nothing else changes.
  - **`install --forgot-password`** (Part 2b). It needs nothing but administrator rights on the
    PC. It is loud on purpose: it signs every device out and replaces the recovery code. If the
    child uses it, the parent finds out the next time they open the dashboard.
- **G3 Permission lock.** An administrator who presses Stop, changes the startup type or deletes
  the service gets *Access is denied*.
  - **It is a permission, not a code change in the service.** It works through the service's
    permission list (its security descriptor), so `ServiceControlAccept::STOP` in
    `src/service.rs` stays as it is.
  - **One command lifts it:** `nestwatch unlock`, which asks for the password or recovery code.
  - **It returns by itself** the next time the service starts.
- **G4 No background cost.** Nothing new runs in the background. The only new runtime work is one
  permission check when the service starts.
- **G5 Visible.**
  - Each of these is recorded in the protected audit log:
    - refused attempts;
    - recovery-code use;
    - password resets on the PC;
    - unlocks;
    - a lock found lifted at start-up.
  - They show in the dashboard's *Recent access* table.
  - `doctor` reports whether the lock is on.
- **G6 Honest docs.** `README.md`, `docs/SECURITY.md`, the installer's closing line,
  `docs/WINDOWS-TESTING.md` and `CHANGELOG.md` say what this resists and what it does not.

## Non-goals

- **A second guard service.** Deferred; see *Later*.
- **Hiding** the service, process or files (rootkit techniques).
- **Making the process "critical"** so that killing it crashes Windows.
- **Protected Process Light.** It needs an antivirus vendor's driver and special Microsoft signing,
  so it is impossible for this binary.
- **Running in Safe Mode.**
- **Protecting `config.json`** beyond today's directory permissions.
- **Counting Task Manager kills on the dashboard.** Windows restarts a killed service in 5 s, as
  today, and cannot tell a kill from a crash.
- **An off-PC alarm** (the phone noticing the PC is quiet). Separate work in the phone app.
- **Defending against an administrator who looks up how.** See *Remaining limits*.

## Anti-goals (a failure even if it works)

- **A parent who cannot update, uninstall or reach the tool.**
  - They always can, and keep their settings, with any one of:
    - the password;
    - the recovery code;
    - neither, through `install --forgot-password`.
  - Administrators always keep the right to lift the lock (*write DAC*), so no state can leave the
    parent without a way back.
- **Locking out SYSTEM.** LocalSystem's token contains the BUILTIN\Administrators group, so a
  *deny* entry for Administrators would also hit SYSTEM. The lock **only narrows what
  Administrators are allowed**; it never denies.
- **False alarms.** A normal install or upgrade must never write a "lock was lifted" row.
- **A silent headless failure.** A scripted `install`/`uninstall`/`unlock` with no password
  supplied must fail with a message naming the variable to set, never hang.
- **A red CI.** The per-push mutation job must stay passable (see Part 0).

## Approaches considered

1. **Scheduled task every 2 minutes** (the 2026-12-14 design). Dropped because:
   - a right-click in Task Scheduler disables it, and a disabled trigger still shows "Ready";
   - Microsoft's references disagree on whether its repeat lasts forever or one day;
   - its XML ordering and encodings are easy to get wrong.
2. **Password gate + recovery code + permission lock + guard service.** Chosen first, then cut
   back to option 3 on the owner's priorities. The guard was the only part costing a background
   process, and the largest piece of code. Its added value over the lock is limited: someone who
   lifts one service's lock can lift two.
3. **Password gate + recovery code + permission lock (chosen).**
   - It closes the two easiest doors: the program's own `uninstall` and `install`.
   - It blocks the Services console.
   - It costs nothing at runtime.
   - Every way back for the parent is one memorable command.

## Design

### Part 0: CI preparation (the per-push mutation check)

**The problem.** The per-push `mutants` job in `ci.yml` runs on Linux and fails on any missed
mutant. A `#[cfg(windows)]` function in a file that also holds cross-platform code is never
compiled there, so **any edit to one fails CI**. This is the open finding *"A change inside a
Windows-only function can never pass the per-push mutation check"* (O111 in
`docs/OPEN-FINDINGS.md`). This design edits `deploy` and `remove_service` in `src/install.rs` and
`platform_checks` in `src/doctor.rs`, all of them Windows-only.

**The fix (my call, chosen as the lightest option):**
- The per-push job compares its survivors against `.cargo/mutants-baseline.txt`, exactly as each
  weekly shard already does. That means the same `sed` that strips line and column numbers, then
  `comm -23`. It fails only on a survivor the baseline does not list.
- The baseline already matches by *file, mutation and function*, not by line number, so moved
  lines do not break it.

**Cost.** A gap whose name matches a line already in the baseline would pass per-push; the weekly
run still counts survivors exactly.

**The new survivors this work adds** (Windows-only lines, unkillable on Linux) are added to the
baseline **in the same commit**, each listed by name in the commit message.

**Also unblocks** the parked Dependabot update of the `windows` crate, which needs a one-line
Windows-only edit in `src/clock.rs`. Once CI is changed, O111 is removed from
`docs/OPEN-FINDINGS.md`.

**Keep the new Windows-only code out of mixed files.** New Windows-only code goes in a new
Windows-only module, `src/svclock.rs`, added to `.cargo/mutants.toml`'s `exclude_globs`.
`tests/mutants_config.rs` fails until it is.

### Part 1: Password gate

**When it applies:** to `uninstall`, `unlock`, and `install`, whenever `config.json` loads **and
holds a password hash**, except `install --forgot-password` (Part 2b). For `install` this is the
`existing = Config::load()` branch near the top of `install()`.

**Where it runs.** Right after `ensure_elevated` and the config load, and **before** anything can
change: before pre-flight fixes (`offer_fixes`), the new-password prompt, or any service call.

**How it asks:**
- **Interactive.** The prompt is *"Current dashboard password (or recovery code):"*, with hidden
  input. At most three attempts, each checked with the existing
  `auth::verify_password(password, phc_hash)`: first against the password hash, then against the
  recovery-code hash.
- **Headless.** A new environment variable, `NESTWATCH_CURRENT_PASSWORD`, takes the password or
  the code. If stdin is not a terminal and it is unset, refuse with a message naming it.
- `NESTWATCH_PASSWORD` keeps its meaning: the password to **set**.
- **Testability.** The decision is a pure function in the new cross-platform `src/protection.rs`,
  unit tested everywhere: given two optional hashes and what was supplied, allow (and say which
  matched) or refuse.
  - The terminal read follows the existing `prompt_with` closure pattern. Only the thin terminal
    function gets a `.cargo/mutants.toml` `exclude_re` entry, like `prompt_for_password` today.

**On refusal:**
- Exit non-zero, having changed nothing.
- Record `maintenance_refused`, with `{"command": "install" | "uninstall" | "unlock"}`.
- Print both ways back, so the parent never has to remember them: *"Forgot it? Type your recovery
  code at this prompt instead, or run `nestwatch install --forgot-password` to set a new password
  (this signs every device out)."*

**After a correct answer:**
- `install` continues exactly as today, including asking for the password to set. Typing a new
  one is how a forgotten password is replaced, and the rules are kept.
- `uninstall` and `unlock` continue.

**No readable configuration:**
- Missing `config.json`: a fresh install, nothing to check, as today.
- Unreadable `config.json`: needs `--reset-config` as today, and nothing is checked.
- `uninstall` with neither: allowed, with a printed note.

**Deleting `config.json` is no longer a route the parent needs.** `--forgot-password` covers
losing both secrets and keeps every setting. Deleting the file stays under *Remaining limits*, as
something any administrator can do. The README says honestly what it resets:
- the rules, curfew, routines and granted time;
- integrations and the earned-time record;
- language, port and the time-zone anchor;
- the certificate's address list (`cert_sans`). Install then issues a new certificate, so paired
  devices show the trust warning again.

Today the README's *If you forget the password* section and `prompt_for_password`'s text say a
plain `install` sets a new password. Both are rewritten for the two routes: the recovery code
first, then `--forgot-password`.

### Part 2: The one-time recovery code

**Made** by the installer whenever the configuration has no recovery code yet: at a first install,
and at the first upgrade of an existing install after this ships.
- 80 random bits, drawn with the existing `token::random(16)`. That gives 16 characters of
  Crockford base32: the one alphabet the project's typed secrets already share (`src/token.rs`).
- Shown in four groups, e.g. `7KQ2-M9XD-4TRW-H3PB`, so it can be read off paper. The alphabet has
  no `I`, `L`, `O` or `U`. Typed input folds `O` to `0`, and `I` or `L` to `1`, so a misread
  letter still matches.

**Shown once** at the end of the run, with a plain instruction: write it down, keep it where the
child cannot reach it, and know that it is not stored readably anywhere. A headless install prints
it to stdout too, so a script's log captures it; the README says so.

**Stored only as a hash,** made with the existing `auth::hash_password`. An administrator can
read the hash but cannot turn it back into the code; 80 random bits are out of reach of guessing.

**Where it is stored:** in its own file, `recovery.hash`, beside `config.json` in the protected
data folder. Only `install`, `uninstall` and `unlock` read or write it.

**Why not in `config.json`** (found while planning). The running service rewrites `config.json`
from its in-memory copy on every settings change (`api::update_config`), and the earned-time
checker changes settings on a timer. So a code replaced by `unlock` while the service runs would
be put back to the used one at the next save.

**Accepted** wherever the current password is asked: the prompt and `NESTWATCH_CURRENT_PASSWORD`.
Input is normalised first: upper-cased, with spaces and dashes removed, and the look-alike
letters folded as above.

**Used once.** The moment a code is accepted, a new one is generated, its hash replaces the old one
in `recovery.hash`, and it is printed before the command goes on. This applies to every command that
accepts it, including an `uninstall` without `--purge`, which keeps the data folder.

**Recorded** as `recovery_code_used`, with `{"command": …}`. If the child ever finds the paper, the
parent sees that it was used.

**Not accepted by the dashboard.** The LAN-facing login and password change stay exactly as they
are; the code only works at the PC, from an elevated console.

**Replaced** whenever `install --forgot-password` runs (Part 2b).

**Pure parts** (in `src/protection.rs`, unit tested everywhere):
- formatting the code;
- normalising input;
- the alphabet having no look-alikes.

### Part 2b: `install --forgot-password`, the way back that needs no secret

**Why it exists.** It is today's `install` behaviour, now asked for by name: a new password
without the old one, with every setting kept. A parent who has lost both the password and the
paper still gets in, with nothing but administrator rights on the PC.

**What it does.** It runs after `ensure_elevated` and loading `config.json`, and **skips the
password gate**:
1. Asks for the new password: the existing `prompt_for_password`, or `NESTWATCH_PASSWORD` when
   headless.
2. Keeps every setting, exactly as an upgrade does.
3. **Signs every device out.** This is the same `settle_sessions(…, true)` that `--revoke-sessions`
   already performs, inside `deploy`'s stop-start window.
4. **Replaces the recovery code** with a new one, shown once at the end.
5. Records `password_reset`.

It then carries on as a normal upgrade (Part 3): lift, stop, copy, lock, start.

**Why loud (my call).** The flag is listed in `help` like every other flag. The test
`every_accepted_option_is_named_in_the_usage_message` in `src/lib.rs` requires that; it was added
after `--new-cert` got lost by being unlisted. So the child can find the flag too, and the noise is
what tells the parent:
- **If the child uses it,** the parent's phone is signed out, and the next visit asks for a
  password that no longer works. The parent then runs `--forgot-password` themselves. That signs
  the child's devices out and replaces the code the child saw.
- **If the parent uses it,** the cost is one step: scan the QR this same install prints at the
  end, or sign in with the new password. The dashboard's own password change signs other devices
  out the same way (`api::change_password`).
- **Routine upgrades are unchanged.** A plain `install` with the password or the code keeps every
  device signed in, as it does today.

**Other cases:**
- On a fresh install (no `config.json`) the flag changes nothing.
- Combined with `--revoke-sessions`, it is redundant but allowed.

### Part 3: Permission lock

**What changes.** The permission list of `HostHealthService`. It is **allow-only**, never deny:

| Who | Allowed | Removed compared with Windows' default |
|---|---|---|
| SYSTEM | Query config/status, enumerate dependents, interrogate, start, stop, pause/continue, change config, user-defined control, read control, write DAC | Nothing; it gains *change config* and *write DAC* |
| Administrators | Query config/status, enumerate dependents, interrogate, **start**, user-defined control, read control, **write DAC** | Stop, pause/continue, change config, delete, write owner |
| Interactive users and service accounts | As Windows' default (query only) | — |

**Why Administrators keep *write DAC*:** it is the parent's guaranteed way back. `unlock`, the
installer, and in the worst case a manual `sc sdset`, all lift the lock with it. A child who knows
`sc sdset` can lift it too; that is the bar this design sets on purpose.

**Mechanism** (my call): one Windows-only module, `src/svclock.rs`.
- `read_sddl(service)`: `QueryServiceObjectSecurity`, then
  `ConvertSecurityDescriptorToStringSecurityDescriptorW`.
- `apply_sddl(service, sddl)`: `ConvertStringSecurityDescriptorToSecurityDescriptorW`, then
  `SetServiceObjectSecurity`.
- `set_auto_start(service)`: `ChangeServiceConfigW` with `SERVICE_NO_CHANGE` for everything except
  the start type. **Not** the `windows-service` crate's `change_config`: it rebuilds the whole
  command line, and feeding back `query_config()`'s already-quoted path would quote it twice and
  break the service. Checked in the crate source, 0.8.1.
- **Cargo features.** `Win32_System_Services` and `Win32_Security_Authorization` are added to the
  `windows` 0.62.2 dependency (the functions are there; checked in the crate source).

**Pure parts** (in `src/protection.rs`):
- the locked SDDL and Windows' default SDDL as constants;
- `lock_intact(sddl: &str) -> bool`. It parses the ACEs whatever their order, and checks that the
  Administrators entry lacks stop, pause, change-config, delete and write-owner, and that SYSTEM
  has what it needs.

Both are unit tested against real strings: the default (not intact), the locked form (intact),
reordered, and partly loosened.

**The installer always locks before it starts the service,** and lifts the lock before any step
that needs stop, change-config or delete. Starting needs only *start*, which administrators keep.
This is what keeps a normal install from looking like tampering when the service checks itself at
start-up.
- **Fresh install:** create → `configure_recovery` → **lock** → `start_and_verify`. If the start
  fails, the rollback **lifts** first, then deletes.
- **Upgrade** (after the password gate):
  1. **lift**;
  2. `stop_and_wait` → `terminate_resident_helpers` → copy, as today;
  3. `set_auto_start` → `configure_recovery`;
  4. **lock**;
  5. `start_and_verify`.

  If staging fails, the rollback **locks**, then restarts the old version. Setting AutoStart here
  repairs a service someone disabled, so the installer's *"service is disabled"* error text
  (`src/install.rs`, around line 1036) and the pre-flight *"service is disabled"* finding and fix
  (`src/preflight.rs`, around lines 186 and 592, which run `sc config` and suggest `sc delete`,
  both refused once locked) are removed.
- **Uninstall** (after the password gate): **lift**, then the existing `remove_service` and the
  rest of `uninstall()`.

**`nestwatch unlock`, the parent's one-command way in:**
- Elevation, then the password gate, then **lift**.
- It records `protection_unlocked` and prints: *"Unlocked. You can now stop or change
  HostHealthService. The lock comes back by itself the next time the service starts, or when you
  run install."*
- Off Windows, it bails.
- It is listed in `print_usage()` as a user command and accepted by `accepts()` with no flags. It
  goes in the README command reference, which `tests/doc_claims.rs` keeps in step.

**Self-check at start-up (the only runtime work):**
- When the service starts (`service::run`, in the Windows-only `src/service.rs`), it reads its own
  permission list once.
- If the lock is not intact, it re-applies it and records `lock_restored`.
- The installer always locks before starting, so this row appears only after someone else lifted
  the lock: `unlock`, `sc sdset`, or a reset.
- Nothing runs after that.

**Advice in the code that the lock makes wrong:**
- **`doctor`'s fix for stalled earned-time checks** (`src/doctor.rs:570`) says `sc stop
  HostHealthService && sc start HostHealthService`. It becomes *"Run `nestwatch unlock`, then
  `sc stop HostHealthService && sc start HostHealthService`; the lock comes back by itself when
  it starts."*
- `doctor.rs:982` (*"Start it with `sc start`"*) stays correct: administrators keep *start*.

**Shutdown is unaffected.** Windows sends the shutdown control itself.

**Verify on the PC before relying on it:**
- *Verified by Microsoft's docs:* the default Administrators entry carries `SERVICE_ALL_ACCESS`,
  `WRITE_DAC` and `WRITE_OWNER`, and a caller without `SERVICE_STOP` gets error 5.
- *Inferred, check on the PC:*
  - SYSTEM keeps its rights under the narrowed Administrators entry.
  - Who owns the service object.
  - What the Services console shows.

### Part 4: `doctor`, audit and dashboard

**`doctor`, *Service* section:**
- Lock intact → ok.
- Default or altered → warn, with *"Run `nestwatch install` (asks for your dashboard password) to
  put the lock back, or just restart the PC."*
- If the permission list cannot be read → warn that `doctor` must run elevated.

**Five new audit tags:**
- `maintenance_refused`
- `recovery_code_used`
- `password_reset`
- `protection_unlocked`
- `lock_restored`

- **Where they go.** All land in the protected `audit.jsonl`. `tests/audit_partition.rs`
  classifies each as `false`:
  - none is reachable from the LAN;
  - the first four need a local administrator at a console;
  - the last is at most one row per service start.
- **How they are written.** Every call site is spelled `audit.record(…)`, with the variable named
  `audit`. The test finds call sites by the tokens `audit` `.record` `(`, and any other spelling is
  silently missed.

**Dashboard.**
- The *Recent access* table renders the five tags with readable labels, in `en`, `nl` and `tr`, in
  parity with `en`.
- The Source column falls back from `e.src_ip` to *"this PC"* for these local events, then `—`.
- No markup expression uses `?.`, `??`, template literals or spread (`tests/markup_csp.rs`).
- No change to `GET /api/usage/today` or its golden files.

### Part 5: Code layout

| File | Platform | Holds |
|---|---|---|
| `src/protection.rs` (new) | all | Gate decision; recovery-code format, normalisation and its file (`recovery.hash`); SDDL constants; `lock_intact` |
| `src/svclock.rs` (new) | Windows | `read_sddl`, `apply_sddl`, `set_auto_start` |
| `src/install.rs` | mixed | `unlock()` (cross-platform shell with `#[cfg]` blocks, like `run_service`); gate calls in `install()` and `uninstall()`; lock and lift calls in `deploy` and `remove_service` |
| `src/service.rs` | Windows | The start-up self-check |
| `src/lib.rs` | all | `"unlock"` dispatch; `accepts()` and `print_usage()` for `unlock` and for `install --forgot-password` |
| `src/config.rs` | all | Nothing new: the recovery hash is not a setting (Part 2) |
| `.cargo/mutants.toml`, `.cargo/mutants-baseline.txt`, `ci.yml` | — | Part 0 |
| `Cargo.toml` | — | The two `windows` features |

### Part 6: Documentation

- **`README.md`:**
  - *Tamper-resistance — and its limits* rewritten for the administrator child;
  - the forgotten-password section (recovery code first, `--forgot-password` second, and what deleting `config.json` resets);
  - `unlock`;
  - `NESTWATCH_CURRENT_PASSWORD`.
- **`docs/SECURITY.md`:** the threat model's administrator line.
- **The installer's closing line:** the *"STANDARD user"* reminder becomes the new, narrower
  promise.
- **`docs/WINDOWS-TESTING.md`:** every item that stops the service (about ten) first runs
  `nestwatch unlock`. The new checks below are added.
- **`CHANGELOG.md`.**
- **`docs/OPEN-FINDINGS.md`:** O111 removed once Part 0 lands.

## Verification

**In CI:**
- **The `src/protection.rs` unit tests:**
  - the gate's allow/refuse table (password, code, wrong, missing hash);
  - code format and normalisation;
  - `lock_intact` on default, locked, reordered and partly loosened SDDL.
- **`tests/cli.rs`:**
  - `unlock` bails off Windows;
  - `install` and `uninstall` refuse a wrong `NESTWATCH_CURRENT_PASSWORD` and accept the right one;
  - a recovery code works once, and then a new one is printed;
  - `install --forgot-password` passes the gate without either secret.
- **The existing guards:** `tests/audit_partition.rs` (five new tags), `tests/doc_claims.rs`,
  `tests/markup_csp.rs`, `tests/mutants_config.rs` and `web/test/app.test.js`.
- **The Windows cross-build clippy** (`--target x86_64-pc-windows-gnu`).

**On the PC** (`docs/WINDOWS-TESTING.md`):
1. A fresh install prints a recovery code; the service is locked; `doctor` is ok, and the Recent
   access table shows **no** `lock_restored` row. Record `sc sdshow` before and after.
2. Services console → Stop → *Access is denied*. Changing the startup type, and `sc delete`, are
   refused too (error 5). Task Manager → End task → back in about 5 s.
3. `nestwatch unlock` with the password → `sc stop` works. `sc start` → the service relocks
   itself, and one `lock_restored` row appears after the `protection_unlocked` row. *This also
   proves SYSTEM was not locked out.*
4. Upgrade with the password → no `lock_restored` row, and locked afterwards. A wrong password →
   refused, nothing changed, one `maintenance_refused` row.
5. Upgrade typing the **recovery code** instead → works, keeps the rules, and prints a new code;
   the old code no longer works.
6. Uninstall with the password → everything gone, zero leftovers.
7. Headless install, uninstall and unlock with `NESTWATCH_CURRENT_PASSWORD`; without it, from a
   non-terminal → a clear refusal, no hang.
8. `install --forgot-password`, knowing neither secret → it asks only for a new password, and then:
   - the new password works; the old one and the old recovery code do not;
   - the phone is signed out, and signs back in by scanning the printed QR;
   - the rules are intact;
   - a new code is printed;
   - one `password_reset` row appears.
9. The refusal message after three wrong passwords names both ways back.
10. Reboot → the service starts locked, with no new row.

## Remaining limits (for the README, stated plainly)

An administrator who looks up how can still:
- lift the lock (`sc sdset`, or `unlock` with a stolen password or code) and stop the service;
- reset the password with `install --forgot-password`. The parent notices, because every device
  is signed out;
- set the registry `Start` value to 4 and reboot;
- boot into Safe Mode;
- edit or delete `config.json`;
- boot another operating system;
- cut the network.

The audit log shows the events it can see:
- refused attempts;
- codes used;
- password resets;
- unlocks;
- a lock found lifted at start-up.

## Left to the builder

- **The exact SDDL strings.** Derive them from `sc sdshow` on the target PC, following Part 3's
  table, then confirm with check 3.
- **The labels and wording** in `nl` and `tr`.
- **The exact survivor lines** added to the baseline in Part 0.

## Later: the guard service (deferred 2026-12-15, for the owner to decide)

Kept so it can be picked up without re-deriving it. **Not part of this build.**

**What it is.** `HostHealthAgent` (*Host Health Agent*, *"Keeps host health monitoring
available."*). It is the same `host-health.exe` with the argument `agent-run`, running as
LocalSystem, AutoStart, with the same lock and restart-on-failure settings.

**What it does.** Every **120 s** (the owner's figure) it checks and repairs `HostHealthService`:
- starts it if stopped;
- restores AutoStart (start-type-only change);
- re-applies the restart settings;
- restores the command line from known values;
- re-applies the lock.

It never stops or deletes the main service. Each repair is one `service_recovered` row, coalesced
by the existing window coalescer in `src/audit.rs` (the type behind `LiveViewAudit`) to at most one
row per 5 minutes, so a stop-loop cannot rotate the protected log.

**One-way.** The main service looks at the agent every **300 s** (the owner's figure) and only
reports *running / stopped / disabled / missing* on the dashboard. It never restarts it. A two-way
restart would need a "stand down" signal for upgrades, and that cannot stay secret in a public
repository.

**Upgrade order.**
1. Lift the agent's lock, set it to Disabled, and stop it. If it will not stop, abort before
   touching the main service.
2. Upgrade the main service as in Part 3.
3. Re-create or update the agent from known values, set AutoStart, start it, and lock it.
4. Agent failures only warn.

**Decided while designing it:**
- Polling, not `NotifyServiceStatusChangeW` (an instant notice that needs an alertable wait and
  re-registration after every callback), to keep it simple.
- Task Manager kills are left to Windows' own 5 s restart and not counted, since they cannot be
  told apart from crashes.

**Costs.** About one more small process (expected a few MB, to be measured), a new Windows-only
module, and the most careful part: install and upgrade ordering.

**Why deferred.** The lock already blocks the casual routes. The guard mainly adds a second hurdle
for someone who has learned to lift a lock, plus a dashboard record of repairs.

**Revisit if** the lock turns out to be lifted in practice. The audit log's `lock_restored` rows
will show whether it is.
