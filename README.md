# Nestwatch

**Screen-time limits, a bedtime curfew and remote control for a child's Windows PC — from any
device on your own home network. No cloud, no accounts, no telemetry, no keylogging.**

[![build](https://github.com/emrecdr/nestwatch/actions/workflows/ci.yml/badge.svg)](https://github.com/emrecdr/nestwatch/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/emrecdr/nestwatch?label=release)](https://github.com/emrecdr/nestwatch/releases/latest)
[![downloads](https://img.shields.io/github/downloads/emrecdr/nestwatch/total?label=downloads)](https://github.com/emrecdr/nestwatch/releases)
[![license](https://img.shields.io/github/license/emrecdr/nestwatch)](LICENSE)

[![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)](#requirements)
[![rust](https://img.shields.io/badge/rust-1.96.0-orange?logo=rust)](rust-toolchain.toml)
[![dependencies audited](https://img.shields.io/badge/dependencies-cargo--deny%20every%20push%20%2B%20weekly-success)](.github/workflows/ci.yml)

**[Install guide →](https://emrecdr.github.io/nestwatch/)** · [Releases](https://github.com/emrecdr/nestwatch/releases/latest) · [Security model](docs/SECURITY.md) · [Known limits](docs/OPEN-FINDINGS.md) · [Remote update](docs/REMOTE-UPDATE.md) · [Off-LAN access](docs/REMOTE-ACCESS.md)

---

## What it is

One self-contained Rust binary. It installs as a background service on the child's PC and serves
a small web dashboard over HTTPS to your phone or laptop **on the same Wi-Fi**. You set a daily
minute budget and a bedtime; it enforces them and shows you what actually happened.

Nothing leaves the house: no account to create, no vendor to trust, no data sent anywhere.
The monitored PC makes no outbound connection at all — it listens, and nothing else.

There are two exceptions, and both are worth stating precisely rather than hiding behind that sentence. The first: the
dashboard has a **"check for a newer version"** button. Pressing it fetches the release list
**from the device you are reading the dashboard on** — your phone or laptop — not from the
child's PC, which still contacts nobody. Nothing is fetched when the page loads, and the check
sends nothing about your household beyond the request itself. Ignore the button and this
software never touches the internet.

The second is yours to switch on, and off by default: under **Check from this PC** on the Integrations
card you can name a check program, which this PC then runs **as your child** on a schedule, with the
session your device forwarded, to ask an integration what he has done today. That program contacts the
integration under his own account; the Nestwatch service itself still contacts nothing. It is
described in [`docs/PLUGIN-SYSTEM.md`](docs/PLUGIN-SYSTEM.md) and in the security model's outbound
section, and a household that names no program is exactly where the sentence above says.

**The two controls that hold** are the daily budget and the curfew — they cannot be dodged by
renaming a file or rebooting. App blocklists are habit-shaping rather than a wall, and the README
says so below rather than letting you find out later.

## Quick start

On the child's PC, from an **elevated** PowerShell:

```powershell
# 1. Download nestwatch.exe + nestwatch.exe.sha256 from the latest release, then verify:
Get-FileHash nestwatch.exe -Algorithm SHA256 | Format-List   # must match the .sha256 file
gh attestation verify nestwatch.exe --repo emrecdr/nestwatch # stronger: proves who built it

# 2. Right-click the .exe -> Properties -> tick "Unblock", then:
.\nestwatch.exe install     # sets the password, makes a TLS cert, prints a QR code

# 3. Scan the QR with your phone. You are in the dashboard, signed in.
nestwatch.exe doctor         # anything wrong? this says what, and how to fix it
```

Full walkthrough, including what to check afterwards: **[the install guide](https://emrecdr.github.io/nestwatch/)**.

## Requirements

- **Windows 10 version 1903 (build 18362) or newer**, or Windows 11, on the managed PC. The
  child's account can be a standard user or an administrator; a standard account is the stronger
  setup — see [Tamper-resistance](#tamper-resistance--and-its-limits).
  <br>The floor is the screen capture: it uses an API that arrived in 1903. Everything else —
  screen-time limits, curfew, blocked apps, per-app limits — runs on older builds, and `install`
  reports the mismatch as a caution rather than refusing. Any Windows 10 still receiving updates
  is well past this.
- Any device with a browser on the same home network, for the parent. The network has to carry
  **IPv4**: the service listens on IPv4 and admits the private IPv4 ranges (and loopback) only, so
  an IPv6-only home network cannot reach it. Ordinary dual-stack networks are fine — the QR hands
  your phone the PC's IPv4 address.
- Nothing else. No runtime to install, no Node, no Python, no service account.

> "Nestwatch" is the parent-facing project name. The service, folders and files the installer
> creates on the managed PC are named plainly and unremarkably instead; `nestwatch.exe doctor`
> lists exactly what is installed and where.

## Features

Everything below is in the dashboard (the child sees only their own page at `/ask`). Verify each
one on the real machine with **[`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md)**.

| | |
|---|---|
| **Daily budget** | Minutes per day, optionally different per weekday. Counts while somebody is signed in and the screen is unlocked, touched or not; locked and signed-out time does not count. Survives reboots, resets at midnight. When spent: lock, shut down, or warn only. |
| **Curfew** | One or more time windows per weekday, **separate from the budget — granting extra screen time does not move bedtime.** Counts down on the child's screen, then shuts down — and re-issues if the shutdown is cancelled. When you want a later night, **Later bedtime tonight** (+15/+30/+60 on the Curfew card) pushes tonight's window back and then hands it straight back; it survives a reboot and needs no undoing. Because the two limits are independent, **each one tells you when the other will override it**: push bedtime back with the day's screen time already spent and it says the PC will still lock anyway; grant screen time during a window and it says bedtime will still shut it down. Neither reports a silent success it cannot deliver. |
| **Warnings** | 15, 5 and 1 minutes before both the budget and bedtime, so the limit is never a surprise. They appear in the bottom right corner of his screen, above other windows but without taking the keyboard, so a game goes on; while a game has the screen to itself they open in the middle instead, because nothing else would be seen. A budget shorter than a threshold never announces it; a mid-day restart doesn't replay warnings; granting extra time re-arms them. Lowering today's limit below what has already been used would skip them all, so the dashboard says so before saving and lets you cancel; a scheduled routine that will start below what has been used is counted down to from fifteen minutes before it starts, and starts on time. An app's own limit, a `*` limit and a group's limit warn the same way while one of their apps is open; a group or `*` limit also names the apps that will close. When the PC's own time (a budget that locks or shuts down, or bedtime) runs out first, only the PC warns; when a group or `*` limit will close an app first, or at the same minute, only that limit warns, not the app's own. |
| **Activity** | What he does on the PC, by **day, week or month**, the way a phone's screen-time view shows it. **Every app he used is listed**, limited or not, heaviest first, with how long it was the window in front; choose one to see it alone, day by day, and — for an app with a limit — how long it counted toward that limit. A week or a month is a bar per day, its height the time the daily limit counted and its colours the period's four heaviest apps, with the day's limit as a dashed line and a marker over any day that went past it; a day is a bar per hour (a day recorded before this view existed has no hours, and says so). Step back through any day, week or month the install still holds, with the change in the daily average against the one before. **Known game portals are badged by name** (now.gg, Poki, CrazyGames and the like) wherever page titles are listed; no badge means nothing was recognised, not that nothing was played. Days the service wasn't running show as **not measured**, never as zero, so a stopped enforcer can't look like a quiet week. **New apps are called out** — anything first used in the day, week or month on screen, with the number of days of history behind the claim. |
| **Asking for more** | The child's page shows them their own day — time left, **their last seven days**, and **how many times the screen was captured today** — and they can ask for more; you approve, for as many minutes as you choose, or deny. A request lasts until midnight, as the minutes you give do; one nobody answered is then deleted. Approving adds the minutes to the whole PC's day, not to one app: a request sent from an app's warning, approved, still leaves that app closing at its own limit, so the requests panel says so and points at that app's **More today** raise. Showing the child their own usage is deliberate rather than incidental: the current research on parental controls finds that tools built around restriction alone do worse than ones that also let a child see and reason about their own use, and the capture count is the same promise the yellow border makes on the desktop — you can always tell when you are being looked at. It shows totals only, never which apps or pages, because that is the parent's view and not a readout to hand the person being measured. The countdown warnings on their desktop carry the address, so they know where to ask — except during a curfew window, where extra time cannot help and offering it would be a promise the tool can't keep. Single-use offline codes cover times you're away or the network is down. |
| **Remote control** | Screenshot the desktop (with live refresh at your choice of 2/5/15s), list and kill running apps, lock the screen, shut down with a warned countdown. Live frames are small and cheap; clicking **Expand** fetches a full-resolution one and keeps it full for as long as the big view is open, so a picture you opened to *read* stays readable. Your click always takes priority over a frame already being fetched. **Windows draws a yellow border around the screen while it is being captured** — the child can see when you are looking. |
| **Say something to him** | A box under the live view puts *your* words on his screen — "dinner in ten minutes" — and tells you whether it was shown or whether nobody is signed in at that PC. It arrives under a heading that names you rather than the system, so he can tell a person from a countdown. It is a nudge, not a note: it sits over whatever he is doing and clears itself after about half a minute. There is no reply — if you want a conversation, this is a poor substitute for one. |
| **App rules** | Blocklist, per-app daily limits, and groups sharing one pool. A name in the blocklist or a limit is **one program**, capitals aside: `Roblox` is `roblox.exe`, which is not the game (`RobloxPlayerBeta.exe`). **A `*` at either end reaches every match**: `*roblox*` covers every program with Roblox in its name and every page in Chrome, Edge, Firefox or Brave whose title or address has it, `roblox*` the ones that start with it and `*roblox` the ones that end with it, and the line under each name shows what it reaches now. **A limit is on the whole day**: one set after an afternoon of play starts from what was played, and saving says so before it closes anything. A group can also take **words**: with `roblox`, any program with Roblox in its name and any page titled with it in front draw from the same hour, and both are closed once it is spent. Words and `*` reach only programs running under the signed-in Windows account (your child's, unless you sign in on that PC yourself), never Nestwatch's own, and not the Windows programs on a built-in list, which is not complete ([`docs/WORDS-IN-GROUPS.md`](docs/WORDS-IN-GROUPS.md)). Habit-shaping, not a wall — see [Not included](#not-included). **More today for one app:** under each limited app or group on the Today card, **+15 / +30 / +60** raises that one limit for today only. Your saved limit is not changed; at midnight the usual limit is back by itself, so there is nothing to remember to set back, and the ✕ beside the raise takes it back sooner (asking first when that would close the program now). He is told again when a raised limit runs out. The daily limit still applies, and you are told when it would end the day first. A program under two limits, its own and a group's say, stops at whichever is used up first. **So after you give time anywhere — here, for the whole PC, by a later bedtime, by approving a request or by saving a higher limit — the dashboard names each limit that would still close an open app before those minutes are used**, with a button that raises it too. |
| **Modes** | Pause the whole rules enforcer with one toggle for a free evening (curfew still applies). Save the current setup as a named routine and reapply with a click. |
| **Routines that run themselves** | A routine can carry a **schedule** — "16:00 to 18:00, Mon–Fri" — and applies itself while that window is open, then hands back to your normal settings when it closes. This is how you say *"games are blocked during homework hour, but the PC stays on"*, which the curfew cannot express: bedtime's only move is to power the machine off. **Nothing is overwritten.** A schedule chooses which settings are in force at each moment rather than writing over your defaults, so your normal rules are still there when the window ends, editing them mid-window is not silently reverted, and there is no timer quietly rewriting your config. **Pause still beats everything** — an install you paused stays paused, even inside a scheduled window — and where two schedules overlap, the one higher in the list wins. Routines you already have keep working exactly as before: no schedule means manual-only, which is what every existing routine loads as. |
| **Integrations** | Apps that earn screen time, which you install and switch off from the dashboard. A paired app reports what your child did — **whether that earns anything, and how much, is decided here, on this PC, per integration** — so a report claiming 999 minutes grants exactly what you configured. An integration you switch off cannot grant at all, in one toggle, without unpairing anything. **Pair the right QR and a lost phone costs you very little.** `nestwatch pair --integration studygo` mints a credential that may add earned time *as that integration* and read today's total back — it cannot change what it earns, grant as you, watch your child's screen, or reach anything else here. The plain `nestwatch pair` QR is the one that signs a *person* in, and that one does hand a device everything you have, so keep it for people. Either way, a device you no longer control is signed out from its own row in **Signed-in devices**; you no longer have to change your password and re-pair the whole house. By default it is data you toggle, never code this machine runs or a server it reaches out to. The one exception is yours to switch on: name a check program under *Check from this PC* and this PC runs it as your child on a schedule, with the session your device forwarded, and judges what it reports by the same rules. **He is told what the check found** — or what the app on your device reported, the same way — on his own screen and in the household's language: once a day when he is short, naming the nearest rung and what clearing it is worth, *every* time practice buys him time, and the moment his practice lifts a gate. The asymmetry is deliberate — announcing every grant is what stops this being a thing that only ever says *not yet*, and rationing the shortfall notice to one a day is what stops a fifteen-minute timer becoming a nag. See [`docs/PLUGIN-SYSTEM.md`](docs/PLUGIN-SYSTEM.md). |
| **Signed-in devices** | Every phone, tablet, computer and paired app currently holding a session, with what it announced itself as, when it first signed in, and whether it is a full dashboard login or an app that can only add earned time. Each row has its own **Sign out**. Before this, ending one session meant changing your control password, which signs out *everything* — so a phone left in a taxi cost you a password change plus re-pairing every other device in the house. |
| **Refused today** | The limits don't only hold — you can see them holding. When the PC's clock is moved to shift the day boundary, when something tries to start the day over and wipe the tally, when a shutdown is cancelled with `shutdown /a`, when a time code is submitted that buys nothing, or when someone types a wrong dashboard password, Nestwatch declines it and now **says so on the dashboard**. Until this, every one of those refusals went to a log file that needs an Administrator console on the child's PC to read — the record existed exactly where you couldn't reach it. The card appears only when there is something to show, which is not most days, and it survives a reboot. It reports **what the tool did, not what anyone meant by it**: a family that really crossed a time zone produces the same count as a clock moved on purpose, so it says "clock change ignored — screen time and bedtime kept using the trusted time" and leaves the intent to you. That wording is why it's safe to show your child too. The time-code row follows the same rule: a child mistyping a code you read out over the phone counts exactly like one working through the possibilities, and the card says only that the code bought no time. So does the password row — your own typo on a phone keyboard counts like anyone else's guess, and the card says only that nobody was let in. |
| **Trust the setup** | `nestwatch doctor` reports whether the service is up, the port listening, the firewall rule right, the network private, the certificate valid, whether this Windows is new enough to take screenshots at all, whether the system drive is encrypted (without which the data directory can be read by booting another operating system), and whether anything is actually being enforced. Every problem prints its fix. |
| **Languages** | Two separate settings, because they answer to different people. **The child's surfaces** — their `/ask` page and every notice that reaches their desktop: the remaining-time countdowns, the warnings before an app's, `*` or group limit, the bedtime warning, the lock warning, the notices when the day's limit is reached and when an app is closed, and the notice Windows shows as it powers the machine off — are set by the parent (`POST /api/language`) in **English, Dutch or Turkish**. Not detected from the browser: `Accept-Language` is set in the child's own browser, and the child does not get to choose the language of the notice telling them what is being watched. **The dashboard** has its own switch in the header, in the same three languages, kept in `localStorage` on the device you are reading it from — so two parents on two phones can differ, and neither changes a word of what the child is told. Both default to English. **The child's side is all-or-nothing by construction**: the Rust half will not compile until every child-facing message function answers for it, and two test guards discover the string tables rather than naming them, so a half-translated table fails instead of shipping. **The dashboard is not finished**: every key in its tables is answered in all three languages, but the buttons, most of the help text and the screen-reader labels are still written into its page in English, as are some sentences it builds — each one listed by a test, so that list can only shrink. |
| **Take your data with you** | `GET /api/export` returns every screen-time rollup this install still holds, as a downloadable JSON file. Verbatim — nothing reconciled, nothing filtered — so it can be checked against what the dashboard shows rather than merely believed. It is the copy to take before `uninstall --purge`, which deletes all of it and cannot be undone. **History has a ceiling.** The fact: each log keeps two generations of 2 MiB, and rotation deletes the older one — there is no retention setting, and nothing warns you when the oldest days fall off. How long that takes is **not** a property of the tool; it depends on how many apps and pages your child uses in a day, because that is what sets the size of a daily row. Modelled across both generations, two independent estimates agreed on the shape and differed by ~40% on the assumed name lengths: order of **decades** for light use, and **roughly two to three years** for a child hitting the 40-page cap every day. Treat those as a range, not a number. |
| **Visibility** | Today's usage with per-app bars — and, where the watcher is running, which apps were actually *in front* today and what the browser was showing, refreshed about once a minute rather than waiting for tomorrow's summary. Plus usage history and an access log of logins with source IP. |

**Resists clock tampering.** Changing the PC's time zone — which Windows lets a standard user do
with no prompt — cannot reset the day's tally or move the curfew window. Real daylight-saving
changes are still followed.

## How it works

One binary. On Windows it installs as a **SYSTEM service** (Session 0) that serves the web
UI + JSON API over self-signed HTTPS and runs two background enforcers — **curfew** and the
**usage rules** (screen-time budget, app blocklist, per-app limits). Because Session 0 has no
desktop, **screenshots and screen-lock are delegated to a short-lived helper** launched into
the interactive user session. Per-app *foreground* time needs a second helper that **stays
running** for the length of your child's session — a desktop-scoped Windows hook cannot be
installed from Session 0 at all, so this one is forced by the platform rather than chosen; it
reports over a pipe and decides nothing (see
[FOREGROUND-TRACKING.md](docs/FOREGROUND-TRACKING.md)). All OS access sits behind a
`SystemControl` trait, so the whole app also builds, runs, and is tested on macOS/Linux via a
`FakeControl`.

```
Browser (LAN) ──HTTPS──> SYSTEM service (Session 0) ── axum ── auth (argon2 + session)
                          │  ├─ curfew enforcer  (window/day → 15/5/1-min warnings → shutdown)
                          │  ├─ rules enforcer   (screen-time budget / blocklist / app limits;
                          │  │                     counts active use only, 15/5/1-min warnings
                          │  │                     → kill · lock · shutdown)
                          │  ├─ processes / kill / shutdown         [direct, Session 0 OK]
                          │  ├─ screenshot + lock ─→ helper in user session (WTSQueryUserToken +
                          │  │                        CreateProcessAsUserW) ─→ xcap ─→ JPEG
                          │  └─ foreground watcher ─→ RESIDENT helper in the child's session
                          │                           (SetWinEventHook + 5s poll) ─→ JSONL ─→ pipe
                          └─ SystemControl trait ─→ ServiceControl │ WindowsControl │ FakeControl
```

| Layer | Crates |
|---|---|
| Web / TLS | axum 0.8, axum-server 0.9, rustls 0.23 (**ring** provider), tower-sessions 0.15 |
| Assets | rust-embed 8 (embeds `assets/`) |
| Auth | argon2 0.6 (Argon2id) |
| OS ops | xcap 0.9 (screen, Windows-only dep), sysinfo 0.39 (processes), `shutdown /s` (power), `rundll32 …LockWorkStation` (lock) |
| Session | `WTSQuerySessionInformation` (is the child signed in, and is the screen locked — screen time counts while it is unlocked), a helper window in the corner of the child's screen (the "time's almost up" warning), with `WTSSendMessage` when that cannot open |
| Service / FFI | windows-service 0.8, windows 0.62 (WTS + CreateProcessAsUser) |
| Time | chrono 0.4 (local-time curfew windows + daily screen-time reset) |
| Cert | rcgen 0.14 |
| UI | Alpine.js 3.16 **CSP build**, Tailwind CSS v4.3, daisyUI 5.7 (built to `assets/app.css`). The CSP build is what lets `script-src` be `'self'` alone — no `'unsafe-inline'`, no `'unsafe-eval'`. Follows the viewing device's light/dark setting, with a switch to override it. |

## Tamper-resistance — and its limits

Your child can be a **local administrator** — many families need that for games and school
software — and the ordinary ways of closing Nestwatch are still refused:

| How someone might try | What happens |
|---|---|
| Task Manager → End task | The service is back within about 5 seconds. |
| Services → **Stop**, or setting it to Disabled | *Access is denied*, even to an administrator: the service is **locked**. |
| `nestwatch uninstall` | Asks for your dashboard password or your recovery code first. |
| `nestwatch install` over the existing setup | Asks for your password or recovery code first. `install --forgot-password` works without either, but signs every device out — so you notice. |

- **The lock.** The service's own permission list lets nobody but Windows itself (SYSTEM) stop,
  pause or reconfigure it, and nobody at all delete it. Administrators keep two rights: to start
  it, and to change that list — the guaranteed way back, which `nestwatch unlock` uses after asking
  for your password. The service puts the lock back on itself every time it starts, so nothing has
  to remember to.
- **What is seen.** A refused password at the PC, a used recovery code, a password reset, an
  unlock, and a lock the service found lifted each leave a row in **Recent access** on the
  dashboard, with *This PC* as the source.
- The binary lives in `C:\Program Files\HostHealth\` and the config, cert, and logs in
  `C:\ProgramData\HostHealth\`, both ACL-hardened to SYSTEM + Administrators only — a standard
  user can't read the password hash / TLS key / audit + usage logs, or delete the files *while
  Windows is running*. See the third hard limit below for where that stops.
- Low-profile service name; no window or tray icon.

**What it does not stop (stated honestly).** This raises the bar against an administrator who is
not determined. One who looks up how can still:
- lift the lock (`sc sdset`, or `nestwatch unlock` with a password or code they have seen) and
  stop the service;
- reset the password with `install --forgot-password` — you notice, because every device is
  signed out;
- set the service's `Start` value in the registry to 4 and reboot;
- boot into Safe Mode, where nothing of Nestwatch runs;
- edit or delete `config.json`, which changes or resets the rules;
- boot another operating system (the file-permissions limit below);
- cut the network.

The source is public, so none of this rests on a secret other than your own password and recovery
code. No software-only tool can fully resist an administrator; if a standard account works for
your child, it is still the stronger setup.

**Hard limits:**
- This intentionally does **not** use rootkit/process-hiding techniques — those trip
  antivirus and destabilize the machine. The service is visible in Task Manager; it just
  can't be stopped without admin rights.
- **The file permissions end where Windows does.** Every "locked to SYSTEM + Administrators"
  claim above describes Windows adjudicating access, which it can only do while it is the
  operating system running. Booting the PC from a USB stick reads the whole data directory
  directly — including the TLS private key, after which an impostor dashboard on your network
  can show the very fingerprint you were told to check. Encrypting the system drive is what
  closes this; `nestwatch doctor` now checks whether yours is and says so either way.

## Security

The goal is simple: **only the parent, from a device on the home LAN, can reach the controls,
and every access is logged.** In addition to the tamper-resistance above, that means:

- **Two network gates** — the Windows Firewall rule (LocalSubnet only, checked at install)
  *and* an app-layer allowlist that rejects any off-LAN client, so a missing firewall rule
  doesn't equal exposure.
- **Per-device login throttling** — a stranger spamming wrong passwords throttles only their own
  device, never locks the parent out, and a program on the PC cannot get round it by switching
  between the PC's internal addresses. Wrong passwords show on the *Refused today* card.
- **An origin check on every request** — the login cookie alone can't tell this dashboard apart
  from a page served on a *different port of the same PC*, which your child can do. Requests are
  checked against the browser's own report of where they came from, so such a page can't operate
  the controls. Links, bookmarks and the pairing QR still work normally.
- **HTTPS with a verifiable fingerprint**, strict browser security headers, and Argon2id
  password hashing.
- **An access log** — logins (with source IP) and sensitive actions are recorded and shown in
  the dashboard's *Recent access* panel, so an unfamiliar sign-in is visible.

See [`docs/SECURITY.md`](docs/SECURITY.md) for the full threat model, the trust boundaries, and
how to verify your install.

## Build

```bash
# 1) Build the UI CSS (build-time only; no runtime Node dependency)
cd web && npm install && npm run build && cd ..

# 2a) Build for the host (dev)
cargo build --release

# 2b) Build the real Windows .exe — via CI (recommended) or cross-compile:
#     CI: .github/workflows/ci.yml, windows-latest job -> nestwatch.exe artifact
#     Cross from macOS (needs: rustup target add x86_64-pc-windows-gnu; brew install mingw-w64):
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo build --release --target x86_64-pc-windows-gnu
```

**Checking the Windows-only code from macOS/Linux.** Most of this crate builds and tests
anywhere, but everything behind `#[cfg(windows)]` — the service, the session helper, the ACL and
firewall work — is invisible to a host-target build. Run this before every commit that touches it;
it compiles all of it, including the test targets, without needing a Windows machine:

```bash
# Separate target dir: sharing one with the host build makes both rebuild from scratch each time.
CARGO_TARGET_DIR=target/win-cross \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings
```

`--all-targets` is the point — a plain `build` skips the test code, which is where most
`#[cfg(windows)]` breakage actually shows up. Note what this does **not** prove: that the code
*links* says nothing about privileges, ACLs, WTS session state, service-control semantics, or
timing. Every serious bug this project has had lived in exactly that gap, which is what
[`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md) exists for.

You download and run **`nestwatch.exe`** — it's the same binary that `install` copies to
`C:\Program Files\HostHealth\host-health.exe` (the bland on-disk name) on the target.

**Releases:** push a tag (`git tag vX.Y.Z && git push --tags`) and `.github/workflows/release.yml`
builds `nestwatch.exe` + a SHA-256 and attaches them to a GitHub Release. See
[`CHANGELOG.md`](CHANGELOG.md) for what's in each version.

## First run

The [install guide](https://emrecdr.github.io/nestwatch/) is the step-by-step version, written to
be read on a phone while you stand at the PC. The short form is in [Quick start](#quick-start)
above.

Afterwards, work through **[`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md)** on the real
machine. It opens with a short list that takes about fifteen minutes and is worth more than the
rest of the file combined — several things here (the screen helper, the ACLs, the firewall rule,
the origin check in a real browser) can only be verified there.

### If you forget the password

There is no reset link and no recovery email — there is no account and no vendor, which is the
point. There are **two ways back**, both from an elevated console on the child's PC, and neither
depends on the other:

1. **Your recovery code.** The first `install` prints one at the very end —
   `Recovery code: XXXX-XXXX-XXXX-XXXX`. Write it down and keep it where your child cannot reach
   it. Type it wherever you are asked for your current password (`install`, `uninstall`,
   `unlock`); case, dashes and spaces do not matter, and `O`, `I` and `L` are read as `0`, `1` and
   `1`. It works **once**: the run that uses it prints a new one at once.

   ```powershell
   .\nestwatch.exe install     # type the recovery code when asked for the current password
   ```

2. **`install --forgot-password`**, when you have neither. It asks only for a new password. Your
   settings and certificate stay, **every device is signed out** (sign back in by scanning the QR
   it prints), a new recovery code is printed, and Recent access records the reset. Signing
   everyone out is deliberate: anyone at the PC can take this route, and this way you notice.

   ```powershell
   .\nestwatch.exe install --forgot-password
   ```

Deleting `config.json` and reinstalling also gets you in, but it resets your rules: that is a
limit of the design (see [Tamper-resistance](#tamper-resistance--and-its-limits)), not a route.

A reinstall that passed the question keeps your curfew, screen-time rules, app limits, routines and
granted extra time (`install` merges over the existing settings), and reuses the TLS certificate as
long as it still covers the machine — so **devices you have already paired will not warn again**,
and you do not need to re-pair them. Press Enter when it asks for a new password to keep the one you
have; typing one changes *only* the password, and devices already signed in stay signed in. If what
you want is to end someone else's access, sign that device out from **Signed-in devices**, or change
the password from the dashboard, which signs every other device out — or run `install
--revoke-sessions`, which sets the new password and signs every device out in one go. Either way,
`install` tells you how many devices are still signed in when it finishes, so you can decide with
the number in front of you.

Two things worth knowing before you need this. Both ways back require being **at the PC, with an
administrator account** — so neither is something you can do from a hotel. And you will type this
password about once a month per device: a session lasts through 30 days of inactivity, **and**
ends a month after it began however often you use it. Put it in a password manager at install
time.

## Command reference

```powershell
nestwatch.exe install     # password + TLS cert; copies binary, registers & starts the
                          # SYSTEM service, hardens ACLs; prints a QR to pair your phone
nestwatch.exe doctor      # check the install; report anything wrong and how to fix it
#                           (including if this binary is newer than the installed service)
nestwatch.exe pair        # print a fresh QR to sign in another phone/laptop
nestwatch.exe pair --integration studygo
                          # a QR for an app that may only add earned time as that name
nestwatch.exe fingerprint # re-print the TLS cert SHA-256 (to verify a new device later)
nestwatch.exe uninstall   # remove service, firewall rule and files; --purge also removes data
nestwatch.exe unlock      # let you stop or change the service (asks for your password);
                          # it locks again by itself the next time the service starts
nestwatch.exe version     # print this build's version (also --version / -V)
nestwatch.exe remote-setup # print a script that enables remote admin (--off to undo)

# install also accepts:
#   --port <N>        listen on a different port
#   --fix             apply pre-flight fixes without asking (for a headless install,
#                     where nobody is at the console to answer the prompt)
#   --reset-config    replace an unreadable config.json (install refuses otherwise, rather
#                     than silently resetting your curfew, rules and routines)
#   --new-cert        reissue the TLS certificate. Normally unnecessary: install reuses the
#                     existing one whenever it still covers this machine, precisely so a
#                     routine upgrade does NOT make every paired device warn again. Reach
#                     for this when the PC's addresses have changed, or when you want a
#                     fresh key — and expect to accept the warning once more on each device.
#   --revoke-sessions also sign every device out. By default a new password changes only the
#                     password and devices already signed in stay signed in — right when you
#                     simply forgot it. Use this when someone else may know the old one.
#                     install tells you how many devices are still signed in either way.
#   --forgot-password set a new password without knowing the old one. Your settings stay;
#                     every device is signed out and a new recovery code is printed.
#                     See "If you forget the password" above.
```

- **`install` checks everything first.** Before it changes anything — and before it asks you to
  choose a password — it verifies the port is free, the Windows tools it needs are present, no leftover
  service is mid-deletion, the file isn't still marked as downloaded-from-the-internet,
  and the network is Private rather than Public. Anything that would stop the install is reported
  with nothing yet touched; anything that merely affects the result is reported and it continues.
  Where it can fix something itself it offers to, one at a time, defaulting to no.

- `install` copies the binary to `C:\Program Files\HostHealth\host-health.exe` and registers
  the auto-start, auto-restart LocalSystem service `HostHealthService`, locked (see
  [Tamper-resistance](#tamper-resistance--and-its-limits)). Re-running it updates in place and
  preserves your port, curfew, and rules; over an existing setup it first asks for your current
  password or recovery code. After the password, Enter keeps it; after the recovery code you choose
  a new one.
- `uninstall` removes **everything** `install` put on the machine: the service, the firewall rule,
  the binary directory, and any resident helper still running in a signed-in session (which holds
  the binary open, and was why an uninstall used to leave it behind). It then **checks** that each
  is actually gone and **fails, naming what remains**, rather than reporting success on a partial
  removal — you should never walk away believing the controls are gone while a service is still
  running. Your settings, certificate and history stay unless you add `--purge`, which is
  irreversible: it deletes the whole data directory, including every day of recorded screen
  time, the pending time requests, the certificate your devices already trust, and your password and
  recovery code.
- **Upgrading from a build older than this one: re-run `install` once.** What stops a time-zone
  change from resetting the day's screen time (or moving the curfew window) is recorded *at install
  time* — both the UTC offset and, since this version, **which time zone the machine is in**. An
  install upgraded in place has neither, and falls back to plain local time; one upgraded from a
  version before the zone was recorded keeps the older, weaker offset-only check. Re-running
  `install` records both. Do the same if the PC genuinely moves to another time zone.
  <br>Worth doing rather than skipping: the offset-only check could be walked an hour in winter and
  **two hours in summer** by picking a different time zone, which is enough to push a 21:00 curfew
  to 23:00 every night. Comparing the zone itself closes that. See
  [`docs/SECURITY.md`](docs/SECURITY.md#resisting-the-childs-own-privileges).
- Silent install: set `NESTWATCH_PASSWORD` to skip the interactive prompt. Over an existing
  setup, also set `NESTWATCH_CURRENT_PASSWORD` to your current password or recovery code — the same
  variable answers `uninstall` and `unlock`. Without it and with no console to ask on, they refuse
  at once rather than wait. A headless first install prints the recovery code in its output, so
  read it from wherever that output goes.
- **Updating without going to the PC:** [`docs/REMOTE-UPDATE.md`](docs/REMOTE-UPDATE.md) — how to
  do it over the network safely, why the usual advice for home networks is unsafe here, and why
  there is no auto-updater.
- `nestwatch.exe run` (interactive, no service) and `nestwatch.exe helper --capture <path>`
  also exist — the latter is what the service invokes in the user session for screenshots.

Config/cert live in `C:\ProgramData\HostHealth` (Windows) / `~/.config/nestwatch` (dev).

## Develop / test

On macOS or Linux the app uses `FakeControl` (synthetic processes, placeholder screenshot,
no-op shutdown), so you can run and click through everything:

```bash
cd web && npm ci && npm run build && cd ..   # once: compiles assets/app.css, which is gitignored
NESTWATCH_PASSWORD=dev-password cargo run -- install   # 8+ chars, or install refuses
cargo run -- run        # https://localhost:8443
cargo test              # unit + HTTP integration tests (run on any OS; on Windows, elevated)
cd web && npm test      # the dashboard's own logic (node:test, no framework installed)
cd web && npm run mutate -- --mutate assets/app.js:120-160   # mutation-test lines you changed
```

Skip the CSS build and the UI serves unstyled — `build.rs` warns, it is not an error. It also
warns when `assets/app.css` is older than the markup, the scripts, or `web/package-lock.json`,
because all four are inputs to it.

**Verification status**, in three tiers — worth stating precisely, because the middle one is
easy to under-use:

1. **Cross-platform core** (auth, routing, curfew logic + enforcement, handlers) — unit and
   integration tested, and verified live on macOS via `FakeControl`. The dashboard's own logic
   (version comparison, enforcement-staleness, chart heights, shared formatting) is covered by
   `web/test/`, which CI runs on both Linux and Windows. Its DOM and network paths are **not**
   covered — the bugs found by opening the page in a browser were all in that half.
2. **Windows code that needs no privileges** — genuinely *executed* on real Windows. CI runs
   `cargo test --all-targets` on a `windows-latest` runner, so a `#[cfg(windows)] #[test]` runs
   there on every push. That is stronger than the cross-compile check below, and anything that
   can be tested this way should be: `tests/spawn_paths.rs` uses it to confirm every system
   binary the code asks for actually exists.
**Typecheck the Windows-only code before pushing.** Most of `install.rs`, `doctor.rs`,
`session.rs` and `control/windows.rs` sits behind `#[cfg(windows)]`, so a host build never
compiles it and neither does host clippy — four separate breakages reached CI this way in one
sitting, each invisible locally. One command prevents all of them:

```bash
rustup target add x86_64-pc-windows-gnu     # once; needs `brew install mingw-w64` for ring's C
cargo check --target x86_64-pc-windows-gnu  # then, before every push that touches cfg(windows)
```

It typechecks the real code — verified by reintroducing a known breakage, which the host check
passed and this one caught. Use rustup's `cargo`, not a distro or Homebrew one: those ignore
`rust-toolchain.toml`, and the pinned toolchain is where the target is installed (`build.rs`
warns if the compiler and the pin disagree).

3. **Everything else Windows-only** — the SYSTEM service, the `CreateProcessAsUser` session
   helper, ACL hardening, WTS session state, SCM restart semantics, and recovery-mode boot
   paths. These are
   compile- and link-verified via the Windows target, and their **runtime behavior must be
   verified on an actual machine**: see [`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md).
   Every serious bug this project has had lived in this tier.

**Where the current release stands.** `v0.16.0` (2027-01-01) is the newest published release. After
you give more time it names any other limit that still closes an open app, with a button to raise
it, and it shows messages in the bottom right corner of his screen instead of the middle. `v0.15.0`
(2026-12-31) lets you choose how many minutes to give when you approve a request. `v0.14.3`
(2026-12-29) ends a request for more time at midnight and deletes it, puts Approve and Deny in sight
on a phone, and has the child's page say where a request stands. `v0.14.2` (2026-12-22) counts a
video nobody touches toward a limit on its page, makes faint and coloured text readable in both
themes, and puts waiting requests and *Today's screen time* at the top of the dashboard. `v0.14.1`,
of the same day, lets you keep your password with Enter when you update, replaces a recovery code
the moment it is used, finishes an interrupted `install --forgot-password`, and has the service put
its lock back in two more cases; a warning now says the minutes there are. `v0.14.0` (2026-12-17)
shows what he does on the PC by day, week and month on a new **Activity** card, which replaces the
Screen time card. It locks the service, so a child who is a Windows administrator cannot simply stop
or remove it, and asks for your dashboard password, or the one-time recovery code `install` prints,
before an existing setup is changed or removed; `install --forgot-password` is the way back with
neither. And an app's own limit, a `*` limit and a group now warn at 15, 5 and 1 minutes before they
close an app. `v0.13.0` (2026-12-01) gave one app or one group extra time for today only, from its
row on the Today card: your saved limit is not changed, and at midnight the usual one is back by
itself. `v0.12.1` (2026-11-18) stopped an injected `<style>` element applying on the dashboard and
published the certificate-renewal threshold the phone app warns at; the rest is `v0.12.0`'s, of the
same day. A name in the blocklist or a per-app limit can now reach every match: `*roblox*` covers
every program with Roblox in its name and every browser page that has it, while a name without a `*`
is still one program, and the line under each name shows what it reaches. A limit set after the play
counts the play, and saving one that is already used up asks first. A scheduled routine that will
start below what has been used is counted down to; pausing the rules past midnight no longer locks
the PC the next morning; undoing a later bedtime keeps its warning; `doctor` no longer calls the
clock anchored when it is not; and the screen-time report no longer pays for all of history.
`v0.11.1` moved a password-hashing library past an advisory. `v0.11.0` gave app groups words, so one
limit covers a game in its app and in the browser, asked before lowering today's limit below what
has been used, showed wrong passwords on *Refused today*, and counted the PC as one device to the
password lockout. `v0.10.0` gave the practice gate to the integration rather than to your daily
limit; `v0.8.0` is the one that lets this PC ask an integration what your child has done — the
second of the two exceptions named at the top of this file, under **Check from this PC** on the
Integrations card, and nothing here changes it.

**`v0.14.0` adds Windows-only code, the first since `v0.11.0`.** Measured with `git diff
v0.13.0..v0.14.0` rather than asserted: a new module that compiles only on Windows, `svclock.rs`
(264 lines), reads, sets and lifts the service's own permission list; `service.rs` puts that lock
back each time the service starts; and Windows-only parts of `install`, `uninstall`, `unlock` and
`doctor` call it. Which permissions the lock keeps, and the check that reads them back, live in
`protection.rs`, which builds and is tested on every platform. §H16 of the checklist covers it, and
was run on a Windows PC after the release: reported working on 2026-12-22. `v0.14.1` adds no
Windows-only code, but changes what three of that section's items check, so they are worth doing
again. `v0.14.2` changes one module that compiles only on Windows, `watcher.rs`: which of its timers
stop for an absent user is now decided in `foreground.rs`, which is tested on every platform. §H18
covers it on the PC. `v0.14.3` adds no Windows-only code: requests end at midnight and their rows
are deleted in code every platform runs and tests, and §H19 checks it in the PC's own data folder.
`v0.15.0` adds none either, but a test: the Windows runner deletes old rows inside a folder locked as
`install` locks that one.

**`v0.16.0` adds Windows-only code, the first since `v0.14.0`.** Measured with `git diff
v0.15.0..v0.16.0` rather than asserted: a new module that compiles only on Windows,
`notice/window.rs` (359 lines before its test), opens the message window and draws it, and
`session.rs` starts it in the child's session and falls back to the old message box. Where a message
goes, how it is handed over and how long it may take live in `notice.rs`, which is tested on every
platform. The window has run under Wine and its test runs on the Windows runner; the service opening
it on a real PC is §H20's to show.

**`v0.12.0` adds no Windows-only code, nor do `v0.12.1` and `v0.13.0`, and `v0.12.0` leans harder on
what `v0.11.0` added.** Measured with `git diff v0.11.1..v0.12.0` rather than asserted: of the 3,384
lines added under `src/`, none sits in a module that compiles only on Windows or in a
`#[cfg(windows)]` item of a shared file. What changed is how often `v0.11.0`'s owner check runs.
That one `WTSEnumerateProcessesExW` snapshot, with each process's owner compared against the
signed-in account, decides what a word or a `*` may count or close, so that it can only reach what
your child could close himself in Task Manager; it is now taken on every check while somebody is at
the PC, because it is also how the service keeps the day's running time that a limit set later
starts from. It has never run on a Windows PC; §D2b, §H12 and §H14 of the checklist are where to
start.

**Tiers 1 and 2 are green and tier 3 is almost all unrun**, as it has been for every release from
`v0.5.0` on: section H of the checklist carries 107 items across §H1–§H20, words on app groups
brought seven more in §D2b, the owner check among them, and only §H16, the service lock, has been
reported run on a Windows machine. No box anywhere in that file has ever been ticked in a commit.
That is stated here rather than only in the changelog, because tier 3 is the tier the sentence above
says every serious bug has lived in, and a reader deciding whether to install this is entitled to
know which tier the newest features sit in. Which features those items cover, and what each release
added, is told in section H of [`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md).

Design problems that are known, judged real, and deliberately not scheduled are written down in
[`docs/OPEN-FINDINGS.md`](docs/OPEN-FINDINGS.md), along with the things reviews suggested that were
weighed and declined — so neither has to be rediscovered.

## Not included

- **Keylogging / covert monitoring** — never. This is overt parental control, not spyware.
- **Off-LAN access** — **nothing is built yet**, so today you must be on the home network. The
  supported shape has been decided: a VPN terminated on your *router*, which puts your phone on
  the home subnet so the app-layer allowlist sees an ordinary LAN client. That allowlist admits
  RFC1918 (`10/8`, `172.16/12`, `192.168/16`) plus loopback and nothing else, so a tunnel that
  gives you an address outside those ranges still gets a `403` even though the tunnel itself is
  fine — the allowlist failing closed, not a bug. **[docs/REMOTE-ACCESS.md](docs/REMOTE-ACCESS.md)**
  covers the two prerequisites that can rule it out before you start, which arrangements work,
  which ones quietly don't, and what each costs. Short version: give yourself a way in, never give
  the monitored PC a way out.
- **Live screen streaming** and a **multi-machine hub** — not built. The `SystemControl` trait
  leaves room to add streaming later without touching the web layer.
- **More than one child on the same PC** — not supported, and this is a shape rather than a gap.
  There is one daily budget, one curfew and one set of app rules per install, because nothing in
  the stored configuration has a *person* in it. So two children sharing a PC share one budget and
  the first to use it spends the second's evening, and your own account on that PC draws down your
  child's screen time while you do the taxes. One managed child per PC is the design; if two
  children share a machine, give them separate Windows accounts and know that the limits still
  apply to the machine, not to whoever is signed in.
  <br>This is called out here rather than left to be discovered because the failure is quiet: the
  budget is not wrong, it is measuring something other than what you assumed, and it looks exactly
  like a child who used more than they say. Reporting has the same boundary — see
  [`docs/DECLINED-OPTIONS.md`](docs/DECLINED-OPTIONS.md), raised as `O6`.
- **Web/content filtering** — not built, and not planned in the blocking sense. There is code to
  break browser time out by **page title** — what a tab was called — but see the warning below
  before relying on it. It records no addresses and builds no browsing history; getting the actual
  domains would mean changing your children's browser DNS settings, and
  **[docs/FOREGROUND-TRACKING.md](docs/FOREGROUND-TRACKING.md)** records why that was declined.
  The one thing it can do beyond reporting is serve **words on an app group**: a page in front whose
  title contains the word counts against the group's time, touched or not, so a video left to play
  counts to its end, and once that time is spent the browser
  showing it is closed — the whole browser, every tab. A site whose title lacks the word, or a
  browser other than Edge, Chrome, Firefox and Brave, is not caught; your browser's own site
  blocklist is the tool for named sites. Matching the address bar too is designed and waits on a
  measurement on your PC ([`docs/WORDS-IN-GROUPS.md`](docs/WORDS-IN-GROUPS.md), Phase 0).
- **Foreground-app-aware *limits*** (e.g. "earn time in a learning app") — limits count an app while
  it is **running**, on purpose: a game left idling in the background would otherwise stop consuming
  its limit. Focused time is measured *for the report only* and never decides when the PC locks —
  the helper that measures it runs as your child, so its figures are your child's to influence.
  **[docs/FOREGROUND-TRACKING.md](docs/FOREGROUND-TRACKING.md)** records the reasoning. The one
  exception is a word on an app group: a matching page in front *adds* to that group's time, which
  can only spend your child's own time faster.
  <br>**A word reaches only the signed-in account's programs** — your child's, unless you sign in on
  that PC yourself, in which case it acts on yours, as screen time counts your use. A word matches
  far more than an exact name, so `win` would otherwise reach Windows processes whose closing stops
  the PC; it never reaches those, nor Nestwatch's own. That account also runs a few programs of
  Windows' own (`sihost.exe`, `svchost.exe`): a built-in list keeps words away from those, along
  with the check programs on the Integrations card, but the list cannot be complete — so use the
  name of the game, and check what the dashboard lists under the field, which it asks of the
  service itself, before you save. Separate words with commas: a space is part of a word, and
  Nestwatch refuses it. Renaming a program file escapes a word just as it escapes a listed name.
- ⚠️ **Focused-time and page-title measurement has never run on a real machine.** It is written, it
  compiles, and its arithmetic is tested — but the half that talks to Windows has not executed once,
  here or anywhere. **Until you have worked through §D2 of
  [`docs/WINDOWS-TESTING.md`](docs/WINDOWS-TESTING.md), treat those two columns as unproven.**
  This is called out here rather than left to the design notes because the failure is quiet: if the
  watcher does not run on your PC, the focused and browser columns are simply empty — which looks
  exactly like a child who used no browser, rather than like a feature that did not start. Words on
  an app group lean on it too: without the watcher, pages count for nothing, while programs whose
  names match still do. Nothing else is affected: screen-time totals, curfew, and every other limit
  work as they always have.
- **Notifications while you're away from home** — not possible here, and structurally rather than
  for want of work: a notification that reaches you outside the house needs a server outside the
  house, which is the one thing this design refuses. The dashboard is a web page and on a phone it
  stays one.
  <br>**A native client does exist**, and this section used to say it didn't.
  [nestwatch-mobile](https://github.com/emrecdr/nestwatch-mobile) is a Flutter app for Android and
  iOS that **pins this install's certificate** rather than asking you to click through a browser
  warning. Calibrate it honestly: it is a completed walking skeleton, each step proven against a
  live server, with an installable APK and a CI job that runs this repo's golden-file contract
  against it — but **no tagged release**. Buildable, not shipped. What a native client buys and
  what it cannot is **[docs/MOBILE-APP.md](docs/MOBILE-APP.md)**; the cost it does carry is a
  second interface to keep in step with this one, forever.
  <br>Worth knowing before reading the security model, because one decision there depends on it:
  `security::require_same_origin` deliberately declines OWASP's recommendation to fail closed when
  a request carries neither `Origin` nor fetch metadata — **that client is one of those requests**.
  Read as "there is no app", the exemption looks like it protects nothing but `curl`.
