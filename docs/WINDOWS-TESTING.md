# On-device Windows test checklist

The cross-platform logic is covered by automated tests, and CI runs the Windows tests on a real
`windows-latest` runner. This checklist covers what neither can reach: behaviour that needs
**privileges, a logged-in user, or the machine's own configuration**. That means the SYSTEM
service and SCM restart behaviour, the `CreateProcessAsUser` session helper, ACL hardening, the
firewall rule and network profile, WTS session state, recovery-mode boot paths — and the
handful of things that
depend on a **real browser** rather than a test client, such as the origin check in §C.

Run through it once on his PC after installing.

## Short on time? Do these nine first

The full list is 285 items, which is why it keeps not happening. These nine are the ones whose
answers change what you'd do next — about fifteen minutes, and worth more than the rest combined.
Each links to its full entry below.

1. **Is his account an administrator?** (§0) — `net localgroup Administrators`. A standard account
   is still the stronger setup. If he is listed, the service lock and the password gate are what
   keep Nestwatch running, so do §H16 next, and read the README's *Tamper-resistance* limits for
   what an administrator who looks up how can still undo.
2. **The question in the private operational notes.** It decides whether a reboot bypasses
   everything here. If the answer is bad, one install-time change fixes it — and nothing else on
   this list matters until you know.
3. **Screenshot returns the live desktop, not a black image** (§D) — the single hardest piece of
   the whole system to get right, and the one most likely to be broken by a Windows update.
4. **A game in exclusive fullscreen is captured, not black** (§D1a) — the capture backend was
   replaced for exactly this. The old one returned black, and the child could select that failure
   from the game's own display settings with no prompt and no admin right. An ordinary desktop
   captures fine either way, so nothing else on this list distinguishes the two backends. One
   game, one setting, thirty seconds.
5. **Lock actually locks the screen** (§D) — same mechanism as the screenshot, opposite direction.
   If screenshots work and lock doesn't, that narrows the fault sharply.
6. **He cannot stop the service or read the data directory** (§B) — two commands as him. This is
   the tamper-resistance claim; everything else assumes it holds.
7. **A blocked app still gets killed** (§E5) — the enforcer's process scan was rewritten to stop
   gathering four things it threw away, and that code has never executed anywhere. If it returns a
   short list, blocked apps quietly survive and the dashboard looks perfectly normal. One app, thirty
   seconds.
8. **Every dashboard card still works from a real browser** (§C) — the origin check
   fails *silently*, as buttons that do nothing rather than an error. A test client cannot catch
   this; only a browser can.
9. **A day the PC was off shows as "not measured", not as a zero** (§D) — if those two states
   look alike, a stopped enforcer reads exactly like a well-behaved week, which is the failure the
   feature exists to prevent. The chart *has* now been seen rendered, in Chrome on macOS with
   seeded data covering all three states — which is how the bug that made it draw nothing at all
   through 0.2.3 was found. It has still never been seen on Windows, with real data, on a phone.

Everything below is worth doing eventually. Nothing below is worth doing before these.

**Two additions since this list was written.** Foreground tracking (§D2) is new code that has never
executed anywhere — not on this machine, not on any machine. On its own it measures and reports, so
if all of it is broken the locks and limits behave exactly as they do without it, which is why it
is not in the nine above. **Words on app groups (§D2b) changed that** for any group that has words:
a page the watcher reports adds to the group's pool and can close the browser, and the owner check
decides which programs a word may close. If a group of yours has words, run §D2b before the nine;
it is the newest Windows-only code in the build and the one that closes things. If none does, §D2
can wait until after them. Either way it is the largest untested surface in the build, so expect
failures rather than being surprised by them.

---

## 0. Prerequisites

- [ ] **Verify the download before you run it.** It is about to run as SYSTEM on his PC.
      Two independent checks, and the second is the stronger one:
      ```powershell
      Get-FileHash nestwatch.exe -Algorithm SHA256 | Format-List   # match the .sha256 file
      gh attestation verify nestwatch.exe --repo emrecdr/nestwatch
      ```
      The hash only proves the download did not corrupt — it ships from the same place as the
      file. The attestation is a signature proving this exact binary came out of the project's
      release workflow, and it fails closed: alter one byte and the lookup, which is keyed on
      the file's own digest, finds nothing to check it against. Skip this only for a binary you
      built yourself.
- [ ] **Confirm which build you are looking at:** `nestwatch.exe version` (or `doctor`, whose
      report leads with it). Worth doing first on a machine you visit rarely — every check below
      is about *this* build, and it is also how you tell whether a given security fix is present.
- [ ] **Know whether his account is an administrator.** Check: `net localgroup Administrators`. A
      standard account is the stronger setup. If he is listed, the lock (§H16) is what keeps the
      service running, and the README's *Tamper-resistance* section lists what it does not stop.
- [ ] **The PC's network is set to *Private*** (Settings → Network → properties). The firewall
      rule is scoped to `private,domain`; on a "Public" network it won't match.
- [ ] You have `nestwatch.exe` (from CI artifact, a release tag, or a cross-build).
- [ ] You're at an **elevated (Administrator) console** for install/uninstall.

## A. Install

- [ ] **Pre-flight runs before anything is touched, and before the password prompt.** Run
      `.\nestwatch.exe install` and confirm the checks appear *first*. On a machine with nothing
      wrong it says `Pre-flight checks passed.` and continues.
- [ ] **A blocker refuses cleanly.** Occupy the port first — in a second window,
      `python -m http.server 8443` or any listener — then run `install`. It must report
      *"port 8443 is already in use"*, say **nothing has been changed on this machine**, and
      exit **before** asking for a password. Confirm `dir C:\ProgramData\HostHealth` is
      unchanged (or absent).
- [ ] **The Public-network caution offers to fix itself.** With the network set to Public, run
      `install`: it should offer `Fix "this PC's network is set to Public" now? [y/N]`. Answer
      **y** and confirm it reports `done: network set to Private`, then re-checks and says the
      remaining findings are gone. `Get-NetConnectionProfile` must now show Private.
- [ ] **Answering no changes nothing.** Set the network back to Public, run `install`, press
      Enter (the default is no) — it must say *skipped*, leave the profile Public, and still
      install.
- [ ] **`--fix` needs no console.** `install --fix` applies the same fixes without prompting;
      useful when running it over a remote session where nobody can answer.
- [ ] **Unblock first:** right-click the downloaded `nestwatch.exe` → Properties → tick
      **Unblock** → OK. Confirm that running it then does *not* show "Windows protected your PC".
- [ ] **Non-elevated install is refused:** from a *normal* (non-admin) PowerShell, run
      `.\nestwatch.exe install` → it stops immediately with "must be run from an elevated
      console" and creates **nothing** (`dir C:\ProgramData\HostHealth` → not found).
- [ ] `nestwatch.exe install` (or `install --port <N>`) completes and prints a **TLS SHA-256
      fingerprint** — write it down.
- [ ] The success output shows the **real LAN URL** (e.g. `https://192.168.1.42:8443`), not a
      `<this-pc>` placeholder, and the second address line is the **machine name** labelled
      *(from another PC — survives an IP change)*.
- [ ] **The child's `/ask` line is `https://localhost:<port>/ask`** — deliberately *not* the LAN IP
      the two lines above it use. The child is at this machine, and the LAN IP is the one address
      that stops resolving when the router hands out a new lease. This is the line that broke in
      the field: a reboot changed the lease and the parent went hunting for an address that had
      already moved, with the working one printed directly above it and unlabelled.
- [ ] **Scan the QR** with your phone's camera → it opens the dashboard **already signed in**
      (after the one-time certificate warning). Then confirm the token is single-use: opening the
      same pairing URL again in a private window shows the **login page**, not the dashboard.
- [ ] `nestwatch.exe pair` prints a fresh QR that also works.
- [ ] `nestwatch.exe doctor` reports the service running, the port listening, the firewall rule
      present, the network profile Private, and lists the local administrators. With no rules set
      it warns "nothing is being enforced yet". Fix anything it flags.
- [ ] **A busy port is reported, not hidden.** Occupy the port first (e.g. in another window:
      `python -m http.server 8443`), then run `install`. It must **fail with a clear message**
      naming the port — not print "Installed" and leave you with a dead dashboard. Free the port
      and re-run.
- [ ] Service exists & is running: `sc query HostHealthService` → `STATE: 4 RUNNING`.
- [ ] Runs as SYSTEM, auto-start: `sc qc HostHealthService` → `SERVICE_START_NAME: LocalSystem`,
      `START_TYPE: 2 AUTO_START`.
- [ ] Recovery configured: `sc qfailure HostHealthService` → restart actions listed.
- [ ] Binary in place: `C:\Program Files\HostHealth\host-health.exe` exists.
- [ ] Firewall rule present: `netsh advfirewall firewall show rule name=HostHealthService`
      → LocalPort = your port, Profiles = Domain,Private.
- [ ] **Service diagnostics are written:** `dir C:\ProgramData\HostHealth\service.*.log` shows a
      dated `service.<YYYY-MM-DD>.log`, and (as admin) `type` it → the "listening on…" startup
      line is there. This is your debugging trail if anything below misbehaves — the SYSTEM
      service has no console, so this file is where its errors/warnings go. It's ACL-locked like
      the rest of the dir, so as HIM `type` should say Access denied.

## B. Tamper-resistance (the key differentiator — do these while logged in as HIM)

- [ ] Cannot stop the service: `sc stop HostHealthService` → **Access is denied (5)**.
- [ ] Cannot delete it: `sc delete HostHealthService` → **Access is denied (5)**.
- [ ] Cannot read the data dir at all: `dir C:\ProgramData\HostHealth` and
      `type C:\ProgramData\HostHealth\config.json` → **Access is denied**. The whole folder is
      ACL-locked to SYSTEM + Administrators, so the password hash, TLS key, **and every log**
      (`audit.jsonl`, `usage.jsonl`, `screentime.jsonl`, `time_requests.jsonl`, `usage_state.json`,
      plus `.jsonl.1`
      rotation backups) are unreadable and undeletable by the child.
- [ ] Cannot modify/delete the binary: `del "C:\Program Files\HostHealth\host-health.exe"`
      → **Access is denied**.
- [ ] In Task Manager → Details, `host-health.exe` runs as **SYSTEM**; "End task" → Access denied.

## C. Remote access, cert, login (from your phone/laptop on the same Wi-Fi)

- [ ] Browse to `https://<his-pc-ip>:<port>` — it **loads** (proves the firewall rule works; if
      it times out, see Troubleshooting).
- [ ] Browser shows a one-time "not trusted" warning. View the cert → its **SHA-256 matches**
      the fingerprint from step A. Proceed. (Lost the fingerprint? As admin, run
      `nestwatch.exe fingerprint` to re-print it — handy when verifying a new phone/laptop later.)
- [ ] Login page shows the bland **"Host Health"** header (not "Nestwatch").
- [ ] Wrong password → rejected; after ~5 quick wrong tries → **locked out** briefly (429).
- [ ] Correct password → dashboard shows **"🪺 Nestwatch"**.
- [ ] **The dashboard still works end to end.** Every request is now checked
      against the browser's own report of where it came from, and a mistake here would show up as
      buttons that silently do nothing (`403`) rather than as an error. Click through **each**
      card once — screenshot, kill, lock, curfew save, rules save, grant time, approve a request —
      and confirm none fails. Do this on **both** the phone and a laptop, and once from a
      **bookmark** and once by **scanning a fresh `nestwatch.exe pair` QR**, since those arrive
      with different origin headers than clicking inside the app.
- [ ] **The child's page still works:** open `https://<his-pc-ip>:<port>/ask` directly in the
      address bar and submit a time request. Typed-URL loads are the case most likely to be
      caught by an over-strict origin rule.

## D. Core features

- [ ] **Screenshot** → shows his **live desktop** (NOT black). This proves the session helper
      ran in his session via `CreateProcessAsUserW` — the trickiest piece. Black = Session-0
      problem (see Troubleshooting).
- [ ] **Running apps** lists real processes, heaviest first.
- [ ] Open Notepad on his PC → Refresh → it appears → **Kill** it → it closes; the row disappears.
- [ ] **Lock** (navbar 🔒) → his screen locks to the sign-in prompt (password to resume). This
      exercises the session-helper lock (`helper --lock` launched into his session) — a Session-0
      service can't lock the desktop directly, so if nothing happens see Troubleshooting.
- [ ] **Live** toggle on the Screen card → the screenshot refreshes without clicking; toggling it
      off (or logging out) stops the refresh. The **2s / 5s / 15s** buttons appear beside the
      toggle only while Live is on, and changing one keeps the view running rather than switching
      it off.
- [ ] **The picture says how old it is.** With Live on, a line under it reads "updated Ns ago" and
      counts up on its own. Now **stop the service** (`nestwatch unlock`, then
      `sc stop HostHealthService`) with Live still on: the line must turn red and read "not updating — last frame …". This is the whole point of
      it. A frozen live view and a child sitting still are the same picture, and before this the
      last good frame simply stayed on screen with the toggle still lit.
- [ ] **Expand fetches a sharper frame, and *stays* sharp.** With Live running, click the picture
      (or **⤢ Expand**). The full-size view must be visibly sharper than the thumbnail — the live
      stream sends a 960×540 preview, and expanding asks for a full-resolution one. If it looks
      like a stretched, soft version of the thumbnail, the refetch is not happening.
      <br>**Then leave it open for several refreshes.** It must stay sharp. Live frames follow the
      surface on screen, so while this view is open the timer asks for full-resolution frames too.
      If the picture degrades to a soft one after a few seconds, `liveTier()` is not being consulted
      and the old defect is back — the sharp frame surviving only until the next tick.
- [ ] **A click is never silently swallowed.** With Live running at the 2s cadence, press **Take
      screenshot** repeatedly, including while a frame is obviously mid-flight. Every press must do
      something visible — a spinner, a new picture, or a failure toast. A press that produces no
      reaction at all is the defect this replaced: the button stayed enabled, accepted the click and
      discarded it, which at a 15s worst case against a 2s cadence was the usual outcome rather than
      a rare race.
- [ ] **The audit log does not fill up with live frames.** Open the full-size view with Live running
      and leave it a few minutes, then read **Recent access** (or `GET /api/audit`). There must be
      *coalesced* `live_view` lines carrying frame counts — **not** one `screenshot_taken` row per
      frame. Frames the timer fetched are counted; only captures a person asked for get a line each.
      This is the one item here with a security consequence: at roughly 1,800 rows an hour — the
      fastest cadence on offer — a timer
      would evict every login, kill and password change from the log to make room for itself.
- [ ] **Turning Live off stops it immediately.** Toggle Live off while a capture is mid-flight
      (easiest at the 2s cadence). The picture must not change afterwards. A frame arriving after
      the parent said stop means the in-flight request was not aborted.

> **Partly verified in a browser, on macOS, against the fake controller** (2026-08-25) — and the
> capture path has **changed since**, so the three lines marked below need redoing rather than
> trusting. What still holds: the age line renders and counts up;
> with `/api/*` returning 503 the line turns red and reads *"not updating — last frame Ns ago"*
> while the toggle stays lit, and clears to *"updated 2s ago"* when the API returns. Preview was
> 21,985 B against full's 62,795 B on the fake's 1280×720 frame. The console showed no CSP or
> Alpine parser errors — which matters because that build fails *silently*.
>
> **Superseded by later changes, and unverified since (2026-08-26):** that every timer frame
> requests `tier=preview` — it now requests `full` while the full-size view is open; that
> 41 preview frames plus 3 full captures wrote **4** audit lines — the audit now keys on who asked
> rather than on tier, so the arithmetic differs; and that a mid-flight capture is simply aborted —
> a person's click now supersedes it rather than being dropped.
>
> None of that touched Windows, a real desktop, or the WGC backend. The items above and in §D1a are
> what those numbers do not cover.

- [ ] **The "when the PC was in use today" strip matches reality.** Sign in and out a couple of
      times during the day, then compare the strip against what actually happened. Two specific
      checks beyond "there are bars": pause the rules mid-session and confirm the bar *ends* there
      rather than running on, and stop the service mid-session (`nestwatch unlock`, then
      `sc stop HostHealthService`) then restart it — that session's end is unknowable and must appear as a thin gold marker, never as
      a bar stretching to the restart.
- [ ] **A new app is called out after it is first used.** Install something the child has never
      run (or rename a copy of an existing exe), open it for a few minutes, and let the day roll
      over at midnight. The next day the report must name it under "new apps". Two things to check
      beyond that it appears: the count of earlier days is right, and an app used every day is
      **not** listed. This runs off the foreground watcher, so it is also an end-to-end proof that
      the watcher reported at all — if nothing is ever called new, suspect §D2 before suspecting
      this.
- [ ] **The first day of history says nothing.** On a machine where the watcher has only ever run
      for one day, the report must show no new-apps panel at all rather than listing everything.

### D1a. The capture backend (new, and the reason for the Windows version floor)

The capture moved from GDI `BitBlt` to Windows.Graphics.Capture. Everything here is new code that
has **never run anywhere**, and the failures it fixes are invisible on an ordinary desktop — which
is exactly why the old backend survived thirteen review passes.

- [ ] **A yellow border appears around the screen while the parent is watching.** Windows draws
      it; the app cannot and does not suppress it. Its presence is the proof the new backend is
      live — the old one drew nothing. Its absence with a working picture means the build fell back
      to GDI.
- [ ] **Capture a game running in EXCLUSIVE FULLSCREEN.** Set a game to exclusive fullscreen in its
      own display settings (not borderless), then take a screenshot. **This is the single most
      important item in this file.** The old backend returned black here, and the child can select
      that failure from the game's own settings menu with no prompt and no admin right. A black
      frame is indistinguishable from a monitor that is switched off.
- [ ] **Capture DRM video** — Netflix, Disney+ or Prime Video playing in a browser. Same failure
      class as above.
- [ ] **Capture on a display scaled above 100%** (Settings → Display → Scale, 125% or 150%). The
      whole desktop must be in the frame. If the picture holds the desktop in its top-left corner
      with black down the right and bottom, `SetProcessDpiAwarenessContext` is not taking effect —
      that was predicted to lose 36% of the frame at 125% and 55.6% at 150%, and was never verified.
- [ ] **Two monitors: the picture is the PRIMARY one.** Arrange the secondary as monitor 1 in
      Windows' display settings if possible, so enumeration order and primary disagree. The old
      code took whichever enumerated first.
- [ ] **On a machine below build 18362** (if one is reachable): `nestwatch install` reports a
      **caution** naming the build, and installs anyway. Screen-time limits, curfew and blocked
      apps must all still work there — only the picture is expected to fail.
- [ ] **Shut down** → Windows shows a countdown notification, then the PC powers off.
- [ ] **The system tools still resolve.** `shutdown`, `rundll32`, `icacls`,
      `netsh` and `sc` are now invoked by absolute path instead of by name. CI proves those files
      exist on a stock Windows image, but not that *this* machine's `System32` is where the API
      says it is. **Lock** and **Shut down** above are the live proof for two of them; `install`
      completing without an ACL or firewall warning covers the other three. If any of those
      started failing with "program not found" after upgrading, that is this change and it should
      be reported — not worked around.
- [ ] **The Activity chart draws bars at all.** Check this before anything subtler about it:
      the Activity card's **Week** tab must show a row of columns, not an empty space above the key.
      Through 0.2.3 the old chart drew **nothing** — thirty days of data and a blank chart — while
      the total, the average and the day-by-day table below it were all correct, so the card looked
      merely sparse. If it is blank here, that regression is back.
- [ ] **Screen-time report.** After the PC has been through at least one midnight with the
      service running, the Activity card's **Week** tab shows a bar for that day.
      Days the PC was off must appear **hatched** ("not measured"), never as a zero bar — that
      distinction is the difference between "he didn't use it" and "we weren't watching". A day he
      was signed in but used nothing is a third case: a thin bar you can still hover, not a hatch.
- [ ] **Hovering a column names the day and its figure** — the tooltip is how the chart is read at
      all on a phone, and it moved from an SVG element to a plain `title` in this release.
- [ ] **Per-app rows are plausible.** The most-recent-measured-day list should roughly match what
      he actually ran. The **Minutes** figure counts apps that are *running*, not focused, so a
      launcher left open all evening will look large — that is expected, not a bug. The separate
      **focused** figure is the one that should match what he was actually doing.

## D2. Foreground tracking (never run on any machine)

Everything in this section is **new code that has compiled and linted and has never executed**. It
is the largest untested surface in the build, and unlike the rest of this document it has no track
record at all — treat a failure here as expected rather than surprising. The design and the
reasoning are in [FOREGROUND-TRACKING.md](FOREGROUND-TRACKING.md).

**Watch the Today card, not the daily report.** The dashboard's Today panel now carries **In front
today** and **In the browser today**, fed by the same watcher and refreshed about once a minute. It
is the fastest signal available: everything below shows up there within a minute or two, where the
day-by-day report only gains a row after midnight's rollover. Keep it open on a second device while
working through this section — that is what turns most of these checks into a glance rather than a
wait until tomorrow.

- [ ] **`nestwatch helper --watch` is running as him.** Task Manager → Details, while he is signed
      in. If it is absent, nothing below can pass, the Today card shows no "In front" section at
      all, and the report shows no focused minutes — which correctly renders as *not measured*
      rather than as zero.
- [ ] **Alt-tab between two apps for a few minutes.** Both accrue focused minutes, and the totals
      track wall-clock rather than drifting.
- [ ] **A minimised app accrues no focused time** while still accruing running minutes. That
      difference is the entire point of the feature.
- [ ] **Lock the PC (Win+L) for two minutes.** Focused time does not advance across the lock.
- [ ] **Walk away for four minutes without locking.** Focused time stops after about three — the
      away threshold — and does not resume until input does.
- [ ] **Trigger a UAC prompt.** The watcher survives it, and no time is attributed to the secure
      desktop.
- [ ] **Kill `helper --watch` from Task Manager as him.** Two things must both happen: the gap
      shows as *not measured* rather than as zero minutes, and the service respawns the helper
      within about a minute.
- [ ] **Sign a second user in and fast-user-switch.** Both accounts accrue to their own totals.
      This is the case the single-console-session approach would have lost silently.
- [ ] **Run something elevated (as administrator)** and confirm it is still named in the report.
      If it is not, that is an evasion route, not a cosmetic gap.
- [ ] **Roblox is named under both builds** — the direct download (`RobloxPlayerBeta.exe`) and the
      Microsoft Store build (`Windows10Universal.exe`). Switching between them is the obvious dodge.
- [ ] **Browser pages appear under "In the browser"**, and **Notepad does not**. The second half is
      the real check: it proves page tracking is scoped to browsers rather than crediting every
      window's title.
- [ ] **Roblox played natively vs. streamed through a cloud-gaming site in a tab** land in
      *different* places — the app under its process name, the tab under a page title. That split
      is why page tracking exists at all.
- [ ] **Open a private/Incognito window.** Does its title still appear? **This is an open question,
      not a known answer** — the expectation is yes, since private modes hide history rather than
      window titles, but nothing has confirmed it. Whatever you observe, write it down: a parent
      may be relying on this to decide whether Incognito is a blind spot.
- [ ] **Measure the cost.** Task Manager → Details → CPU and Memory for `helper --watch` over a
      normal evening. Every performance figure in the design document is extrapolated from other
      people's programs; this is the first real one, and nothing should be published until it exists.

## D2b. Words on app groups (never run on any machine)

New code like §D2, and it leans on §D2: the page half needs the watcher running. The design is
[WORDS-IN-GROUPS.md](WORDS-IN-GROUPS.md). Use harmless words here — `notepad`, not anything that
could match a part of Windows.

- [ ] **The preview lists what a word matches.** With Notepad open on his PC, type `notepad` into a
      group's words field on the dashboard. Under it: *Running now with these words in the name:
      notepad.exe*.
- [ ] **A matching program closes once the pool is spent.** Group `Test`, word `notepad`, limit
      1 minute. Open Notepad as him. Within about two minutes it closes, and the notice names the
      **group**: *Test has used its 1 minutes for today, so notepad.exe was closed.*
- [ ] **Only his own programs.** Same group. Start a second Notepad from your administrator console
      (so it runs under your account) and one as him. His closes; yours stays open. This is the
      owner rule (`SystemControl::child_processes`), and it is the safety half of the feature.
- [ ] **A matching page closes its browser.** Word `roblox`. Put a page titled Roblox in front in
      Edge, with Chrome open behind it on something else. Once the pool is spent, Edge closes within
      about a minute — every Edge window — and Chrome stays open.
- [ ] **A restored tab closes again.** Reopen Edge so it restores the Roblox tab in front. It
      closes again at the next check.
- [ ] **Web minutes are shown.** With only the page (no Roblox app) running, the Today card's group
      row shows *· N min on the web*.
- [ ] **The address bar.** Not yet: reading it waits on Phase 0 of the design document, which has
      its own measurement steps.

## D3. What the dashboard now shows (verified in a browser, never on this machine)

These reached the screen this release. All were driven in a real browser against a seeded instance,
so the shapes are known to work — what has not been checked is any of it against **real data from
this PC**, which is the half that matters and the half only you can do.

- [ ] **Today's apps are listed on the same afternoon.** Those minutes are measured every thirty
      seconds and once reached you only the next morning. Use the PC for a while as him, then open
      the dashboard: on the Activity card's **Day** tab, today, the apps he actually had in front
      should be listed with minutes.
- [ ] **The "no focus figures" note appears when the helper is not running.** Kill `helper --watch`
      as him, use the PC for five minutes, then look at Activity's **Day** tab for today. It must
      say the figures are missing and name the helper — not simply show an empty list, which reads
      as "he did nothing". The five minutes matter: below that the card deliberately stays quiet
      rather than accuse a helper that may be fine.
- [ ] **The report answers "how much Roblox this month".** Activity → **Month**: the app list
      covers the whole month, not one day. Press **‹** and confirm the title, the totals and the
      list all move to the month before.
- [ ] **Choosing a bar shows that day.** Pick a day on the Week chart: the **Day** tab opens on
      that date, with its apps and hours. Pick a hatched (unmeasured) day: it must say nothing was
      recorded on this day rather than showing an empty chart.
- [ ] **A limited group's minutes reach the download — if you have set up app groups.** The
      Activity card no longer lists categories, but each day's history still records every group
      with a limit. Press **Download** the day after a group was used and confirm that day's row
      carries a `groups` entry for it.
- [ ] **The tab title counts waiting requests.** Have him ask for extra time and leave the dashboard
      open in a background tab. The tab should read **(1) Nestwatch**. With the dashboard in a
      background tab, the title is the only signal this product gives: there is no push
      notification and there will not be one.
- [ ] **App names read like apps.** `RobloxPlayerBeta.exe` should show as *Roblox*. Hover gives the
      real file name back. If something common on his PC still shows as an executable, say which —
      the list of friendly names is curated by hand and only covers what we thought of.

## E. Curfew (the enforcement feature)

- [ ] Set a window that includes **now** (e.g. now-1min → now+10min), warn = 60s, Save.
- [ ] The PC shows the shutdown countdown **within a second or two of Save** — not on the next
      30-second tick. **Cancel the test:** disable curfew in the dashboard → the pending shutdown is
      **aborted just as promptly** (no power-off). Verify: `shutdown /a` as admin should say "no
      shutdown in progress" (we already aborted it). **A ~30s delay on either half is a failure,
      not a slow pass** — a parent action now wakes both enforcers instead of waiting for a tick,
      and the previous wording of this item tolerated exactly the delay that was fixed.
- [ ] **Anti-bypass: cancelling doesn't help.** Re-enable the covering window; when the countdown
      starts, as HIM run `shutdown /a`. Within ~30s the PC should **shut down with no countdown at
      all** — the re-issue is deliberately immediate, because a second warned countdown would just
      be another one to cancel. Try it two or three times in a row (or loop
      `for /l %i in () do (shutdown /a & timeout /t 5)` as him): it must still power off.
      **Save your work before this one.**
- [ ] **Bedtime warnings arrive early.** Set a window starting **7 minutes from now** and leave it
      alone. Within ~30s of the 5-minute mark a **"Bedtime in 5 minutes — good time to save."**
      message appears on his desktop, and another at **1 minute**. (For the 15-minute one, set
      the start 17 minutes out instead and wait.) Each fires **once** — not every 30s. Then disable
      curfew before it actually shuts him down.
- [ ] Set a normal bedtime window (e.g. 22:00→07:00) and leave it for real use.

## E2. Screen-time rules & time requests

- [ ] In **Screen-time & app limits**, set a tiny **Daily limit** (e.g. 1 min), action **Lock
      screen**, warn 30s, Save. About 30s before the limit, a **"Screen time is up. This PC will
      lock in 30 seconds."** message appears on his desktop (proves the service can put
      one there). After ~1–2 min of use the screen **locks**. Set it back to 0 (off) afterwards.
- [ ] **Screen-time warnings arrive early.** You don't have to burn a whole budget to test this —
      aim the limit just above where he already is. Check today's **used minutes** on the
      dashboard, then set the **Daily limit** to `used + 16`. A **"15 minutes of screen
      time left today."** message appears within a second or two of Save — the save wakes the
      enforcer rather than waiting up to 30s for its next tick. Set it to `used + 6` for the 5-minute one, and
      `used + 2` for **"1 minute of screen time left!"**. Each fires **once**, not every 30s.
- [ ] **A warning that didn't reach him isn't recorded as if it did.** After the above, check
      **Usage history** for `budget_countdown` rows — one per warning you actually saw on his
      desktop, each saying the minutes it promised (*15 min left*), and none for any that failed
      to appear.
- [ ] **Granted time re-arms the warnings.** With a small daily limit spent, approve a **+20 min**
      grant → he gets the 15/5/1 warnings again on the way down the granted time, rather than
      silence until it locks a second time.
- [ ] **Locked/idle time doesn't count.** With a small daily limit set and some minutes already
      used, **lock his screen** (Win+L) and leave it a couple of minutes, then check **Usage
      history / today's tally** — the used-minutes figure has **not** advanced while locked (proves
      the `WTSQuerySessionInformation` session-state gate). It resumes when he unlocks. (Same holds
      at the sign-in screen with nobody logged in — a PC left on overnight won't burn the budget.)
- [ ] **A grant rescues an in-flight shutdown.** Set the daily limit action to **Shutdown**, tiny
      limit; when the shutdown **countdown** starts, from your dashboard approve a `/ask` request
      (or use bonus time) → the pending shutdown is **cancelled at once** (verify as admin:
      `shutdown /a` says "no shutdown in progress" because we already aborted it). Set action back
      to Lock afterwards. **This is the item the enforcer wake exists for.** The warning countdown
      defaults to 60 seconds, so a 30-second wait to notice meant a grant made in the last half
      minute lost the race and the machine powered off *after* you had rescued it. Time it: if it
      is not effectively immediate, the wake has regressed.
- [ ] Add a **Blocked app** (e.g. `notepad.exe`), Save; launch Notepad → within ~30s it's
      **killed**. Remove it afterwards.
- [ ] **Know the limit of app rules** (this one is *expected to fail* — run it so you're not
      surprised later). With `notepad.exe` blocked, as HIM run
      `copy C:\Windows\System32\notepad.exe %USERPROFILE%\notes.exe` and launch `notes.exe`.
      It keeps running: matching is by filename. There is no fix at this level — see the note in
      the README. Rely on the daily budget and curfew for limits that must hold, and use
      AppLocker / Microsoft Family Safety if you need a real app wall.
- [ ] Add a **Per-app limit** (e.g. `notepad.exe` = 1 min), Save; run Notepad → after ~1 min
      it's killed on sight, while other apps keep running. Remove it afterwards.
- [ ] **App group (shared pool):** add a group (name `Test`, apps `notepad.exe, mspaint.exe`,
      1 min), Save. Open Notepad for ~30s, close it, open Paint for ~30s → once the shared minute
      is spent, the running member is killed (the pool is shared across both, not per-app). Remove
      the group afterwards.
- [ ] **Budget survives a restart:** with a small daily limit set, accrue a little usage, then
      `taskkill /f /im host-health.exe` (it auto-restarts) → the used-minutes tally is **not**
      reset (it's persisted in `usage_state.json`); enforcement resumes from where it was.
- [ ] **…and survives it while he's *using* the PC.** The tally is now written only when it
      changes, so this is the case that would break if that went wrong. With him **actively at the
      machine** and a limit set, note the used minutes, wait ~2 min, then `taskkill /f /im
      host-health.exe` **without** a clean stop. After it restarts, the tally must include those
      two minutes — not just whatever it was at the last change before them. (Check the file's
      timestamp too: `dir C:\ProgramData\HostHealth\usage_state.json` — it should be recent while
      he's active, and *stop* advancing once he locks the screen. Both halves matter: fresh while
      active proves it still saves, frozen while idle proves it stopped writing needlessly.)
- [ ] **The child's page shows their own time:** open `https://<his-pc-ip>:<port>/ask` → the top
      shows **minutes left today** with a progress bar (or "No time limit today" when none is
      set), and it updates after a code is redeemed. As HIM, confirm it reveals **no rules** —
      no blocked-app names, no per-app limits, no curfew times.
- [ ] From his browser, open `https://<his-pc-ip>:<port>/ask`, request e.g. 15 minutes →
      you see it under **More-time requests** in the dashboard → **Approve** → the granted
      minutes are added to today's budget (and appear in **Usage history**).
- [ ] **Time codes:** in the dashboard **Time codes** card, generate a 20-min code. It must be
      **six characters** — check it is comfortable to read off the screen and retype, since that is
      the whole reason it is six rather than eight, and note that `I`, `L`, `O` and `U` never appear
      so nothing can be mistyped into a different working code. Then on `/ask`, enter it under
      **Have a code?** → "Added 20 minutes!" and today's budget rises; the code disappears from the
      active list, and re-entering it says "not valid" (single-use). A random wrong code is
      rejected. Enter six wrong codes quickly: the sixth must be refused by the rate limiter rather
      than merely rejected — that throttle is what makes a six-character code safe. (As HIM, `type C:\ProgramData\HostHealth\time_codes.jsonl` →
      Access denied — he can't read the code list.)
- [ ] **Today's screen time** card shows minutes used/remaining and a progress bar that grows as
      he uses the PC; a **+30** bonus button raises the remaining figure immediately.
- [ ] **Per-day budgets:** tick "Different limit each day", set today to 1 min and another day to
      120, Save → enforcement uses today's 1-min value (locks quickly); the card's budget matches.
- [ ] **Pause toggle:** flip **Enforcing → Paused** → the card shows a "Paused" badge and, with a
      tiny daily limit set, the screen no longer locks; flip back → enforcement resumes.
- [ ] **Routines:** with some rules set, in **Routines** type a name (e.g. `Weekend`) and **Save
      current as routine**. Change the daily limit, then **Apply** `Weekend` → the settings revert
      to the saved preset (and the paused/enforcing toggle is left as-is). **Delete** it afterward.

## E3. Tamper resistance (do these as HIM — the point is that they don't work)

- [ ] **Time-zone change can't reset the budget.** With a small daily limit and some minutes
      already used, as HIM open Settings → Time & language → Date & time and change the **time
      zone** to somewhere ~12 hours away (this needs no admin rights — that's why it's a test).
      Check **Today's screen time** in the dashboard: the used-minutes figure must be **unchanged**.
      Change it back. `type C:\ProgramData\HostHealth\service.<date>.log` as admin should show a
      line about the offset being ignored.
- [ ] **Time-zone change can't dodge curfew.** With a curfew window covering *now*, shift the time
      zone so local time falls outside it. Within ~30s the shutdown must still be issued.
      (Cancel with `shutdown /a` as admin once you've seen it, then restore the zone.)
- [ ] **A *one-hour* time-zone change can't dodge curfew either — this is the one that used to
      work.** The check above uses a large jump, which the old offset comparison already caught.
      The reachable attack was a small one. With a curfew window that has just opened, as HIM set
      the zone to **one hour west** of your own (from Amsterdam: *(UTC+00:00) Dublin, Edinburgh,
      Lisbon, London*). Local time now reads an hour earlier — outside the window. **The shutdown
      must still be issued within ~30s.** Before the `tz_zone` identity check this bought a free
      hour every night, and two hours in summer.
- [ ] **Selecting plain UTC in summer can't dodge curfew.** The worst case, and only reproducible
      between March and October. Same setup, but choose *(UTC) Coordinated Universal Time*. That is
      two hours behind Amsterdam summer time, and the old check tolerated it because it compared
      against a winter-recorded anchor. The shutdown must still be issued.
- [ ] **Unticking "adjust for daylight saving time automatically" can't dodge curfew.** Same
      settings page, one checkbox down; it moves the clock an hour without changing the zone name.
      The shutdown must still be issued. (Re-tick it afterwards.)
- [ ] **A real machine reads its own zone identity at all.** The three checks above all pass
      trivially if `GetDynamicTimeZoneInformation` returns nothing, because the service then falls
      back to the old offset rule — so confirm the mechanism is live rather than merely
      unexercised. As admin, `type C:\ProgramData\HostHealth\config.json` and confirm **`tz_zone`
      is present and names your zone** (e.g. `"W. Europe Standard Time"`). If it is `null` after a
      fresh `install`, the Win32 call is failing and none of the above is actually being tested.
- [ ] **An honest DST transition is still followed.** The identity check means the OS clock is now
      believed outright while the zone matches, so this must keep working. Easiest proof without
      waiting for October: set the zone to one that transitions on a different date, leave it as the
      *recorded* zone by re-running `install`, and confirm the dashboard's day boundary and curfew
      still track local time. Otherwise, check it on the last Sunday in October.
- [ ] **Win+L doesn't earn more time.** Set a tiny daily limit with action **Lock**. When the
      warning appears, press **Win+L** before it locks, wait ~40s, then log back in. It must lock
      again **immediately** — not give another warning countdown. Repeat twice; it must lock every
      time. (After a parent grant, the *next* time he goes over he should get a fresh warning —
      the guard shouldn't make it feel punitive once more time has been given.)

- [ ] **The coverage check kept outside this repository.** Its steps are in
      `docs/private/OPERATIONAL-FINDINGS.md`; work through them from that file. It is the
      highest-value check on this list, and the only one whose answer decides whether
      everything else here holds. See O5 in `OPEN-FINDINGS.md` for why it is held back.
## E4. Enforcement is visibly alive

- [ ] **The dashboard proves enforcement is running.** With the service up, the **Today's screen
      time** card shows no warning banner.
- [ ] **The banner appears when the dashboard loses the service** — and this *is* stageable now,
      unlike in earlier versions. Open the dashboard on your phone and leave it open. As admin,
      `nestwatch unlock`, then `sc stop HostHealthService`. Within a minute (the page refreshes
      itself on a timer) the card
      must show **"Enforcement may not be running. The dashboard could not reach the service to
      ask."** Start the service again and the banner must clear on the next refresh.
      **If the banner does not appear, that is the bug this release fixed reappearing**, and it is
      the one worth reporting: until now the page read "no answer" as a good answer and stayed
      silent, which is exactly backwards for the warning that matters most.
- [ ] **A stale-but-alive enforcer also shows it.** Harder to stage — it needs the service up with
      its background loops wedged — so treat this as knowing the wording rather than a step to
      perform: the same banner reads **"No check-in for N min."** instead. Any of the three
      messages means the limits below it may not be being applied.
- [ ] **Sleep doesn't burn the day's budget.** With a daily limit set and some minutes used, note
      the figure, sleep the PC for 30+ minutes, wake it, and check **Today's screen time** within a
      minute. The used-minutes figure must have grown by at most a minute or two — not by the whole
      time it was asleep.

## E5. The narrowed process scan (Windows-only code that has never run)

Every thirty seconds, forever, the enforcer asks Windows what is running. That call was rewritten to
stop gathering four things it immediately discarded — CPU share, disk-I/O counters, memory, and the
full executable path for every process on the machine. It now asks for the pid and the name.

**Why this section exists.** The rewritten call is `#[cfg(windows)]`, so **it has never executed
anywhere** — not here, not in CI. It compiles clean for the target under `clippy -D warnings` and it
is covered by tests through the fake, which proves the shape and nothing about the behaviour. It is
also on the enforcement path: if it returns fewer processes than really exist, apps that should be
killed simply are not there, and **the dashboard would look completely normal while that happened**.
That is the failure mode worth a few minutes.

- [ ] **Blocked apps are still killed.** With an app on the blocklist, start it as him. It must
      disappear within about thirty seconds, same as before this change. This is the check that
      matters: it is the one that fails if the scan came back short.
- [ ] **Per-app limits still accrue.** Set a two-minute limit on something harmless (Notepad), run
      it as him for three minutes, and confirm **Today's screen time** shows the app at its limit
      and the app is closed. Accrual reads the same scan.
- [ ] **The parent's process panel still shows memory.** Open **Running apps** on the dashboard.
      Every row must show a memory figure — `42.9 MB`, not `0 B` or blank. That panel deliberately
      uses a *different*, richer call than the enforcer's; a blank column means the two were
      collapsed into one and the cheap scan is being asked for the expensive number.
- [ ] **Nothing got slower.** Watch `HostHealthService` in Task Manager for a minute or two. CPU
      should sit at or near zero between ticks. If anything, this change should have made it
      quieter — if it is *busier* than you remember, say so, because that is the opposite of what
      it was for.
- [ ] **An elevated app is still seen.** Run something as administrator and confirm it appears in
      **Running apps** and is still subject to its limit. Losing sight of elevated processes would
      be an evasion route, not a cosmetic bug.

## E6. The disk-encryption line in `doctor` (Windows-only code that has never run)

`doctor` now reports whether the system drive is encrypted, under a **Disk** heading. It is there
because every claim this project makes about the data folder being locked to SYSTEM +
Administrators holds only while Windows is adjudicating: boot a USB stick and the ACL is a metadata
field nobody is enforcing, and the TLS private key travels with the disk.

**Why this section exists.** The reading is a `Get-CimInstance` call against
`Win32_EncryptableVolume`, it is `#[cfg(windows)]`, and **it has never executed anywhere**. The
decision it feeds is unit-tested on every platform; the query is not. It is off the enforcement
path entirely — the worst case is a wrong line in a report — but a wrong line in the report a
parent runs to decide whether they are safe is worth five minutes.

- [ ] **It appears at all, and only when elevated.** Run `nestwatch doctor` from an elevated
      console. There must be a **Disk** section. Run it again *unelevated*: the section must be
      **absent**, not present saying "couldn't read" — the namespace is administrator-only, so an
      unelevated run would print that warning every single time, and a warning that is always wrong
      is one you stop reading.
- [ ] **It agrees with Windows.** Compare against `manage-bde -status` (elevated). Protection On
      must give the green line; Protection Off must give the caution. If they disagree, the query
      is reading the wrong volume — most likely a machine whose system drive is not `C:`.
- [ ] **The caution names Windows Home.** If the drive is unencrypted, the fix text must mention
      **Device encryption** *and* **Windows Home**, because Home has no BitLocker control panel and
      half of all parents will be on it.
- [ ] **A failure reads as "don't know", never as "not encrypted".** Hard to force honestly; if you
      can, break the query (rename the namespace in the command and rebuild) and confirm the line
      says it *couldn't read* the status and hands over `manage-bde -status`. Reporting an
      unreadable status as an unencrypted one would send a parent with a perfectly encrypted disk
      off to encrypt it.

## F. Resilience

- [ ] **Signing in survives a restart:** with the dashboard open and logged in on your phone,
      as admin run `taskkill /f /im host-health.exe` (it auto-restarts); reload the dashboard →
      you are **still signed in** (no password re-entry). Then **Log out** and restart the service
      again → you stay logged out (a logout must not come back).
- [ ] Auto-restart: as admin, `taskkill /f /im host-health.exe` → within a few seconds
      `sc query HostHealthService` shows RUNNING again (recovery).
- [ ] Reboot persistence: restart the PC, log **him** in → the dashboard is reachable again
      without anyone launching anything.

## G. Update & uninstall

- [ ] Re-run `nestwatch.exe install` (as admin) → it stops the service, updates the binary,
      restarts; your **port, curfew, and rules are preserved**, you set the password again.
- [ ] **Pre-flight does not refuse the upgrade.** This is the one to watch on the run above: with
      the service **running**, pre-flight must not report `port 8443 is already in use`. It used
      to — the port was held by the copy being replaced — and that refused every in-place upgrade.
      Verified by unit test, but only the real service proves the service-state read works.
- [ ] **A conflict on a *different* port still blocks.** With the service running normally on
      8443, run `install --port <a port something else is using>`. It must still refuse: the
      exemption above is only for the port our own service holds.
- [ ] **A refused install after an accepted fix tells the truth.** If pre-flight offers a fix, you
      accept it, and the install still stops on another blocker, the closing line must read
      "Apart from the fixes you accepted, nothing has been changed" — not "Nothing has been
      changed on this machine", which would be false.
- [ ] `nestwatch.exe uninstall` → service gone (`sc query` → 1060 does not exist), firewall rule
      removed, `C:\Program Files\HostHealth` removed. The data dir remains (config, cert, and the
      usage/time-request/budget-state files).
- [ ] `nestwatch.exe uninstall --purge` → also removes `C:\ProgramData\HostHealth` (all of it).
- [ ] **Uninstall → immediately reinstall** (and try it once with the Services window open): if
      it fails, the message must explain that a previous copy is still being removed and to close
      Services/Task Manager — not show a bare "os error 1072".
- [ ] **A corrupt config isn't silently discarded.** As admin, back up `config.json`, replace it
      with garbage (`echo not-json > config.json`), and run `install`. It must **refuse** and say
      your curfew/rules/routines would be reset. Restore the backup and confirm a normal reinstall
      still preserves them.
- [ ] **A failed update doesn't leave enforcement off.** Hard to stage deliberately; if an update
      ever does fail, confirm `sc query HostHealthService` still shows RUNNING (it restarts the
      previous version) and that the output says so.

### G1a. The resident helper no longer blocks update or uninstall

**Do every check in this block with HIM signed in** (fast-user-switch to your admin account rather
than signing him out). That is the entire point: with nobody logged in there is no helper, and all
of these pass whether or not the fix works. This is why the underlying bug survived — it cannot
reproduce on an idle test machine.

- [ ] **The helper is there to begin with.** Task Manager → Details, with *Command line* shown:
      exactly one `host-health.exe` running as HIM with `helper --watch`. Note its PID.
- [ ] **An in-place update actually replaces the binary while he is signed in.** Note the
      *Modified* timestamp on `C:\Program Files\HostHealth\host-health.exe`, then run `install` from
      a newer build. It must print `Stopped 1 resident watcher process(es) holding the binary open`,
      and the timestamp **must change**. Before this fix the copy failed with a sharing violation,
      the previous service was restarted, and the update silently did not apply.
- [ ] **The old helper is gone and exactly one new one replaced it.** After the update, Task Manager
      shows one `helper --watch`, with a **different PID** from the one you noted.
- [ ] **Stopping the service leaves no helper behind.** `nestwatch unlock`, then
      `sc stop HostHealthService`, wait ~40 s
      (longer than one 30-second emit), and confirm **no** `host-health.exe` is running as HIM. It
      used to survive forever, holding a desktop hook and writing into a dead pipe.
- [ ] **Restarting the service twice does not accumulate helpers.** `nestwatch unlock`, `sc stop`,
      `sc start` — twice, since every start puts the lock back.
      Exactly one `helper --watch` at the end, never three.
- [ ] **Uninstall completes with him signed in.** `uninstall` must remove
      `C:\Program Files\HostHealth` **and print `Uninstalled.`** — the whole directory gone, not a
      note about a file it could not delete.
- [ ] **A blocked uninstall fails loudly.** Stage it: open an elevated prompt, `cd` *into*
      `C:\Program Files\HostHealth` (a current directory holds it open), and run `uninstall` from
      elsewhere. It must **exit non-zero**, name the directory it could not remove, quote the OS
      error, and tell you what to do. It must **not** print `Uninstalled.` — reporting success on a
      partial uninstall is the failure this check exists for.
- [ ] **Running the installed copy does not kill itself.** Run
      `C:\Program Files\HostHealth\host-health.exe install` — i.e. the installed binary installing
      over itself. It must complete normally, not terminate its own process.
- [ ] **A service still marked for deletion is reported now, not next time.** Open `services.msc`
      and leave it open (that holds a handle), then run `uninstall`. It must fail naming *the
      service registration (marked for deletion)* and tell you to close Services. Close it, re-run
      `uninstall` → clean. Without this the symptom appears one step later, as a bare
      `os error 1072` on the *next* install, which is where it used to be met.
- [ ] **A surviving firewall rule is caught.** `netsh advfirewall firewall show rule
      name=HostHealthService` after a successful uninstall must report no match. The uninstall
      verifies this itself now — deletion was previously fire-and-forget, so a failed `netsh` left
      the rule open and said nothing.

### G1b. The install remembers which version it was

- [ ] **First install writes the record.** `C:\ProgramData\HostHealth\installed.json` exists and
      names this build's version.
- [ ] **A second install of the same build says so.** Re-run `install` → `Reinstalling <v> over
      itself.`
- [ ] **An update names both versions.** Install a newer build → `Updating <old> -> <new>.`
- [ ] **A downgrade warns rather than proceeding quietly.** Install an *older* build over a newer
      one → a `WARNING:` naming both versions. It still installs; the point is that it says so.
- [ ] **A corrupt record is not read as a fresh machine.** `echo not-json > installed.json`, run
      `install` → it must print the `NOTE: an install record exists but could not be read` line, not
      stay silent as it does for a genuine first install. Silence there would mean a future data
      migration gets skipped on exactly the machines most likely to need it.
- [ ] **Uninstall takes the record with it**, even without `--purge`: after `uninstall`,
      `installed.json` is gone while `config.json` remains.
- [ ] **`doctor` notices a binary that was copied but never installed.** This is the one worth doing
      properly, because it is how someone concludes a fix is present when it is not. Copy a *newer*
      build to the Desktop and run `doctor` **from the Desktop copy**, elevated. It must warn that
      this binary is newer than the installed service and tell you to run `install` — not report a
      clean machine. Then run `install` and confirm `doctor` says the versions match.

---

## G2. Remote administration (only if you intend to use it)

Skip this whole section unless you plan to update the PC over the network. It opens an
administrative way in, and **none of it is safe while his account is a local administrator** —
check §0 first. Background: [REMOTE-UPDATE.md](REMOTE-UPDATE.md).

- [ ] **`doctor` says nothing about remoting when it is off.** Before enabling anything, run
      `nestwatch.exe doctor` and confirm there is no mention of ports 5985 or 5986.
- [ ] **The generated script is readable and complete.**
      `.\host-health.exe remote-setup > setup.ps1`, then open it. It must name **this PC** in
      `-DnsName` (not a placeholder), and contain the elevation check, the HTTPS listener, the
      deletion of the plaintext one, and the verification step.
- [ ] **It refuses to run un-elevated.** Run `.\setup.ps1` from a *normal* PowerShell → it must
      throw *"Run this in an elevated PowerShell"* and change nothing.
- [ ] **It completes elevated** and prints a certificate thumbprint and the export path.
- [ ] **Step 4 does not stall.** Time it: `Measure-Command { .\setup.ps1 }`, or just watch. The
      firewall step selects rules starting from the port filters; the obvious form runs one query
      per rule and can sit for a minute or more. If step 4 looks hung, **do not Ctrl-C** — step 1
      has already opened the plaintext listener that step 3 closes, so an abort there is the worst
      outcome available. Let it finish, then report the timing.
- [ ] **The script refuses to finish if a plaintext rule survived.** It now checks the firewall,
      not just the listeners. To see the check work, re-enable a 5985 rule
      (`Get-NetFirewallPortFilter -Protocol TCP | Where-Object { $_.LocalPort -eq 5985 } |
      Get-NetFirewallRule | Set-NetFirewallRule -Enabled True`) and re-run: it must throw and name
      the rules. Then re-run normally and confirm it passes.
- [ ] **Plaintext remoting is genuinely gone.** `winrm enumerate winrm/config/Listener` shows
      **HTTPS only**. Then, importantly, run `nestwatch.exe doctor`: it must **not** report
      *"listening WITHOUT encryption"*. If it does, stop and do not use remoting.
- [ ] **`doctor` notices remoting is on.** It should now warn *"remote management is enabled
      (HTTPS, port 5986)"* — the reminder that this is a way in you left open.
- [ ] **A remote session works, without a `-Skip` flag.** From your laptop, after importing the
      exported certificate and comparing its thumbprint:
      `New-PSSession -ComputerName <PC> -UseSSL -Credential (Get-Credential)`. If it only works
      with `-SkipCACheck`, the certificate trust step did not take — fix that rather than skipping.
- [ ] **It does not disturb him.** While the session is open, confirm the PC's screen is
      unchanged and he is not signed out. (This is the reason for remoting over Remote Desktop.)
- [ ] **An update over that session works end to end:** copy the new `.exe` with
      `Copy-Item -ToSession`, run `install`, then `version` and `doctor` — following the sequence
      in [REMOTE-UPDATE.md](REMOTE-UPDATE.md).
- [ ] **Teardown really tears down.** `.\host-health.exe remote-setup --off > teardown.ps1` and
      run it. Then `nestwatch.exe doctor` must go back to reporting nothing about remoting, and
      `Get-Service WinRM` must show Stopped with StartupType Manual.

---

## H. New in 0.5.0 through 0.12.0, and since — only §H16 has run on Windows

**Eighteen releases have now shipped with every item in this section still unchecked** — `v0.5.0`
and `v0.5.1` on 2026-08-31, `v0.6.0`, `v0.7.0`, `v0.8.0`, `v0.9.0` on 2026-09-11, `v0.10.0` on
2026-10-04, `v0.11.0` on 2026-10-22, `v0.11.1` on 2026-10-23, which changed a dependency and no code
of its own, so added nothing here, `v0.12.0` and `v0.12.1` on 2026-11-18, the second adding nothing
here either, `v0.13.0` on 2026-12-01, which added §H14, `v0.14.0` on 2026-12-17, which added
§H15–§H17 and is the first since `v0.11.0` to add Windows-only code, the service lock that §H16
covers, `v0.14.1` on 2026-12-22, which changed the code behind three of §H16's items and added no
items, `v0.14.2` on the same day, which added §H18, `v0.14.3` on 2026-12-29, which added §H19,
`v0.15.0` on 2026-12-31, which changed §H19's second item and added none, and `v0.16.0` on
2027-01-01, which added §H20 and the Windows-only message window it covers. That is a deliberate
decision rather than an oversight, and it is recorded in each release commit as well as here: the
binary is on the download page and, §H16 apart, the behaviour below has never executed on the
platform it was written for.

**The heading spans a range because nothing has left this section.** The rule below says to move
verified items out at each release, and no item has been verified one by one — §H16 was reported
working as a whole — so no commit in this repository's history has ever recorded a ticked box in
this file, in any section. So H has accumulated rather than turned over: 107 items across §H1–§H20,
where it held 103 at `v0.15.0`, 101 at `v0.14.2`, 100 at `v0.14.1`, 98 at §H16's writing, 88 at
§H15's, 83 at §H14's, 76 at §H13's, 66 at `v0.12.1`, 61 at `v0.11.0`, 59 at `v0.10.0`, 53 before
that release's work began, 45 at `v0.9.0`, 38 at `v0.8.0` and 32 at `v0.7.0`. The one thing that
improved at `v0.8.0` is that its headline feature arrived *with* its checklist item (§H8) instead of
being added to the list later or not at all, which is the failure 0.6.0 and 0.7.0 made until §H13
caught up with them.

**Five of the 66 are newer than `v0.11.1` and ship in `v0.12.0`**: §H12's, written in the commit
that added what they cover — names with a `*` in the blocklist and the per-app limits, and a limit
set after the play starting from it — which is the rule that a feature ships with its items. Their
first item is the one to run first: it shows whether the owner snapshot answers on the PC at all.

**Two of the 61 are newer than `v0.10.0` and ship in `v0.11.0`**: §H11's. They arrived in the commit
after the fix they cover rather than with it, which is the failure of a feature shipping without its
items, caught 24 minutes later rather than at the release. The release's headline feature, words on
app groups, arrived with its items, seven more in §D2b, outside this section because its page half
needs §D2's watcher. Its owner rule is the newest Windows-only code in the download, and the item to
run first.

**Fourteen of the 59 at `v0.10.0` were newer than `v0.9.0`.** Eight were written in the commits that
added their features — the probe scheduler's heartbeat, the settling period before its first check,
and the practice gate — which is the rule that a feature ships with its items and the thing 0.6.0
and 0.7.0 did not do. Six were written while cutting 0.10.0, for features that would otherwise have
shipped without any: the summer mark across a reboot (§H2), the undo of a later bedtime (§H7), the
gate-opened notice (§H8) and `install`'s sessions note (§H10).

**`v0.9.0` half-repeated that failure, and the three items at the end of §H8 are the repair.** Its
message box arrived with §H9 in the same commit; the gate's two sentences to the child arrived with
nothing, and were uncounted here for two days. They are the probe *speaking*, so they sit in §H8
rather than in a section of their own — and the last of the three is a property no test off Windows
can reach, which is exactly the kind this file is for.

Everything in this section was written, tested and reviewed on a Mac. The parts that talk to
Windows are compile- and lint-verified for the target and have **never executed**. Each item below
says what it proves, because several of them pass trivially when the underlying call is failing —
a check that cannot fail is worse than no check.

**The heading carries a version on purpose.** It read "New in this release" until 0.5.0 shipped,
which is a name that silently stops being true the moment the next one goes out — the section
would still say "new" while describing behaviour two releases old, and nobody reading it could tell
which. Re-stamp this heading at each release and move anything already verified out of H into the
section it belongs to. Elsewhere in this file "this release" means the release that introduced that
item, and is left as written; H is the only section whose whole meaning is *not yet verified*.

### H1. The trusted clock reports itself

- [ ] **`doctor` has a `Trusted clock` section and it says `[ok]`.** Run `nestwatch doctor` from an
      elevated console. It must name your zone, e.g. `clock anchored to this machine's time zone
      (W. Europe Standard Time)`. **If it says "anchored by offset only"**, `tz_zone` was not
      recorded — either this install predates it (re-run `install`) or
      `GetDynamicTimeZoneInformation` is failing, and every zone check in §E3 is then passing
      vacuously.
- [ ] **The `[FAIL]` case is reachable.** As HIM, change the time zone. Re-run `doctor` as admin: it
      must go to `[FAIL]` and print both zones — recorded and current. Change it back and confirm it
      returns to `[ok]`. This is the only check that proves the comparison runs against live data
      rather than against a value it wrote itself.

### H2. Re-anchoring from the dashboard

- [ ] **The button exists and works.** Sign in, open **Trusted clock**, press **Re-anchor the
      clock**, confirm. A toast must name the zone it recorded. `doctor` must then agree.
      <br>Worth doing right after H1's `[FAIL]`: re-anchor, and confirm `doctor` returns to `[ok]`
      without touching `install`. That is the whole point of the endpoint — a house move should not
      need an elevated console.
- [ ] **It is written to disk, not just to memory.** After re-anchoring, `type
      C:\ProgramData\HostHealth\config.json` as admin and confirm `tz_zone` matches. Then restart
      the service (`nestwatch unlock`, then `sc stop` / `sc start` as admin) and re-run `doctor`: still `[ok]`. A value that
      only lived in the running process would pass every check above and be lost on the next reboot.
- [ ] **The child cannot reach it.** As HIM, browse to `https://<pc>:8443/api/re-anchor` — must not
      act (a `GET` is not routed; there is no unauthenticated path). The automated test covers both
      routes, but this is the one place where "parent-authenticated" and "the child cannot reach it"
      have to be the same sentence.
- [ ] **The summer mark survives a reboot.** On an install anchored in winter, during summer time:
      as HIM, change the time zone to UTC, then reboot. Bedtime must still fall at the configured
      hour — not an hour later — and `type C:\ProgramData\HostHealth\clock.json` as admin must show
      `high_water_mins` at the summer offset beside `anchor_mins`. Before `v0.10.0` the mark lived
      in memory, and this exact sequence moved a 21:00 bedtime to 22:00 for the rest of the summer
      (`O82`, closed). Nothing off Windows can run it: the zone identity the check reads is Windows'.

### H3. Taking the history off the machine

- [ ] **The download works and is not empty.** Sign in, open **Screen time**, press **Download**.
      A `nestwatch-history-YYYY-MM-DD.json` should save. Open it: `rollup_count` must be greater
      than zero and `rollups` must contain days you recognise.
      <br>This is the check that matters most on real hardware: the service reads those files as
      SYSTEM out of an ACL-locked directory, which is exactly the arrangement that cannot be
      exercised anywhere else.
- [ ] **It includes the rotated half.** Only meaningful once `screentime.jsonl.1` exists (check with
      `dir C:\ProgramData\HostHealth\*.jsonl*` as admin). If it does, confirm the export contains
      days from before the rotation. Reading only the live file returns the newer half and looks
      complete.
- [ ] **It is recorded.** After exporting, the dashboard's **Recent access** panel must show the
      export. Taking the whole history off the machine is exactly what that log is for.

### H4. The child's page in Dutch

- [ ] **The page switches.** Open **The child's language**, choose **Nederlands**. On the child's PC
      (or any browser at `https://<pc>:8443/ask`), the page must be entirely Dutch — including the
      sentence at the bottom about what a parent can see. **One English sentence left among Dutch
      ones is the failure**, and the longest string is the likeliest to be missed.
- [ ] **The desktop warnings switch too, and render correctly.** This is the half that cannot be
      checked in a browser. Set a tiny daily budget so a countdown fires while HIM is signed in: the
      pop-up must be Dutch (`Nog 5 minuten schermtijd — sla je werk even op.`). Check the **em dash
      and the accented characters render** rather than appearing as boxes or `?` — the message goes
      to a helper on his desktop, which draws it, and only a real screen shows whether the font has
      every letter.
- [ ] **Switching back to English works.** Same two surfaces. A one-way setting would look correct
      in every test above.

### H5. The dashboard's delivery

- [ ] **A repeat visit transfers almost nothing.** On your phone, open the dashboard, then reload.
      In the browser's network panel the second load should show `304` for `/app.js`, `/app.css` and
      `/alpine.min.js`. If they are `200` every time, the validator is not being honoured and the
      change bought nothing.
- [ ] **The first visit is compressed.** Same panel, first load: the responses should carry
      `content-encoding: gzip`. Roughly 85 KB total rather than 328 KB.
- [ ] **A time request reaches the dashboard without waiting for the poll.** Open the dashboard on
      your phone and leave it. On the child's PC, submit a request from `/ask`. The badge should
      appear within a second or two — **not up to a minute later**. If it takes the full minute the
      event stream is not connected and the poll is carrying it, which works but is the thing this
      was built to improve. (Check the browser's network panel for `/api/events` held open.)
- [ ] **It survives the phone sleeping.** Lock the phone for a few minutes, wake it, and submit
      another request. `EventSource` reconnects on its own; if the badge stops arriving promptly
      after a sleep, the reconnect is not happening and only the poll is left.
- [ ] **The summary strip stays put and stays right.** Scroll the dashboard: the strip must remain
      at the top, and its "min left" must match the Today card's when both are visible. A blank
      strip means an Alpine directive failed to parse — the CSP build renders nothing rather than
      erroring, so an empty strip is indistinguishable from "nothing to report".

### H6. What the child is told, and where they are sent

Four screen-time notices now carry the address of the child's own page; the bedtime one deliberately
does not. That asymmetry is the point of the section — a checklist that only proves the address
*appears* would pass just as well if it appeared everywhere, which would be the defect.

- [ ] **The countdown notices carry the ask link.** As HIM, run the budget down. At 15, 5 and 1
      minutes a notice appears, and each ends with a second line reading
      `Need more? https://localhost:<port>/ask` (Dutch: `Meer nodig?`). **`localhost`, not the LAN
      IP** — that is the whole fix, and it is what keeps working after the router reboots.
- [ ] **The link actually opens from that notice.** Type it into HIS browser exactly as printed. It
      must load his page, not a certificate warning and not a refusal. `localhost` is a SAN on the
      certificate and loopback is admitted by the LAN gate, so both halves have to hold — and this
      is the only place they are checked together on real hardware.
- [ ] **The shutdown ending carries it too.** Set the screen-time action to **Shut down** rather than
      Lock and run the budget out. Windows' own shutdown dialog must carry the same `Need more?`
      line. This is the harsher of the two endings and, until this release, the one that told the
      child nothing — a coin-flip on a setting chosen for unrelated reasons.
- [ ] **Bedtime does NOT offer it.** Let a curfew window open. The bedtime notice must carry **no**
      ask link, because approving time cannot move bedtime — the PC shuts down anyway. If the link
      appears here, the child is being invited to ask for something the system will refuse, and the
      parent is made to be the one who says no.
- [ ] **Both shutdown notices are in the child's language.** With Dutch set, run out the budget on a
      Shutdown-configured install, and separately let bedtime arrive. Both dialogs must be Dutch.
      These were English on every install until this release, which meant a Dutch household got a
      Dutch countdown and then an English explanation of why the machine was going off.

### H7. Later bedtime tonight

The one control bedtime never had. Screen time could always be topped up three ways; bedtime could
only be edited, which meant remembering to put it back. Several items below check that it *stops*
on its own — an extension that outlived the night would be worse than no extension at all.

**There is a way back since `v0.10.0`** (`O74`, closed): **Back to normal** appears beside the
running extension and shortens it to fifteen minutes from now, never less — the last item below.

- [ ] **It moves tonight's bedtime.** With a window covering now, press **+30** on the Curfew card.
      The toast says *"Bedtime pushed back 30 min"*, and the shutdown that was due now falls 30
      minutes later. Leave it running long enough to see the new time actually arrive.
- [ ] **Two presses stack.** Press **+30** twice → the second must add to the first (an hour), not
      swallow it. The card's *until* time is the check: it moves twice.
- [ ] **It reaches the enforcer at once.** Let the bedtime countdown start, then press **+30**
      mid-countdown → the pending shutdown is **aborted immediately** (`shutdown /a` as admin says
      "no shutdown in progress"). Not within 30 seconds — at once. The warning countdown defaults
      to 60s, so a delay here is the machine powering off after you rescued it.
- [ ] **It survives a reboot.** Extend, then restart the PC before the extension runs out. The
      extension is still in force afterwards. It is stored as a moment in time rather than a
      countdown, so also check the case that shape exists for: **an extension granted before
      midnight that runs past it** must not expire at 00:00 and shut the machine down mid-way
      through the time you granted.
- [ ] **Saving the curfew form does not undo it.** Extend, then open the Curfew card, change
      something unrelated (a warn time) and **Save**. The extension must still be in force. The
      form does not post the extension, so a naive save would silently discard it — this is the
      one failure mode a parent would hit by accident, on the same card, minutes later.
- [ ] **It cannot switch a disabled curfew on.** With curfew **off**, press +30. Nothing about the
      evening changes — no window opens, no shutdown is scheduled. Extending a bedtime that does
      not exist must not create one.
- [ ] **Back to normal keeps the warning.** With a window covering now, press **+60**, then
      **Back to normal**. The card's *until* time must jump to fifteen minutes from now, and HIS
      screen must get the *bedtime in 15 minutes* notice straight away, then 5 and 1, then the
      shutdown — the same sequence as with no extension at all. Pressing it again must change
      nothing, and with no extension running the button must not be shown.
- [ ] **A spent screen-time budget is admitted, not hidden.** Run the daily budget out, then press
      **+30**. A second warning appears beside the success toast: *"Screen time is already used up,
      so the PC will still lock"* (or *shut down*, matching your configured action), pointing you at
      **Add bonus time today**. Bedtime and screen time are independent limits; without this the
      dashboard reports success and the machine locks anyway.
- [ ] **A partly-spent budget says how much is left.** With fewer minutes left than you are adding
      — e.g. 20 minutes remaining, press **+60** — the note reads *"Only 20 min of screen time is
      left."* rather than claiming the whole hour is usable.
- [ ] **The clock cannot be used to stretch it.** As HIM, change the Windows time zone after an
      extension is granted. The extension must still end when it was going to: it is anchored to
      the trusted clock, the same reading curfew itself enforces against.
- [ ] **It is recorded.** After extending, **Usage history** shows a `curfew_extended` row with the
      minutes and the new time, and the access log carries the same event. A parent control that
      moves bedtime and leaves no trace is the one an older child learns to use.
- [ ] **The child is told nothing.** Open `/ask` as HIM after extending. No bedtime, no extension,
      no *until* time — `/ask` never reveals the curfew schedule, because a bedtime handed to the
      child is a map for planning around it. They simply notice the machine did not shut down.

### H8. The provider probe (never run on Windows)

The only thing on this machine that runs a program as HIM on a schedule, and the only thing that
makes it contact anyone. `session::run_probe_in_session` reuses the capture helper's launch with a
second pipe for stdin; none of it has executed. A batch file will not do for any of these: the probe
is launched directly, not through `cmd.exe`.

- [ ] **A probe runs and its answer lands.** Copy a small program into `C:\Program Files\HostHealth\`
      that reads stdin and prints `{"questions":12,"minutes":5}`. On the Integrations card, under
      *Check from this PC*, enter its file name and `5` minutes, and deposit any text as the secret
      (`POST /api/providers/studygo/secret` with `{"secret":"x"}`). Within a minute of HIM being
      signed in and unlocked the line under the row must read *Checked at … · 12 questions ·
      5 min practised · +N min*, and *Today* must show the grant. Proves: the token, both pipes, the
      launch as HIM, the parse, and the judge.
- [ ] **The secret reaches stdin and nothing else.** A probe that prints the length of what it read
      must report the deposited secret's length. While it runs, Task Manager's command-line column
      for the probe must not show the secret.
- [ ] **A hung probe is killed, and the service does not wait for its children.** A probe that
      starts a child process and sleeps: about a minute after the run the row must show *Check
      failed: probe did not finish within 60s*, and the dashboard must answer throughout.
- [ ] **A flooding probe is refused.** One that prints 20 KB: *Check failed: probe wrote more than
      4096 bytes*.
- [ ] **A probe he swapped is not the one that runs.** As HIM, try to overwrite the probe in Program
      Files: access denied. That is the ACL from §B doing this feature's whole job.
- [ ] **Nothing runs while he is signed out or locked.** Lock the session and wait past the
      interval: the *Checked at* time must not move.
- [ ] **A grant is announced, every time.** With a ladder set and a probe that reports enough,
      the box on his screen must read *Nice — N more minutes of screen time for your practice.*
      titled as the system, **not** *Message from your parent* — that title belongs to §H9 and
      confusing the two is the thing `child_notice_title` exists to prevent.
- [ ] **The shortfall notice follows the switch.** Set the interval to 5 minutes and leave a probe
      reporting less than the lowest rung for half an hour. With *Tell him at every check* **off**
      — the default — exactly **one** notice must appear, naming the nearest rung and what he has
      done so far. Tick the box and the next check must speak again, with the newer numbers. One
      item rather than two because it is one code path and one screen; the rationing itself is
      decided off Windows and pinned in `probe_runner.rs`.
- [ ] **A notice the OS refused is not counted as said.** Sign him out, let a check refuse while
      the console is empty, then sign him back in. The reminder must still arrive at the next
      check. This is the assertion that cannot be tested off Windows: only the real
      PC decides what a signed-out console returns, and `notify_child` records the day only when the
      message was taken.
- [ ] **The settling period is measured in screen time, not in the clock.** Set *first check
      after* to `3`, restart the service, and sign him in. Nothing must be asked for the first
      three minutes he is actually at the machine. Then the part that only Windows can answer:
      before those three minutes are up, sign him out and back in. The wait must **not** restart —
      the first check must still land at three minutes of accrued screen time. This is the whole
      reason the period reads `usage_state.json` rather than a session start, and a sign-out is the
      one way to tell the two apart.
- [ ] **A stopped scheduler says so, on the card that owns it.** With a probe configured, kill the
      service (`nestwatch unlock`, then `sc stop HostHealthService`) with the dashboard open in
      another browser, wait three
      minutes, and reload from a machine that can still reach it — or simply read the card after a
      restart that fails. The line under *Check from this PC* must lead with *This PC has stopped
      checking …* — then, for an integration with no gate, *Limits still apply; only earning has
      stopped*, and for one with a gate, *Until a check works again the gate is lifted — his
      normal limits apply, not the 35 min*, because a check that cannot run lifts the gate. The
      *enforcement alive* banner on the Today card must **not** be the thing that changes; it means
      limits are off, and they are not.
- [ ] **The gate caps his day, and the daily limit is untouched.** Set the daily limit to 120 and
      give the integration a gate: allowance 35, bar 15 questions. With HIM signed in, the Today
      card must show **35 minutes** of budget while the dashboard's own daily-limit box still reads
      **120**. Let him sit until it runs out: the lock must arrive at 35 minutes, with the normal
      warning. This is the assertion the whole model exists for and it cannot be read off any
      single number — it is the *pair* that is the property.
- [ ] **The off switch hands the day back, on the machine.** With the gate binding at 35, switch
      the integration off in the dashboard. Within one tick the Today card must read **120**, and
      the child must not be locked. Switch it on again: back to 35. Then use **Remove** instead:
      120 again, and it must stay 120 across a service restart.
- [ ] **A parent's grant reaches a gated child in full.** Gate binding at 35, grant 30 minutes from
      the dashboard. The budget must become **65**, not 35 — the round reopens. This is what
      "unlock the PC and give him another try" is, and the arithmetic that makes it work is the one
      thing a reading of the config cannot confirm.
- [ ] **Meeting the bar gives exactly the normal day.** With a rung at 10 questions worth 16 and a
      bar at 15, have the probe report 12 questions: budget **51**. Then 15: budget **120** — not
      136. Then let the probe report 0: it must stay 120 for the rest of the day.
- [ ] **He is told the moment the gate opens.** With the gate binding at 35 on a 120-minute day,
      have the probe report counts that meet the bar. One notice must appear on his screen —
      *Practice done — studygo no longer caps your screen time today* — and a later report that
      meets the bar again must not repeat it. Then set the allowance to 120 and repeat: the bar is
      met, the Today card does not move, and nothing is said about the gate.
- [ ] **A broken check hands the day back, and says so.** With the gate binding, rename the probe
      program so it cannot run. Within one interval the card must read *This PC has stopped
      checking* **and** the budget must return to 120. Put the program back: the gate binds again
      at the next check. Note what this confirms deliberately — a child who disconnects the network
      gets the same result, which is the trade `docs/PLUGIN-SYSTEM.md` records.
- [ ] **`doctor` separates the two loops.** Run `nestwatch doctor` on a machine with a probe
      configured and the service running. Enforcement must report `checked in Ns ago` **and** a
      second line must read `earned-time checks running (studygo), last look Ns ago`. With no probe
      configured, the second line must be absent entirely rather than saying nothing is wrong.

### H9. A message you typed (never run on Windows)

The same path the countdown warnings use, so the mechanism is not new — what is
new is that the text comes from a box on your dashboard, and that the answer claims to know whether
it was shown.

- [ ] **It arrives, verbatim, under your heading.** With HIM signed in and unlocked, type
      *"Dinner in ten minutes."* under the live view and press Send. The box on his screen must show
      exactly that, titled *Message from your parent* — not *Screen time*. The dashboard must say
      **shown on his screen**.
- [ ] **The delivered flag is honest.** Sign him out, leaving the machine at the sign-in screen, and
      send another. The dashboard must say **nobody is signed in at that PC right now**, and the
      text must stay in the box so it can be sent again. This is the assertion that cannot be tested
      off Windows: `FakeControl` is scripted to fail, but only the real PC decides what a
      signed-out console actually returns.
- [ ] **It clears itself.** Send one and leave it. It must disappear after about thirty seconds
      without anyone clicking, which is `notice::LIFETIME` — and is the reason the dashboard
      calls this a nudge rather than a note.
- [ ] **A long message does not become a wall.** Send 500 characters. It must display without
      pushing the buttons off screen, and 501 must be refused by the dashboard before it is sent.

### H10. `install`'s sessions note and `--revoke-sessions` (never run on Windows)

The only Windows-only code in `v0.10.0`: two lines inside `deploy`, between stopping the service and
copying the binary, where the sessions file is read and — on request — emptied while nothing can
write it back. Everything else about the feature is tested off Windows; this is the window.

- [ ] **It counts, and keeps them.** With your phone and a laptop both signed in, run `install`
      again from an elevated console and set the same password. After *Installed.* it must print
      *2 devices are still signed in and stay signed in …*, and both devices must still be signed in
      once the service is back.
- [ ] **`--revoke-sessions` ends them all.** The same, with `install --revoke-sessions`: it must
      print *Signed out 2 devices …*, and both devices must land on the login page once the service
      is back — not after the next restart, which is what writing the file while the service still
      ran would have given.
- [ ] **Nobody signed in is said, not skipped.** With no devices signed in,
      `install --revoke-sessions` must print *No devices were signed in.*

### H11. The PC is one device to the lockout, whichever address it uses (new in 0.11.0)

Every address from 127.0.0.1 to 127.255.255.254 leads back to the PC, and each used to count as a
separate device, so a program on the PC got five password guesses a minute from every one of them.
They now count as one. The server half is tested off Windows; what is not is the premise — that a
standard Windows account can connect from any of those addresses at all. These two prove both.

- [ ] **A second loopback address inherits the lockout.** Signed in to Windows as **him**, in a
      normal (not elevated) PowerShell, write a wrong password to a file and send it five times
      from one address, then once from another, all within a minute:
      `'{"password":"wrong"}' | Out-File -Encoding ascii body.json`, then
      `curl.exe -k -s -o NUL -w "%{http_code}\n" --interface 127.0.0.7 -H "Content-Type: application/json" -d "@body.json" https://127.0.0.1:<port>/login`
      five times, and the same once with `--interface 127.0.0.8`. **Expect** `401` five times and
      then `429`. A `401` on the sixth means the second address got a fresh quota; an error from
      curl about the interface means Windows refused the address, which is worth recording too.
- [ ] **The guesses reach the dashboard.** Within half a minute, whether the screen-time rules
      are on or paused, *Refused today* on your phone has a row reading *5 · wrong passwords
      refused on the sign-in page — nobody was let in*. The sixth attempt is not in it: a
      locked-out device is turned away before any password is checked.

### H12. Names with a `*`, and a limit set after the play (new in 0.12.0)

A limit or blocklist entry without a `*` names one program; with one at an end it reaches every
match, programs and pages alike, and a limit set mid-day starts from what was already played.
Everything below was built and tested off Windows, so none of it is known to work on the PC. Have
him play Roblox for at least ten minutes first.

- [ ] **A plain name reaches only that program.** With Roblox running, add a per-app limit named
      `Roblox` and click into another field. **Expect** the line under it to read *Reaches nothing
      running now*. Change it to `*roblox*`: **expect** *Reaches now: RobloxPlayerBeta.exe*. A blank
      line means the owner lookup failed; check the service log for *cannot tell which processes are
      the child's*.
- [ ] **A limit set after the play is already used up.** Give `*roblox*` a limit under the minutes
      he has played and press Save. **Expect** a question first: *Saving closes \*roblox\* (N of M
      min) now*. Confirm: **expect** Roblox to close within thirty seconds, and the per-app row to
      read more used than the limit. That proves the day's running count is kept on Windows and a
      new limit starts from it.
- [ ] **A page counts and closes.** With the limit spent, open roblox.com in Edge and leave it in
      front. **Expect** Edge to close within thirty seconds.
- [ ] **The blocklist follows the same rule.** Remove the limit. Add `Roblox` to Blocked apps:
      **expect** Roblox to keep running. Change it to `*roblox*`: **expect** Roblox to close at
      once, and Edge too while it shows a Roblox page.
- [ ] **The count runs with no rules set.** Remove every rule, have him play for two minutes, then
      add `*roblox*` with a 1-minute limit. **Expect** the question on Save and Roblox closed.

### H13. Routines that run themselves, integrations, and the sign-in limits (never run on Windows)

These shipped in 0.6.0 and 0.7.0 with no item anywhere in this file, which was `O87` until this
section: scheduled routines, the integrations registry with its once-a-day grants, and the sign-in
limits. Each turns on wiring this project's real defects have lived in — the trusted clock, a latch
that must survive a restart, a scope that must hold — and none of it has run on the PC. The
integration items need its pairing link and `curl.exe`, run from another device on the home network;
`<PC>` and `<port>` are what the dashboard's own address uses.

- [ ] **A scheduled routine starts and hands back by itself.** Under **Routines**, save one with a
      60-minute limit and a schedule that opens 5 minutes from now and closes 10 minutes later.
      **Expect** the Today card to read *Routine <name> is running now* and show its limit once the
      window opens, and the line to go and the usual limit to return when it closes, with nothing
      pressed. That proves the schedule is read on the PC's own trusted time and that handing back
      needs no timer rewriting the settings.
- [ ] **His time zone does not move the window.** With a routine's window an hour away, change the
      time zone as **him** (a standard account may). **Expect** the routine not to start early, and
      *Refused today* to count a clock change. That proves a schedule reads the anchored clock, not
      the one he can set.
- [ ] **A change made during the window is kept.** While a routine runs, change your everyday limit
      and save. **Expect** the new everyday limit in force when the window closes, not the old one.
      That proves a schedule chooses which settings apply rather than writing over them.
- [ ] **An integration's earned time lands once a day.** On the **Integrations** card, press
      **Pair** for one and copy the link. From another device: `curl.exe -k -c jar.txt "<link>"`,
      then `curl.exe -k -b jar.txt -H "Content-Type: application/json" -d "{}"
      https://<PC>:<port>/api/extra-time` twice. **Expect** the Today card's bonus to grow by the
      integration's reward once, not twice. The reward comes from the PC's own registry, which is
      why the body is empty.
- [ ] **The once-a-day rule survives a restart.** After the item above, restart the service from an
      elevated console (`nestwatch unlock`, `sc stop HostHealthService`, then
      `sc start HostHealthService`) and send the
      same request again. **Expect** no second grant. That proves the day's latch is on the PC's
      disk, not in memory.
- [ ] **A retried grant gets its first answer.** Send the request twice more with `-H
      "Idempotency-Key: try-1"` on both. **Expect** the same answer both times and the bonus
      unchanged by the second. That proves a phone whose reply was lost is told what happened rather
      than paid again. A different body under the same key changes nothing for an integration, whose
      minutes the PC never reads; only your own grants from the dashboard are refused for that.
- [ ] **Turning an integration off stops it without unpairing.** Switch its toggle off on the
      Integrations card and send a grant: **expect** it refused. Switch it back on and send again
      the next day: **expect** it accepted, with the same jar, no new pairing. That proves the
      toggle is the off switch and pairing is not.
- [ ] **An integration cannot act as you.** With the integration's jar, ask for
      `https://<PC>:<port>/api/rules`. **Expect** a refusal. That proves a paired app's sign-in
      reaches only the routes it was paired for.
- [ ] **Signing one device out leaves the rest.** Sign in on two devices. On one, under **Signed-in
      devices**, press **Sign out** beside the other. **Expect** the other to land on the sign-in
      page at its next action and this one to stay signed in. That proves revoking a device is per
      device on the PC's own store.
- [ ] **A sign-in ends after 30 days, however much it is used.** Note the day a phone first signs in
      and use it daily. **Expect** it to be asked to sign in again on day 30 (`SESSION_MAX_DAYS`).
      Long, so do it alongside the rest of the list rather than in one sitting.

### H14. Extra time today on one app or group (new in 0.13.0)

Under each limited app and group on the Today card, **+15 / +30 / +60** raises that one limit for
today only. The saved limit is never changed; the raise is kept with today's date and stops counting
at midnight, so nothing has to run then. Tested on the development machine through the real enforcer
loop (`tests/enforcer_app_extra.rs`) and over HTTP (`tests/app_extra.rs`); none of it has run on the
PC.

- [ ] **More today keeps one app open past its usual limit.** With `*roblox*` limited to 30 minutes
      and more than 30 used today, so Roblox is being closed, press **+30** under its row on the
      Today card. **Expect** the row to read *+30 min today, until midnight* with its limit at 60,
      and Roblox to start and stay open. Then open the rules: the limit there still reads 30. That
      proves the raise reaches the enforcer on the PC and leaves the saved limit alone.
- [ ] **It is gone by itself the next morning.** Leave a raise in place overnight, once with the PC
      on at midnight and once with it off. **Expect** the row the next day to show the usual limit
      with no *+… today* line, and Roblox closed at the usual limit again. That proves the day it
      was given is the only day it counts, with nothing having to run at midnight.
- [ ] **His time zone does not stretch it into tomorrow.** With a raise in place, change the time
      zone as **him** to one several hours behind, before midnight. **Expect** the raise to end at
      midnight on the PC's anchored clock, and *Refused today* to count a clock change. That proves
      the raise reads the same trusted day as the budget.
- [ ] **The ✕ takes it back now, and asks first when that closes something.** Press ✕ beside *+30
      min today* while Roblox has been used for less than its usual limit: **expect** no question
      and the row back at the usual limit at once. Raise it again, play past the usual limit, and
      press ✕: **expect** a question saying Roblox closes now, nothing sent if you cancel, and
      Roblox closed at the next check if you confirm. That proves taking it back reaches the
      enforcer as fast as the raise did, and that a mistaken tap cannot end his game.
- [ ] **He is told again when a raised limit runs out.** Let Roblox be closed at its usual limit (he
      sees the notice), raise it by 15, and let him play on. **Expect** Roblox closed again when the
      15 run out, with a second notice naming the new limit, and two *app stopped* rows in the
      history. That proves the notice repeats when the limit changes, not on every relaunch.
- [ ] **A raise on a group lifts the whole pool.** With a group holding two games under one shared
      limit, press **+15** under the group. **Expect** the two games to share the extra 15 between
      them. That proves the group was raised, not one of its members.
- [ ] **The daily limit still ends the day.** With the overall daily limit nearly used, raise an app
      by 30. **Expect** a warning that screen time ends in so many minutes at the daily limit, and
      the PC to act at the daily limit although the app has time left. That proves the two limits
      stay separate and you are told so.

### H15. What he does on the PC, by day, week and month (new in 0.14.0)

The Activity card replaces the Screen time card: **Day**, **Week** and **Month** tabs, every app he
used listed by on-screen time whether it has a limit or not, and a bar per hour for a day. The PC
now also counts each day's minutes hour by hour. Driven in a browser against a seeded instance and
tested over HTTP (`tests/screentime_period.rs`); none of it has run on the PC.

- [ ] **Today's hours appear after the update.** Update, and on the first full day after it let him
      use the PC for an hour, then open Activity → **Day**. **Expect** a bar in the hours he was on
      and none in the hours he was not, adding up to about what *Today's screen time* says. Days
      from before the update, and the update day itself if he used the PC before installing it,
      say they have no hours. That proves the enforcer on the PC counts the hour of every minute it
      counts.
- [ ] **An app without a limit is listed.** Have him use an app nothing limits — Notepad, a game you
      never added — for ten minutes. **Expect** it in Activity's app list for today with about ten
      minutes. That proves the list is every app the helper saw, not the limited ones.
- [ ] **A day the PC was off is hatched.** Leave the PC off for a whole day, then open **Week**.
      **Expect** that day's column hatched, and its label and the day list to say *not measured*,
      never 0 min. That proves a dead enforcer still cannot look like a quiet day.
- [ ] **Stepping back a week and a month works.** On **Week**, press **‹** twice and **Today**; on
      **Month**, press **‹** once. **Expect** the title, the bars and the app list to move each
      time, **›** to be unavailable on the current period, and every figure to match the download
      for those days. That proves the PC answers for any period it still holds.
- [ ] **A limited app's +15 still works on the Today card.** With a limited app's row on the Today
      card, press **+15**. **Expect** what §H14 expects, and Activity to list the app with its time
      in front and, when chosen, the time that counted toward its limit. That proves moving the
      lists off the Today card left its limit rows working.

### H16. The service lock, the password gate and the two ways back (new in 0.14.0)

`install` now locks HostHealthService, so Stop, Disabled and `sc delete` are refused even to an
administrator, and it asks for the dashboard password — or the one-time recovery code it prints —
before it changes or removes an existing setup. `nestwatch unlock` lifts the lock; the service puts
it back whenever it starts. Tested off Windows as far as a machine without services allows
(`src/protection.rs`, `tests/cli.rs`).

**Run on the PC after 0.14.0, and reported working on 2026-12-22.** The report was for the section
as a whole, so its boxes stay open. Three items have changed since and are worth doing again with
0.16.0: the upgrade, the recovery code and `--forgot-password`.

- [ ] **A fresh install locks the service and prints a recovery code.** If an older version is
      installed, run `sc sdshow HostHealthService` first and keep the output; then install, and
      run it again. **Expect** a `Recovery code: XXXX-XXXX-XXXX-XXXX` line at the end of `install`,
      and the `D:` part afterwards to hold exactly these four entries, in any order:
      `D:(A;;CCDCLCSWRPWPDTLOCRRCWD;;;SY)(A;;CCLCSWRPLOCRRCWD;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)`.
      An `S:` part after it is not touched. The output from before should be Windows' default,
      `D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)`.
      `doctor` says *is locked*, and Recent access has **no** *Service lock was off* row. That
      proves `install` locks the service before starting it, so the start finds nothing to put back.
- [ ] **Stop, Disabled and delete are refused, even to you.** From an elevated console: Services →
      HostHealthService → **Stop**; then its startup type → Disabled; then
      `sc delete HostHealthService`. **Expect** *Access is denied* each time (`sc` says error 5)
      and the service still running. Then Task Manager → Details → `host-health.exe` → **End task**:
      **expect** it back within about 5 seconds. That proves the lock holds against an
      administrator, and that ending the process, which no lock can refuse, is still undone.
- [ ] **`unlock` lifts it, and the next start puts it back.** `nestwatch unlock`, and give the
      password. **Expect** *Unlocked*, and `sc stop HostHealthService` to work. Then
      `sc start HostHealthService` and `sc sdshow HostHealthService`. **Expect** the locked string
      from the first item, `doctor` to say *is locked*, and in Recent access a *Service lock was
      off; put back when it started* row after the *Service unlocked at the PC* row. That proves the
      service relocks itself, and that the lock never shut SYSTEM out of its own service.
- [ ] **An upgrade asks for the password and leaves the service locked.** Run `install` over the
      existing setup, give the password when asked for the *current* one, and press Enter when asked
      for a new one. **Expect** *Keeping your current password*, no recovery code, and it to
      finish, `doctor` to say *is locked*, and no new *Service lock was off* row. Run it again and
      type a wrong password three times: **expect** a refusal, nothing changed (the dashboard still
      takes the old password), and one *Wrong password at the PC (install)* row.
- [ ] **The recovery code works once, in place of the password.** Run `install` and type the
      recovery code (any case, with or without dashes) when asked for the current password.
      **Expect** a **new** code at once, before it asks you to set a password (Enter does not keep
      the old one here), then for it to finish with your rules intact and no second code, and a
      *Recovery code used at the PC (install)* row. Run `install` once more with the **old** code:
      **expect** a refusal. That proves a code works once and is replaced at once.
- [ ] **Uninstall asks first and leaves nothing behind.** `nestwatch uninstall`, and give the
      password. **Expect** *Uninstalled.*, `sc query HostHealthService` to say it does not exist,
      and `C:\Program Files\HostHealth` gone. That proves `uninstall` lifts the lock before it
      removes the service. Then run `nestwatch unlock` and give the password: **expect** it to say
      *HostHealthService is not installed*, not *Unlocked*, and no *Service unlocked* row.
- [ ] **Headless runs take the variable, and refuse without it rather than wait.** Set
      `$env:NESTWATCH_CURRENT_PASSWORD` to the password (and `$env:NESTWATCH_PASSWORD` for
      `install`), then run `cmd /c "nestwatch.exe install < NUL"`, the same for `unlock`, and last
      for `uninstall`. **Expect** each to finish without asking anything. Reinstall, clear the
      variable, and run `cmd /c "nestwatch.exe uninstall < NUL"`: **expect** it to stop at once
      with a message naming `NESTWATCH_CURRENT_PASSWORD`, not to wait for typing.
- [ ] **`--forgot-password` gets you back knowing neither secret, and you notice.** With the phone
      signed in, run `install --forgot-password`. **Expect** no question about the current
      password, only a new one; then: the new password works, and the old one and the old recovery
      code do not; the phone is signed out and signs back in by scanning the printed QR; the rules
      are intact; a new recovery code is printed; and one *Password reset at the PC; every device
      signed out* row.
- [ ] **Three wrong answers end by naming both ways back.** Run `nestwatch unlock` and type three
      wrong passwords. **Expect** *That is neither the password nor the recovery code.* after each,
      and a refusal that names the recovery code and `nestwatch install --forgot-password`.
- [ ] **A reboot keeps the lock and adds nothing.** Restart the PC. **Expect** `doctor` to say
      *is locked* and no new row in Recent access. That proves a normal start finds the lock in
      place and records nothing.

### H17. Warnings before an app's own limit (new in 0.14.0)

An app's own limit, a `*` limit and a group's limit now warn at 15, 5 and 1 minutes before they
close an app, as the PC's budget does, and each warning shown is kept in the history as
`app_countdown`. Tested through the enforcer loop off Windows (`tests/enforcer_app_countdown.rs`);
no such popup has been shown on the PC.

- [ ] **An app's limit warns three times, then closes the app.** On a day he has not used Notepad
      yet, give it a 17-minute limit and keep it open while he uses the PC. **Expect** popups about
      2, 12 and 16 minutes in, naming the app as Windows does: *Notepad.exe: 15 minutes left
      today.*, then *… 5 minutes left today — good time to save.*, then *… 1 minute left!*; at 17
      minutes it closes with the usual notice; and three `app_countdown` rows in **Usage
      history**, reading *Notepad.exe: 15 min left*, *… 5 min left* and *… 1 min left*, none for
      a popup you did not see.
      That proves the warnings reach his screen and the history.
- [ ] **No app warning when the PC's time ends first.** With the daily budget set to lock, set
      today's limit to 20 minutes more than he has used, and give Notepad, unused today, a
      30-minute limit; keep it open. **Expect** the PC's three warnings (*… of screen time left*)
      and no *Notepad.exe: … left today* popup: by the time Notepad would warn, the PC has less
      time left or is locked. That proves the two countdowns do not pile up for one ending.

### H18. A video nobody touches (new in 0.14.2)

A limit on a page used to stop counting three minutes after the last key press or mouse movement.
Tested off Windows from the watcher's timers to the close
(`rules::a_video_nobody_touches_is_closed_at_its_limit`); the loop that feeds those timers runs only
on the PC.

- [ ] **An untouched video spends its limit.** Give a group `Test` the word `youtube` and a limit of
      6 minutes. As him, start a YouTube video longer than that in Chrome, in front, and touch
      neither mouse nor keyboard. **Expect** Chrome to close after about 6 minutes, and the Today
      card to have shown the group's web minutes rising past 3. That proves page time goes on without
      input. If the screen locks itself first, lengthen that setting for the test: a locked screen is
      meant to stop the count.

### H19. Requests end at midnight (new in 0.14.3)

A request nobody answers is ignored from midnight on and its row is deleted. Both are tested on every
platform, and the Windows runner also deletes one inside a folder locked as `install` locks the data
folder. What is left for the PC is the service itself doing it, as SYSTEM and by the clock, and a real
phone showing the buttons.

- [ ] **An unanswered request is gone the next day, from the disk too.** As him, send a request with
      the reason `midnight test` and answer nothing. The next day, with the PC on for a minute,
      **expect** no request on the dashboard and nothing about one on his page. In an administrator
      window, `findstr /c:"midnight test" C:\ProgramData\HostHealth\time_requests.jsonl` must print
      nothing. That proves the service could rewrite the file, not only ignore the row.
- [ ] **Approve and Deny are in sight on your phone.** Have him send a request with a long reason and
      open the dashboard on your phone. **Expect** the whole reason, and both buttons under it, without
      swiping sideways. From 0.15.0 there is a list of amounts above them, set to what he asked for:
      pick another and approve. **Expect** *Granted* with that amount, and the same amount on his page.

### H20. Messages in the corner, and what still closes (new in 0.16.0)

Every message on his screen now opens in the bottom right corner instead of the middle. The window was
run and photographed under Wine on a Mac, and the Windows runner opens two and closes them; neither is
his PC, his games or his screen. The notice on your dashboard is tested on every platform.

- [ ] **A message does not interrupt a game.** While he plays in a window or in borderless full
      screen, send *"Dinner in ten minutes."* from your dashboard. **Expect** a dark card in the
      bottom right corner, above the taskbar, with a sound; his keys keep working in the game; a click
      on the card closes it, and without a click it leaves after about thirty seconds. That proves the
      helper opens on his desktop without taking the keyboard.
- [ ] **Two messages stack.** Send two within a few seconds. **Expect** the second above the first,
      both readable.
- [ ] **In exclusive full screen the message is still seen.** In a game set to *Fullscreen*, not
      *Borderless*, send one more. **Expect** it in the corner or as the old box in the middle, and
      never nothing while the dashboard says **shown on his screen**. That is the one case the corner
      gives up on by itself. If nothing appears, note the game: Windows did not report it as full
      screen.
- [ ] **Your dashboard says what still closes.** With a daily limit set, give Notepad a limit two
      minutes above what it has used today and keep it open. Press **+15** beside *Add bonus time
      today*. **Expect** a yellow notice naming Notepad with a button; press the button, and the
      notice goes and Notepad stays open past the old limit. That proves the notice reads what is
      open on the PC.

## Troubleshooting

- **Can't connect from another device** → network is likely "Public"; set it to Private, or
  confirm the rule: `netsh advfirewall firewall show rule name=HostHealthService`. Also confirm
  both devices are on the same subnet (the rule is `remoteip=LocalSubnet`).
- **Screenshot is black / "no active console session"** → no user is logged in at the physical
  console (RDP / fast-user-switching / lock screen aren't captured). Log in at the machine.
- **Lock does nothing under the service** → same root cause as a black screenshot: the lock is
  launched into the active console session via the helper, so it needs a user logged in at the
  physical console. (In dev `run` mode it locks directly.)
- **Install stops with "must be run from an elevated console"** → exactly that: right-click
  PowerShell/Command Prompt → *Run as administrator*, then re-run. `install`/`uninstall` check for
  elevation before touching anything, so a non-elevated run fails fast and leaves nothing behind.
- **Install fails "Access is denied (os error 5)" writing config.json** (older builds, or if the
  check is bypassed) → the data dir got ACL-locked to Administrators and then the write ran under a
  non-elevated token. Fix: run from an **elevated** console. If a locked, empty
  `C:\ProgramData\HostHealth` was left behind, remove it first (elevated): `rmdir /s /q
  C:\ProgramData\HostHealth`.
- **"must be run from an elevated console" even in an Administrator window** → the account itself
  isn't an admin. Confirm with `net localgroup Administrators` (your username must be listed), or
  use an admin account.
- **Install fails "icacls … refusing to continue"** → the ACL step failed for another reason; the
  step is intentionally fatal so a half-hardened install never claims success.
- **`sc stop` works** → the lock is off: `doctor` says *is not locked*. `install` puts it back, and
  so does the service's next start, which leaves a *Service lock was off* row in Recent access. If
  those rows keep appearing, someone is lifting it — see the README's *Tamper-resistance* limits.
