# Changelog

All notable changes to Nestwatch. Dates are the release-tag dates.

A released entry is normally left alone; `git` holds what it said. The one exception is a
**safety claim discovered to be false** — that gets corrected in place, quoting the sentence it
replaces, because a reader meeting it under a released heading has no way to know a later entry
retracts it. `0.6.0`'s integration note is the first and so far only case.

## [0.16.0] — 2027-01-01

### Added

- **After you give more time, the dashboard says what still closes.** Every limit is separate: extra
  time for the PC, a later bedtime or an approved request leaves an app's own limit and its group's
  where they were, so a game could close seconds after you extended the day. Now a notice names each
  limit that would close an open app before the minutes you gave are used, or that is used up already,
  with a button that raises that one by the same minutes. It stays until you use it or close it. It
  also appears after you save the limits form with a higher limit. The phone app does not show it.
- **Saving limits while a scheduled routine is running says so.** They start when the routine ends,
  and until now the page said only "Rules saved".

### Changed

- **Messages on your child's screen appear in the bottom right corner.** They used to open in the
  middle, over the game, and took the keyboard, so the next key closed them unread. Now they stay
  above other windows without interrupting: your child can go on typing or playing, and a click on
  the message closes it. They still leave after thirty seconds, and two at once stack. While a game
  has the screen to itself (exclusive full screen) nothing can appear over it, so there the old box
  in the middle is still used. Windows' own shutdown notice is not Nestwatch's and has not moved.

## [0.15.0] — 2026-12-31

### Added

- **You choose how many minutes to give.** Each waiting request has a list of amounts beside Approve,
  set to what your child asked for. Pick another to give less or more; leave it, and approving is one
  tap, as before. Your child's page says how many minutes were given, not how many were asked for.
  The phone app has no such list and still gives what was asked for.

## [0.14.3] — 2026-12-29

### Changed

- **A request for more time lasts until midnight.** It used to wait for an answer for ever. One from
  last year could still be approved, and its minutes went into today. Now a request nobody answered is
  gone when its day is over, which is also when the extra minutes you give run out. The service
  deletes it, with what your child wrote as the reason; Recent access still shows that they asked and
  for how many minutes. Installing this version deletes the old ones waiting now.
- **Your child's page says where a request stands.** One still waiting is shown when the page is
  opened again, so nobody has to guess whether it was sent. Yesterday's answer no longer stays up.
- Buttons one size up from the smallest are now as tall as those on a touch screen; they were shorter.

### Fixed

- **On a phone, Approve and Deny were out of sight.** They sat in the last column of a table wider
  than the screen, past its right edge, and nothing showed that it could be swiped. They are now under
  each request, and beside it on a wide screen. A long reason is shown in full.
- **A request could be dropped while your child was told it was sent.** Only so many may wait at once,
  and requests nobody had answered counted for ever, so a full queue stayed full. Old ones no longer
  count, and a request there is no room for says so.
- **"Waiting for a parent to reply" stayed on your child's page after the answer had come**, above it.
- Answering a request that is no longer waiting says that, and the list is read again.

## [0.14.2] — 2026-12-22

### Changed

- **What you came for is at the top of the dashboard.** A waiting more-time request comes straight
  after the summary, and *Today's screen time*, with its +15 / +30 / +60, after that. On a phone
  they were about six and two screens down. The screenshot box stays small there until there is a picture,
  and the note on how app names match is given once instead of twice.
- **Small buttons are taller on a touch screen**, so +15 is harder to miss for +60, and **Kill** and
  ✕ are easier to hit on purpose.
- Libraries updated to their latest patch releases, the one that serves HTTPS among them.

### Fixed

- **A video nobody touches now counts toward its page limit.** Page time stopped three minutes after
  the last key press or mouse movement, so a video left to play ran past any limit on a word like
  `youtube` or a name like `*youtube*`, and was never closed. A page in front now counts for as long
  as the PC is unlocked, as a program already did while it ran. A page left open in front of an empty
  chair therefore counts too. The Activity card is unchanged: it still shows only the time somebody
  was at the keyboard or mouse.
- **Faint and coloured text is readable in both themes.** In the light theme "Enforcement running"
  and the minutes left had contrast of 1.96:1 and 1.76:1, against the 4.5:1 that WCAG AA asks, and
  small grey text fell short in both. The test for this compared solid colour pairs only; it now also
  measures coloured and faded text.
- **The README and the website said idle time does not count toward the daily limit. It does**, and
  always has: the limit counts while somebody is signed in and the screen is unlocked. Only locked
  and signed-out time is left out.

## [0.14.1] — 2026-12-22

### Changed

- **A routine update no longer makes you choose a password.** After you type your current password,
  `install` lets you press Enter to keep it, where it used to ask for a new one, twice, every time.
  Typing a new one still sets it. Somebody let in by the recovery code or by `--forgot-password`
  does not know the password, so they still choose one.

### Fixed

- **A warning says the minutes there are.** When a routine or an edit lowered a limit to just above
  what was already used, the child was told the threshold it had passed: "15 minutes left" with 6 to
  go. Now it says 6. The same goes for the PC's own time and for bedtime.
- **`install` no longer promises a recovery code it does not print.** It said the code comes "at the
  end" on every run, and most updates keep the code you have.
- **A recovery code is spent as soon as `install` accepts it**, as `uninstall` and `unlock` already
  did, and the new one is shown at once. A run that then stopped used to leave the old one working.
- **An interrupted `install --forgot-password` is finished by the next `install`.** If it failed after
  saving the new password, trying again without the flag never signed the devices out or replaced
  the recovery code.
- **The service puts its lock back in two more cases:** when the permission list lets an account
  other than Administrators rewrite it, and when it no longer lets Administrators do so, which would
  have shut you out as well. `doctor` called both locked.
- **The Activity card always shows the period you chose.** When two requests overlapped, the older
  answer could land last and put another period's figures under the chosen tab.

## [0.14.0] — 2026-12-17

### Added

- **Activity: what he does on the PC, by day, week and month.** A new card directly under Today's
  screen time answers the question the old report made hard: which apps, and for how long. **Every
  app he used is listed**, not only the ones with a limit, heaviest first, with the time each was
  the window in front; the first ten show, then **Show all**. **Day**, **Week** (Monday to Sunday)
  and **Month** tabs, with arrows to step back through anything the install still holds and
  **Today** to come back; the last tab chosen is remembered on that device. A week or month is a bar
  per day: its height is the time the daily limit counted, the same figure as Today's screen time,
  and its colours are the period's four heaviest apps with the rest as **Other**. The day's limit is
  a dashed line across its bar and a day that went past it has a marker above it, and the key, each
  bar's label and the day list say "over the limit" in words. Choosing a bar opens that day;
  choosing an app shows it alone, day by day, with its total and daily average, and for an app with
  a limit the time that counted toward it. The headline gives the total, the daily average of the
  finished days and the change in that average against the period before. The new-app notice is
  about the period on screen. A day the PC was off is hatched, never a zero; a day with screen time
  but no app figures is an outlined bar labelled so, and a period with none at all says so in a
  sentence; a period with nothing recorded says so and states no total. A week
  or month still running keeps empty room for the days to come, so a bar is the same width on
  Tuesday as on Sunday. In English, Dutch and Turkish, with colours checked for colour-blind readers
  in the light and dark themes.
- **Screen time is recorded per hour.** Each day's minutes are now also counted hour by hour, so the
  Day tab draws when he was on: today from the live tally, and every day after the update from its
  rollup. A day recorded before this has no hours and says so rather than drawing an empty chart,
  and so does the day of the update if the PC was used before it: its morning was counted without
  hours, and drawing it as zeroes would be wrong.
- **The service is locked, so a child who is an administrator cannot simply stop it.** `install`
  sets HostHealthService's own permission list so that Stop, Disabled and `sc delete` are refused
  even to an administrator; only Windows itself (SYSTEM) may still stop or reconfigure it, and
  nobody may delete it while it is locked. Administrators keep the right to start it and to change
  that list, which is the way back. The service puts the lock back each time it starts, and records
  it in Recent access if it had been lifted. Ending the process in Task Manager is still possible,
  and the service is back within about five seconds, as before.
- **`install` over an existing setup, and `uninstall`, ask for your dashboard password first.**
  Three tries; a refusal names both ways back and is recorded in Recent access. For a run with no
  console, `NESTWATCH_CURRENT_PASSWORD` answers the question, and without it the run refuses at
  once rather than wait for typing that cannot come.
- **A one-time recovery code.** The first `install` prints one (`XXXX-XXXX-XXXX-XXXX`); type it
  wherever the current password is asked. It works once, and the run that uses it prints a new one
  at once. Only its hash is kept, in its own file in the data folder.
- **`install --forgot-password`, the way back with neither secret.** It asks only for a new
  password, keeps your settings and certificate, **signs every device out**, prints a new recovery
  code and records the reset — so a reset nobody told you about cannot go unnoticed.
- **`nestwatch unlock`**, for when you need to stop or change the service yourself. It asks for
  your password (or the recovery code), lifts the lock, and says that the lock comes back on the
  next start.
- **`doctor` says whether the service is locked**, and how to put the lock back if it is not.
- **Recent access names the PC's own events** — a wrong password or a recovery code at the PC, a
  password reset, an unlock, and a lock that was found lifted — in English, Dutch and Turkish, with
  *This PC* as their source instead of a blank.
- **An app's own limit now warns before it closes the app.** Only the PC's daily budget and bedtime
  warned at 15, 5 and 1 minutes; an app reaching its own limit, a `*` limit or a group's limit
  simply closed, which is what he reported. Each of those limits now warns at 15, 5 and 1 minutes
  while one of its apps is open: under the app's name, or, for a group or `*` limit, under the name
  you gave it, followed by the open apps that will close. The app still closes exactly at its
  limit. A blocked app gets no warning, and when the PC's own time (a budget that locks or shuts
  down, or bedtime) runs out first, only the PC warns. Likewise, when a group or `*` limit will
  close an app first, or at the same minute, only that limit warns, so the app's own "15 minutes
  left" no longer appears beside a group's "5 minutes left … Then Game.exe closes". Each warning he
  was shown is kept in the history as an `app_countdown` row. In English, Dutch and Turkish.
- **Usage history says what each countdown warned about.** A countdown row now reads as the limit
  and the minutes it promised, *Games: 5 min left*, or *5 min left* for the PC's and bedtime's
  rows, in the dashboard's language. Before, an app's or group's row showed only its tag
  (`app_limit`, `group_pool`) and the PC's and bedtime's showed nothing.
- **The requests panel says what approving gives.** An app's warning ends with the link to his
  page, but approving the request it leads to adds the minutes to the whole PC's day, not to that
  app, which still closes at its own limit. A line under the requests now says so and points at
  the app's **More today** raise, which does give one app more.

### Changed

- **Your child no longer has to be a standard user.** The README, `doctor` and the security notes
  said tamper-resistance meant nothing against an administrator; they now describe the narrower
  promise — the lock and the password gate raise the bar against an administrator who is not
  determined — and list plainly what one who looks up how can still do. `doctor`'s advice to
  restart the service runs `nestwatch unlock` first.
- **`install`'s pre-flight no longer offers to re-enable a disabled service**: the upgrade sets it
  back to automatic start itself, after the password question.
- **The Screen time card is replaced by Activity**, and the Today card no longer lists "In front
  today" and "In the browser today": both are on Activity's Day tab, with the note about the helper
  that reports them. When that helper has reported nothing today, the Today card still says so under
  its group and `*` limits, which count the pages it reports. The 7 / 30 / 90 buttons, the
  pinned-day panels, the "Most-used apps" list and today's session timeline are gone — the tabs, the
  app view and the hours replace them — and so is the "By category" list, because a group's history
  counts only limited groups and open rather than on-screen time, and beside an on-screen list it
  would have shown a second, disagreeing number. A limited group's progress stays on the Today card,
  and its history stays in the download.
- **`GET /api/screentime` answers for a calendar period:** `?period=day|week|month&date=YYYY-MM-DD`,
  both optional (this week by default), in place of `?days=N`. A period that holds today ends with
  today so far. The comparison is between daily averages (`prev_daily_avg_mins`, replacing
  `prev_total_mins`), every app with on-screen time is listed up to the 200 a day can hold, and each
  day carries its `hours`. The phone app does not read this endpoint, and an integration cannot.

### Security

- **`serde_json` 1.0.157, for RUSTSEC-2026-0649, -0650 and -0659**, which turned the supply-chain
  check red on 2026-12-08. Treated as reachable, not proven: -0650 lets crafted JSON overflow the
  stack while it is parsed into a `Value`, which would end the service — the enforcer — rather than
  one request, and it needs serde_json's `raw_value` feature, which axum turns on. Nestwatch parses
  request bodies, including the child's, so it is not ruled out. The other two need code nestwatch
  does not have: a `RawValue` read from a map, and a map with `bool` keys. A lockfile-only update
  within 1.x.

### Internal

- **The per-push mutation check compares survivors against `.cargo/mutants-baseline.txt`**, the
  list the weekly run already uses, so a known survivor in a touched function no longer fails a
  push; only a new one does. The Windows-only lock code lives in its own file, which the run
  excludes like the other Windows-only modules.
- **`cross-spawn` 7.1.2 in the web tooling, for CVE-2026-137199** (command injection when spawning
  batch files on Windows). Nestwatch was not exposed: only Stryker, the mutation-testing tool, pulls
  it in, it runs on Linux in CI with fixed commands, and none of it ships in `nestwatch.exe`. A
  lockfile-only update within `execa`'s own range.
- **`minimatch` 11.0.12 in the web tooling, for GHSA-3924-r96c-gp9w** (low: a crafted pattern can
  skew its matcher cache). The override that already held Stryker's copy past earlier advisories is
  raised from 11.0.8; Stryker is still the only consumer, and none of it ships.
- **The `ring` TLS provider is kept through its deprecation in rustls 0.23.48**, which marks it for
  lacking post-quantum key exchange. The alternative, `aws-lc-rs`, brings a C toolchain into the
  Windows build; the reasoning is beside the one call in `src/lib.rs`.

## [0.13.0] — 2026-12-01

### Added

- **Extra time today for one app or group.** Under each limited app and app group on the Today card,
  **+15 / +30 / +60** raises that one limit for today only, and a ✕ takes it back, asking first when
  that would close the program now. The saved limit is never changed: the raise is kept beside it
  with today's date on the PC's trusted clock and counts for nothing from midnight, so nothing has
  to run at 00:00 and a PC that is off then still wakes to the usual limit. It is what the enforcer
  enforces, what the Today card shows and what the save warning counts, because
  `Config::rules_in_force` is now the only way to read the rules from outside `config.rs`. The child
  is told again when a raised limit runs out (the stopped notice now repeats when the limit that
  fired changes, and only then), the history names the limit each raise went to, and a raise the
  daily limit would cut short says so, except when that limit only warns. A program under two limits
  stops at whichever is used up first. `POST /api/app-extra` and `/api/app-extra/undo`; one limit
  can be raised by at most a day (1440 minutes) in a day.

### Fixed

- **The Windows checklist's service commands name the real service.** Two items said `sc stop
  Nestwatch`, a service that does not exist on the PC, so they would have failed before testing
  anything; they say `sc stop HostHealthService`, as the rest of the file does.

### Internal

- **Every served page is checked to nest its tags.** A browser forgives a close in the wrong place
  by guessing, so nothing reports it: while building the feature above, a group's buttons landed
  inside its *web minutes* template and appeared only on days with web minutes, with every test
  green. `web::tests::every_served_page_nests_its_tags` now fails on that, and on a self-closed
  `<span/>` that a browser leaves open. It reads the same quote-aware tag scan as the page's other
  guards.
- **axum-server 0.9.** No new crates and the same TLS settings: nestwatch enables rustls itself,
  `ring` provider and `tls12` included, so 0.9's change to its own `tls-rustls` feature does not
  reach it. The stalled-connection and HTTP/1.1-only tests pass on both platforms.
- **`cookie` 0.18.3, for RUSTSEC-2026-0594**, which turned the supply-chain check red on 2026-11-23.
  Nestwatch is not affected, three ways over: the flaw needs a process that forks, and Windows
  cannot; it is in private (encrypted) cookies, and the session cookie here holds only an id; and
  the `private` feature that contains it is not even compiled in.
- **A routine test no longer fails in the last minutes before midnight.** It schedules a routine 16
  minutes ahead and waited for only two minutes of day, so from about 23:42 the routine fell
  tomorrow and the enforcer, rightly, said nothing; it failed three Dependabot PRs that way on
  2026-11-22. It now waits for the lead it needs, and was run at 23:47 local, by time zone, before
  and after the change.
- **sysinfo 0.40 is declined** (`DECLINED-OPTIONS.md`): it changes the Windows process listing every
  limit depends on, which no test runs, and fixes nothing used here.
- **The Windows checklist covers 0.6.0's and 0.7.0's features**, which shipped with no item: §H13
  has ten for scheduled routines starting and handing back on the trusted clock, an integration's
  once-a-day grant surviving a restart and a retry, its off switch and its limited reach, signing
  one device out, and the 30-day sign-in limit. The checklist is now 76 items in §H1–§H13.

## [0.12.1] — 2026-11-18

### Security

- **An injected `<style>` element no longer applies on the dashboard.** The security policy's
  `style-src` admitted `'unsafe-inline'` for one inline rule, `[x-cloak]`, which now lives in the
  stylesheet; only `style` attributes stay admitted, by `style-src-attr`, for the report's bars and
  the usage timeline. It needs a browser from 2022 or later (Firefox 108, Chrome 75, Safari 15.4);
  an older one would draw those two without their sizes.

### Internal

- **`tests/golden/limits.json` publishes the certificate-renewal threshold, `renew_warn_days`.** The
  phone app warns from the pinned certificate at the same number `doctor` and the service log use,
  and read it out of `src/cert.rs` with a `sed`, the channel `limits.json` was made to retire. It
  now reads it from the golden file like the other five limits.

## [0.12.0] — 2026-11-18

### Fixed

- **A limit or a blocked app can now reach every program and page with a word in its name, and a
  limit set after the play counts the play.** A parent set a 45-minute limit on `Roblox` after 200
  minutes of it, and the game kept running: a name matched one program exactly, `Roblox` is not
  `RobloxPlayerBeta.exe`, nothing on the dashboard said so, and a limit counted only from when it
  was saved. A name without a `*` is still one program, now with `.exe` optional, so no saved
  setting changes meaning. A `*` at either end reaches every program of the child's, and every page
  in Chrome, Edge, Firefox or Brave, whose name, title or address starts with the word (`roblox*`),
  ends with it (`*roblox`) or contains it (`*roblox*`), by the rules a group's words already follow;
  `*`, `*ro*` and `rob*lox` are refused. The service now keeps each of the child's programs' running
  time for the day, so a limit or group added mid-day starts from what was played, and saving one
  that is already used up names it and asks first. The line under each name shows what it reaches
  now. A group's words accept `*` at either end too, meaning what they always meant.
- **A progress bar at exactly 0 no longer slides back and forth.** A bar bound to 0 never got its
  value written, so the browser drew it as still loading; a parent read the per-app bar of a
  brand-new limit as something happening. Each bound bar now starts at 0.
- **Pausing the rules past midnight no longer locks the PC the next morning, and what is refused
  during a pause reaches the card.** The day's screen-time tally moved to a new day only on checks
  that enforce, so a pause that ran past midnight (the free-evening toggle left on overnight, or the
  rules switched off for a weekend) left it on the paused day, while the guard against resetting a
  day twice in twelve hours believed it had moved. Three things followed. For up to twelve hours
  after the rules came back on, the new day was charged to the old one and judged against its
  limit: a child who ended Friday over the limit was locked out by Saturday morning's first check.
  Every half-minute of the pause after midnight was counted as a refused attempt to reset the day,
  about 120 an hour, all landing on *Refused today* the day the rules resumed. And wrong passwords
  and refused time codes during any pause stayed off the card until the rules came back, then
  appeared under that day. The day now turns while paused too; only counting and enforcing stop. A
  day paused from start to end still shows as not measured in the report, and leaves a short row in
  the history only if something was refused that day.
- **`doctor` no longer calls the clock anchored when it is not.** A settings file holding a time
  zone but no offset, which only editing it by hand produces since install and re-anchoring always
  write both, leaves the service on plain local time. `doctor` reported it as anchored, or reported
  a change of zone as held off by "the recorded zone". It now says the clock is not anchored, which
  is what the service is doing.
- **Undoing a bedtime extension straight away no longer skips the warning it promises.** When an
  extension called off a pending bedtime shutdown, the bedtime countdown started again from nothing,
  so an extension undone or shortened within half a minute of being granted brought bedtime back
  without the fifteen- or five-minute warning the child should hear first, the warning the undo
  button promises. The countdown now carries on from the reading taken when the shutdown was called
  off. Bedtimes and extensions left alone behave exactly as before.

- **A routine that will start below what the child has already used is now counted down to.** A
  scheduled routine with a lower limit, starting on a day that had used more than that limit, locked
  the PC at its start with only the lock's own short grace, although the warnings at 15, 5 and 1
  minutes promise that a limit is never a surprise. The enforcer now reads the schedule sixteen
  minutes ahead, as bedtime already did, and counts down to the routine; the routine still starts on
  time.

### Internal

- **The screen-time report no longer copies and sorts all of history to show a window of it.** Days
  outside the window are parsed only for what reaches beyond it ("first seen", how far back history
  goes, the previous period's total), and the days shown are moved into the report rather than
  copied. A new test pins each of a day's four breakdowns as heaviest first, the order the dashboard
  draws them in, which one test on page titles had covered for all four.
- **The web pages' JavaScript is mutation-tested on every push, as the Rust already was.** A new CI
  job runs StrykerJS on the lines of `assets/app.js` and `assets/ask.js` a push changes, and fails
  if one can be altered with no test noticing. `npm run mutate` in `web/` runs the same thing
  locally. The child's page, which its tests used to read only as text, now runs against a stub of
  itself in `web/test/ask-harness.js`, and its behaviour tests kill every mutant Stryker makes in
  it.
- **The per-push mutation check runs a large push to the end, and fails rather than going grey when
  even that is not enough.** It had 30 minutes, about 23 mutants, so a change with more ended red
  having tested a fraction of itself; it now has three hours, about 160 mutants, and a small push
  still finishes in minutes. A job stopped by its own time limit is recorded as *cancelled*, grey
  beside the green checks and read as somebody having stopped it, so `cargo mutants` runs under a
  deadline of its own inside that limit, and a push too large even for it ends red with a line
  saying how many of its mutants were reached. The weekly run still tests the rest.

## [0.11.1] — 2026-10-23

### Security

- **The library behind password checking is updated for a published advisory.** `argon2` compares
  the hash of a password you type with the stored one through `ctutils`, a library whose job is to
  make that comparison take the same time whatever the bytes are. RUSTSEC-2026-0385, published
  2026-10-23, reports that before `ctutils` 0.4.4 some of its helpers could compile to a branch on
  common processors, which is exactly what such code must not contain, and that its 128-bit
  comparisons branched on 32-bit systems. This release moves to 0.4.5. As far as the source shows,
  0.11.0 was not exposed: the comparison `argon2` makes goes through a different, assembly-backed
  path that the advisory does not name, and `nestwatch.exe` is 64-bit. It is a release anyway,
  because that is a judgement made by reading code rather than by measuring the binary, and the
  advisory is public. No code of Nestwatch's own changes; nothing about how it behaves does either.
- `chacha20`, used only by the test suite and not part of `nestwatch.exe`, moves off a version its
  authors withdrew (0.10.1 → 0.10.2).

### Internal

- **The weekly mutation run is judged as a whole, not shard by shard.** Each of its 32 shards
  compared only its own surviving mutants with the list of known ones, so a mutation that survived
  once in each of several shards passed every one of them. The first run to pass in full held two
  such survivors. A final job now adds the shards up, fails the run on a survivor the list does not
  hold or on a shard that did not finish, and the list was corrected to match the run exactly.

## [0.11.0] — 2026-10-22

### Added

- **An app group can take words, so one limit covers a game in its app and in the browser.** Each
  group on the limits card has a new field, *Also count programs and pages containing*. With
  `roblox` in it, any program with Roblox in its name, and any page whose title contains it while it
  is in front in Chrome, Edge, Firefox or Brave, draw from the group's daily pool. Once the pool is
  spent those programs are closed, and so is the browser showing the page: Roblox for an hour a day
  across the app and the browser, without knowing every program Roblox installs. Only programs
  running under the signed-in Windows account count or close (your child's, unless you sign in on
  that PC yourself), never Nestwatch's own, and a built-in list keeps words away from about thirty
  Windows programs that run under that account. That list is not complete, and a word can still
  reach others, such as Notepad: when you click into the words and again when you leave the field,
  a line under them lists which running programs they would match, before anything is closed. The
  Today card shows the browser's share as "min on the web". Pages match on their title only: the
  page's address is not read yet, and will not be stored once it is. None of this has run on a real
  Windows PC yet (section D2b of the checklist).
- **Lowering today's limit below what has already been used now asks first.** Saving such a change
  puts today over the limit the moment it lands, so the PC locks — or shuts down — after its short
  grace, without the 15, 5 and 1-minute warnings your child would otherwise get. The limits card
  now says exactly that before saving ("95 minutes have been used and the new limit is 60…") and
  lets you cancel. It asks only when the save is what does it: a change that leaves time, a day
  already over, or a *warn only* setting goes straight through, and so does any save when the PC
  cannot be asked. A scheduled routine that lowers the limit mid-day still starts without a
  countdown; that is recorded as `O107`.
- **Wrong dashboard passwords show on *Refused today*.** Every one was already written to the
  access log, which the dashboard keeps folded away in *Recent access* — so someone working on
  your password looked like a quiet day from the top of the page. The card now has a row for them.
  Like every row there it says what the tool did, not who did it: your own typo on a phone
  keyboard counts the same, and the card says only that nobody was let in. The phone app shows
  the card's total but not this row until it catches up.

### Fixed

- **More of the dashboard follows the language you choose — and the README no longer claims all of
  it does.** Nine *Refresh* buttons, the "min" after each app's and page's minutes and in the limit
  fields, the *Paused* label on the limits card and the bedtime switch's screen-reader label were
  written into the page in English, beside identical ones that were translated; they now use the
  translations. The README said a language was "all-or-nothing by construction". That is true of
  everything your child sees and was not true of the dashboard, which still shows its other buttons,
  most of its help text and its screen-reader labels in English. It now says so, and a test lists
  every one of them so the list can only get shorter.
- **The password lockout counted every address the PC can reach itself by as a separate device.**
  After five wrong passwords a device is locked out for a minute, and a device was its network
  address — but every address from 127.0.0.1 to 127.255.255.254 leads back to the PC itself, and
  each one counted as new. So the lockout stopped a phone on the Wi-Fi, but a program on the PC that
  used a different one of those addresses for each guess would never have been locked out, and could
  try passwords as fast as the PC checks them — about 39 a second on fast hardware, fewer on a
  family PC — instead of five a minute. Whether Windows lets an ordinary account choose those
  addresses is the one part not yet confirmed on a real PC (section H11 of the checklist); the fix
  costs nothing either way. All of those addresses now count as one device, for the password and for
  the child's own page (asking for time, redeeming a code, checking the time left). Nothing changes
  for anyone else: a phone or laptop on your network is still never locked out by somebody else's
  guessing.

- **A setting that could not be saved is no longer kept, so saving it again really saves it.**
  When the PC failed to write `config.json` — a full disk, a file held open by a scanner — the
  dashboard said the change had failed but went on enforcing it, and pressing Save a second time
  answered *saved* without writing anything, because the change was already in memory. The next
  restart then put the old setting back without telling anyone. A failed save now takes the change
  back out, so what is enforced is what is on disk, and the retry writes it. One consequence is
  worth knowing: if approving a request or redeeming a code hits a failed save, the request or code
  is used up and no time is added — and the error says so, where before the minutes appeared and
  then vanished at the next restart.

## [0.10.0] — 2026-10-04

### Added

- **The reward rules now say what they are worth as a whole day.** If your son's day is 35 minutes
  and the top tier is worth 85, his day after practising is 120 — and until now you had to do that
  sum yourself, keep it in your head, and redo it every time you changed either number. The card
  now reads *Without practice he has 35 min today · with the highest tier met, 120 min*, computed
  from the budget and the ladder rather than typed anywhere.
  <br>This sentence was first written as the way to build a practice gate — set his day to the
  short one and make the top tier worth the difference. That shape produced the right numbers and
  turned out to be the wrong place to keep them; see **A practice gate is now something the
  integration owns** under *Changed* for what replaced it and why. The sum itself stays useful for
  any ladder: it tells you what the tiers add up to without doing the arithmetic yourself.
- **You can choose how often he is told he is behind.** Until now the practice check told him once
  a day and then stayed quiet, deliberately: a fifteen-minute timer that says *not yet* every
  fifteen minutes is a nag, and a child stops reading a nag. A tick box under an integration's
  reward rules now says *Tell him at every check while he is short* instead.
  <br>The default has not moved, and the reason the two exist is worth a sentence. Once a day is
  right when the notice means *there is more to earn if you want it*. It is wrong when the notice
  is the only warning that the machine is about to lock — a child told once at four o'clock and
  locked out at half past was, for practical purposes, not told. Which of those two your house has
  is a thing only you know, so it is a switch rather than a rule.
  <br>It moves only that one sentence. A grant is still announced every time, a check that failed
  still says nothing to him, and once the day's reward is fully paid there is nothing left to aim
  at, so nothing is said whatever the box is set to.
- **You can give him a few minutes before the first check of the day.** Under *Check from this PC*
  there is now a *first check after* box. Set it to 3 and nothing asks what he has practised until
  he has actually been at the machine for three minutes — so the day's first notice is not the
  thing that greets him at the sign-in screen. Zero, the default, asks straight away, which is what
  every install did before.
  <br>The number is minutes of **screen time**, not minutes on the clock, and that is deliberate.
  A wait measured from when he signed in is a wait he can restart: signing out and back in every
  two minutes would mean the check never happened at all. Screen time only goes up, and it is the
  same number his daily limit is spent against, so the two cannot drift apart. One consequence
  worth knowing: a wait longer than his daily limit means the check never happens, because the
  machine locks first. Nothing stops you setting that — the limit and the integration are edited
  in different places and either can move under the other — so it is written down here rather than
  refused.
- **The dashboard now tells you when this PC has stopped checking.** A provider's line used to
  report only when the last check happened, which reads the same whether the checking loop is
  dead or simply not due yet — and before the very first check it said *Not checked yet*, forever,
  with nothing to distinguish a service that started a second ago from one whose checking died at
  startup. The line now leads with *This PC has stopped checking … Limits still apply; only
  earning has stopped* when that is true, and `nestwatch doctor` reports the same thing as its own
  line.
  <br>Deliberately **not** folded into the *enforcement alive* banner. That banner means one
  thing — limits are not being applied — and a dead checking loop applies every limit exactly as
  before; only earning extra time stops. A banner that raised the serious alarm for the smaller
  problem would teach you to ignore it.
- **He is told when his practice opens the gate.** Until now the moment a gate exists for was the
  one moment nothing mentioned: the report that meets the bar is usually refused extra minutes,
  because an earlier tier already paid the most it could, and a refusal said nothing. So he heard
  *16 more minutes*, finished his practice, and his day quietly became his normal day with no word
  that it had or why. Now that report earns one line — *Practice done — StudyGo no longer caps your
  screen time today* — whether the app reported it or this PC checked.
  <br>It says whose cap is off rather than how long his day is now, because that number depends on
  your other settings and his page already shows it. And it is only said when it is true: a gate
  whose allowance is already his whole day, or a second gate still shut at the same number, opens
  nothing, and he is not told that it did.
- **`install` now says how many devices are still signed in, and `--revoke-sessions` signs them all
  out.** Running `install` to set a new password keeps every signed-in device signed in — right
  when you simply forgot the password, and silent when you reset it because someone else might
  know it. It now prints how many devices stay signed in and how to end them, and
  `install --revoke-sessions` ends them all in one go, the way changing the password from the
  dashboard already did.
- **`nestwatch doctor` says when the settings file was written by a newer build than the one
  running.** The settings file now names the build that last wrote it. If you roll back — an old
  installer, a copy on a USB stick, an old install folder — the older build keeps the newer one's
  settings rather than losing them, and until now said nothing about it. `doctor` warns, naming
  both versions, and the service logs the same line when it starts.
- **A later bedtime can be taken back.** *Later bedtime tonight* had +15, +30 and +60 and no way
  back: a parent who meant +15 and pressed +60 could only edit the settings file by hand, because
  saving the Curfew card deliberately keeps tonight's extension. While an extension is running the
  card now shows **Back to normal**. It does not drop bedtime on him that instant — the extension is
  shortened to fifteen minutes from now, so he still gets the same *bedtime in 15 minutes* warning
  he would have had — and pressing it again changes nothing.

### Changed

- **A practice gate is now something the integration owns, not something your daily limit is spent
  on.** If you want *"thirty-five minutes, and once he has practised he has his normal day"*, the
  thirty-five now belongs to the integration: tick **Cap his day until he has practised** under its
  reward rules, set the allowance and the bar that lifts it, and leave your daily limit alone.
  <br>The old way of getting those numbers was to set the daily limit itself to 35 and make the top
  reward worth the difference. It produced the right figures and it was wrong, for a reason that
  only showed up at the off switch: it spent *your* setting on the integration's rule, so the
  number meaning his normal day existed nowhere, and switching the integration off left him on the
  short day with no way back. Now switching it off — or removing it — hands the day back, because
  nothing ever rewrote it.
  <br>**If you set your gate up the old way, it still behaves exactly as it did** — nothing was
  migrated and nothing broke. But the daily limit is still doing the gate's job there, with the off
  switch still unable to undo it. To move over: set your daily limit back to his normal day, tick
  the new box, and put the short number in the allowance.
  <br>Three things worth knowing about how it behaves. A reward tier now raises the *gate* rather
  than his day, so two-thirds of the practice buys a longer leash (35 → 51) and finishing lands on
  his normal day exactly, not his normal day plus what he earned on the way. **Minutes you grant
  him yourself are never swallowed by the gate** — grant 30 to a gated child and he has 65, which
  is what "unlock it and give him another try" is. And the gate opens on *work done*, not on
  minutes paid: if he took partial credit earlier, the push that proves he finished is refused for
  minutes and still opens his gate. The same holds when your tiers ask for more than the bar does —
  work that meets the bar and no tier earns nothing extra, and opens the gate.
  <br>One more thing about tiers under a gate: if you write more than one, they now build on each
  other through the day without you having to set a daily maximum — reaching the second rung tops
  him up to what that rung is worth. Before this they did not: the first rung was taken and the
  second was silently refused as already paid. Tiers on an integration with **no** gate are
  unchanged, and still pay once a day unless you set a maximum. And with *Check from this PC*, the
  checking now carries on until the bar is met: if every tier asked for less than the bar, it used
  to stop as soon as they were paid, and the practice that would have opened the gate was never
  seen.
- **A check that cannot run hands the day back rather than holding it shut.** If the checking
  program is missing, StudyGo is unreachable, or this PC's checking has stopped, a gate stops
  applying and your normal limits are what's left. *"We can't tell"* is not *"he hasn't
  practised"*, and an outage on someone else's service should not cost him his day.
  <br>The trade, stated plainly: a child who can stop the check can lift the gate — turning the
  machine's Wi-Fi off is enough. What stands against that is that you are told. The integration's
  line reads *This PC has stopped checking* the whole time it lasts, and `nestwatch doctor` says
  the same.
- **An integration with no reward tiers no longer pays for a report of no practice.** If its app,
  or the check from this PC, reports *0 questions and 0 minutes*, that is now *not yet* rather than
  its full reward — it was being paid for syncing, not for practising. Any practice at all still
  earns it, and an app that reports no numbers is unchanged. Under a practice gate with no tiers,
  the reward now comes only with the bar, where before the first partial report paid it.

### Fixed

- **A switched-off integration no longer advertises time your child cannot earn.** The reward-rules
  line read *with the highest tier met, 120 min* whether the integration was on or off — and while
  it is off nothing can meet a tier, so that was a number he had no way to reach, printed next to
  the switch that had just made it unreachable. It now reads *Switched off, so nothing is earned
  here — his day is 35 min · switched on, and the highest tier met, it would be 120 min.*
  <br>Worth knowing what that sentence is telling you, because the switch does less than it looks
  like. If you set his day up the old way — a short daily limit plus a reward worth the difference —
  then his normal day is not written down anywhere; only the short one and the reward are.
  Switching the integration off removes the only way to reach the long day and leaves the short
  one in force. Minutes he has already earned today are kept, but tomorrow is the short day until
  you change his daily limit back yourself. Nothing said that before; the card now does. The
  practice gate under *Changed* does not have this problem: switch it off and his normal day is
  back, because the gate never rewrote it.
- **The dashboard's confirmation dialogs and a dozen of its notices now appear in your language.**
  *Sign out this device?*, *Remove this integration?*, *Restore settings?*, *Re-anchor the clock?*
  and the short confirmations after saving a routine, closing an app, granting time or redeeming
  a code were English whatever language the dashboard was set to — the four dialogs being the
  destructive actions where you most need to read what you are agreeing to. The guard that keeps
  dashboard text translated now covers those call shapes too, so they cannot slip back.
- **Changing the time zone and then rebooting no longer moves bedtime an hour later all summer.**
  The trusted clock answers a changed zone with the highest offset it saw while the zone was still
  honest, so summer time is exact rather than frozen at the install-time offset — but that reading
  lived only in memory, and a reboot forgot it. Change the zone, reboot, and for the rest of the
  summer a 21:00 bedtime fired at 22:00, from a settings page that needs no administrator. The
  reading is now written to disk beside the offset it belongs to and read back at startup.


## [0.9.0] — 2026-09-11

### Fixed

- **A request that changed nothing still rewrote the settings file and interrupted the enforcers.**
  Every refused bonus-time push — the once-a-day latch, the daily ceiling, practice below the bar —
  wrote the whole settings file back to disk and pulled both enforcement loops out of their cadence,
  having nothing to tell them. Harmless one at a time, and no longer rare: once a daily maximum is
  set, every push after the allowance is spent is a refusal, and the new check-from-this-PC program
  polls on a timer rather than waiting for you to press something. Now nothing is written and nobody
  is woken unless something actually changed.
  <br>Decided by comparing the file's contents before and after rather than by asking each caller to
  say whether it changed anything: a flag is a claim that can be wrong, and being wrong would lose a
  real change before it reached disk. The daily screen-time tally already made the same choice for
  the same reason.
- **Four boxes on the dashboard had no length limit at all, and neither did the server.** A blocked
  app, an app with its own limit, an app group's name and the probe program could each be as long as
  you could paste, and it was stored in the settings file verbatim. Nothing was going to break, but
  "the settings file can be made arbitrarily large" was not a property anyone chose. All four now
  stop at 64 characters, and the server refuses longer ones with a sentence rather than storing them.
  <br>Found by extending yesterday's guard rather than by noticing. The two scans that checked the
  dashboard's numbers and its text limits are now one, keyed on the *box* rather than on the
  attribute — so a new box with no limit fails the build instead of landing quietly, which is what
  happened here. Two boxes are listed as deliberately unbounded with their reasons, because a
  decision and an oversight should not look the same.
- **Both new notices read "1 questions and 1 minutes" when the count was one.** Your son answering a
  single question was told so in the plural, in English and in Dutch. The words now agree with the
  number — and deliberately do not in Turkish, where a numeral leaves the noun singular, so "1
  dakika" and "16 dakika" take the same word. That asymmetry was already written down for the
  screen-time countdown; these two builders shipped without it.
- **The time-code box let your child type six characters that could never work.** A code is always
  exactly six, and the server refuses any other length outright, but the box on his page accepted
  twelve. Typing more than six could only ever end in *no such code*, with nothing on screen
  explaining why. The box now stops at six.
  <br>Found by a new guard rather than by noticing: the dashboard now ties every length-limited box
  to the constant its endpoint enforces, the way the minutes boxes have been tied to theirs for a
  while. It found this on its first run, along with two fields nothing had been checking at all —
  the routine name and the reason your child types when asking for time. Both agreed with the
  server; neither was being held to it.

### Added

- **You can say something to him yourself.** Every message that has ever appeared on his screen was
  written by this program — the countdown, bedtime, an app being closed, and as of this release the
  practice notices. A box under the live view now sends *your* words instead, and the answer says
  whether they were actually shown or whether nobody is signed in at that PC, which is the
  difference between being ignored and nobody being there.
  <br>Three decisions worth knowing. It arrives under a heading that names you rather than the
  system, because a child who cannot tell a person from a countdown learns to dismiss both. The
  heading is translated and your words are not — the household picked a language, but what you
  write is yours. And it is a nudge rather than a note: the box sits over whatever he is doing and
  clears itself after about half a minute, so it will not be waiting when he comes back to the
  desk. A version that persists in the notification centre is possible and is a larger piece of
  work, recorded rather than half-built.
  <br>Bounded at 500 characters, counted in characters rather than bytes so a Dutch or Turkish
  sentence is measured the way it reads. What you sent is written to the audit log — your own words
  in your own log — so *what did I say to him on Tuesday* is a question it can answer.
- **The gate now says something to your son.** Until this, a probe granted or refused in silence:
  his time extended, or it did not, with no explanation attached. Two sentences now reach him on
  his own screen, through the same notification path the screen-time warnings already use. When a
  check finds him short, once a day: *"studygo: 10 questions or 20 minutes earns 16 more minutes of
  screen time. Today so far: 3 questions and 5 minutes."* When practice buys him time, every time:
  *"Nice — 16 more minutes of screen time for your practice."*
  <br>The asymmetry is deliberate. Announcing every grant is what keeps this from being a thing
  that only ever says *not yet*; rationing the shortfall notice to one a day is what keeps a
  fifteen-minute timer from becoming a fifteen-minute nag. Both failures point the same way, which
  is a child who stops reading it. It names the **nearest** rung rather than the highest, chosen by
  what it is worth rather than by the order you typed the ladder in, and a notice the machine could
  not display is offered again at the next check instead of being counted as said. A failed check
  says nothing to him at all — a broken link is yours to fix, and it is already on your card. Both
  sentences exist in English, Dutch and Turkish, which a guard enforces rather than trusts.

## [0.8.0] — 2026-09-09

### Security

- **The no-outbound promise now has one named, opt-in exception.** See *An integration can now be
  checked from the PC itself* under Added, and the *Outbound connections* section of
  `docs/SECURITY.md`. `README.md`'s "no outbound connection at all" sentence names it too, because a
  promise relaxed only in a design document is broken everywhere else it is read.
- **A wrong time code is now counted, and shown to you.** A wrong *password* has always written
  `auth_failure` to the audit log, with whether the lockout tripped — so you could see your password
  being worked on. A wrong *code* wrote nothing, anywhere. Someone working through the possibilities
  looked exactly like a quiet week. Refused codes are now counted and appear on **Refused today**,
  under the same rule as the rest of that card: it says the code bought no time and nothing about
  why, so a child mistyping a code you read out over the phone counts the same as anything else.
  <br>Counted rather than logged on purpose. Whoever is submitting sets the pace, so a log line per
  attempt would let them push every real login and shutdown out of the audit log's two generations.
  A number cannot be made to grow the file.
- **Corrected: the published guessing figures are per source address, not per attacker.**
  `docs/SECURITY.md` said a time code takes "on the order of 400 years" to guess, and about 8 years
  at the 50-code cap, and called the throttle what makes the codes *safe*. The arithmetic is right
  and unchanged; what was wrong is what it was taken to mean. The rate limiter counts per source IP
  and the LAN allowlist admits every private address, so a device whose addressing its owner
  controls collects a fresh quota per address it binds — a hundred of them bring the eight years
  down to about a month. Both documents now say this in place. A ceiling that spans addresses is
  recorded as `O95` rather than built, because it also decides what a legitimately issued code does
  while that ceiling is spent.
- **A submission that is not the shape of a code no longer reads the code log.** `/redeem-code`
  checked only that the submission was non-empty, then scanned the whole code log for it. A
  single character matches that scan in any file that has ever held a code, so the cheapest possible
  request took the most expensive path — parsing every line ever written, holding the redemption
  lock while it did. Submissions are now length-checked first.
- **Time codes are compared without an early exit,** as pairing tokens already were. The comparison
  now lives beside the code that mints both secrets rather than in the module that happened to think
  of it first.

- **Removing an integration now signs out the app that was using it.** Until now, *Remove* on the
  Integrations card deleted the setting and left the app's pairing alive. It could no longer add
  time — but it could still read your child's day, which is today's budget, the minutes used, and
  which apps and web pages they were on. That continued for up to a month, from a phone you had
  every reason to believe you had just disconnected. Removing an integration now ends the pairings
  it issued, and only those: another integration keeps working and you stay signed in.
  <br>**Turning one off now closes it too, and still costs no re-pairing.** The on/off toggle used
  to stop an app granting time while leaving it able to read. It now refuses both, and switching
  back on restores the app without a new QR — so *off* means off, and off is still reversible.
  This is the split GitHub uses between suspending an app and uninstalling it, and it is the same
  reasoning: suspending keeps the installation and closes the door, uninstalling takes the keys.
  <br>**What to do:** nothing. An app you switch off is told it was switched off, which is the
  message it already knows how to show a parent; an app you remove is told to link again.
- **A connected app is now told only its own answer, not your child's whole day.** An app like
  StudyGo pushes earned minutes and then reads them back, to be sure it never tells you a number
  this PC does not show. The reply it received to do that was the same one the dashboard gets:
  today's budget, minutes used and left, every app with a limit, and up to forty page titles. It
  now receives the one figure it asked about. Nothing you see changes, and the app's own maintainer
  confirmed against their code that this is all it ever read.

### Fixed

- **The full-size screenshot view is now a real dialog, and the keyboard cannot walk out of it.**
  It was a `<div>` asserting `role="dialog"` and `aria-modal="true"` — a promise to a screen reader
  that the rest of the page is unavailable — with nothing in the product making it true: there was
  no focus management anywhere in the dashboard. Focus never entered the overlay, so it stayed on
  the button that opened it, on an element the page had just declared unavailable. `Tab` walked out
  of the picture into the page behind the black backdrop, which carries **Kill** and **Shut down**.
  Closing dropped focus to the top of the document. It is now a native `<dialog>` opened with
  `showModal()`, which brings the focus trap, the inert background, `Esc` and the top layer, and
  carries both attributes implicitly — so they are gone rather than restated. A guard fails if
  either is ever written out again.
  <br>The picture now sits on a surface inside the dialog rather than in the dialog itself,
  because **a `<dialog>` cannot go fullscreen**: the Fullscreen API excludes it, so the *Fullscreen*
  button — which had been handed the overlay element all along — would have rejected silently and
  done nothing. That was caught by opening the real markup in a browser and comparing against a
  plain `<div>` as a control, which is the first time anything in this project has rendered one of
  its own pages.
- **The child's *Redeem* button had 3.05:1 contrast in the light theme.** daisyUI's light palette
  pairs `secondary-content` with `secondary` at #f9e4f0 on #f43098, against WCAG AA's 4.5:1 for
  text that size. It was the only `secondary` surface in the product and it sat on the child's own
  page. It now uses `accent` — 5.08:1 in light, 8.21:1 in dim, and still plainly distinct from the
  *Send request* button beside it. Every semantic surface the pages actually paint is now measured
  against both themes on every push; the sweep found this one and nothing else.
- **The overlay's *Refresh* button was the literal word, in English.** Its two neighbours on the
  same row went through the language table, and the key it needed was already there and already
  translated — only this caller had been missed, so a Dutch parent read *Vernieuwen* on one refresh
  button and *Refresh* on another.
- **A translation guard was matching the wrong thing.** The scan for keys the markup passes to
  `t()` had no boundary before the `t`, so it read the last letter of any identifier ending in one:
  `$el.closest('dialog')` was reported as a missing translation key. A false positive on markup
  that calls no translator at all, and the kind that gets a guard deleted rather than fixed.
- **Rolling back to an older Nestwatch no longer deletes settings the newer one added.** `config.json`
  was read by ignoring anything the running build had no field for, and written back with only the
  fields it knew — so running an older binary once, for any reason, silently dropped every setting
  added since it was built, and upgrading again did not bring them back. With eleven released
  versions this was reachable by anyone rolling back after a bad upgrade. Unknown settings are now
  kept verbatim through a load and save. Top-level settings only; the same gap one level down is
  recorded as `O97`.
- **The *Refused today* rows are translated.** The card's heading and description went through the
  language table; the four sentences underneath were English literals, so a Dutch or Turkish
  dashboard showed a translated title over English rows. They now come from the table like
  everything else. Other text the dashboard assembles in JavaScript is still English — measured and
  recorded as `O96`.

### Added

- **An integration can now be checked from the PC itself.** Until now every earned grant arrived
  from the phone, and a phone in a pocket cannot ask every fifteen minutes what a child has done.
  Under *Check from this PC* on the Integrations card a parent can name a program in the Nestwatch
  folder and an interval; the service runs it **as the child**, hands it the session the phone
  forwarded (`POST /api/providers/{name}/secret`, a third route the phone's pairing may reach for its
  own name only), reads back two numbers and judges them by the same reward rules a push gets. The
  row shows when it last checked, what it found, what that earned or why nothing was, and how old
  the phone's session is. A probe is a file name, never a path, resolved inside the folder the child
  cannot write to; it is killed after a minute, refused past 4 KiB, and never believed about anything
  but its two numbers. Nothing changes for a household that names none.
  <br>This is the first thing here that makes the monitored PC contact anyone, and the security model
  says so in its outbound section: the request is made by a process running as the child, under the
  child's own account, at a parent-chosen interval no faster than five minutes, and only while he is
  signed in and has not already earned the day's ceiling. The service itself still contacts nothing.
  The Windows half — launching into his session with a second pipe for the secret — is compile-checked
  for the target and **has never executed**; `docs/WINDOWS-TESTING.md` §H8.
- **`doctor` now reports whether the system drive is encrypted.** Everything this tool says about
  the data folder being locked to SYSTEM and Administrators describes *Windows* adjudicating
  access. Start another operating system from a USB stick and NTFS is an ordinary filesystem, and
  the ACL is a metadata field nobody is enforcing. The sharpest loss there is not the password —
  that hash is at the OWASP floor — but the TLS private key, because an impostor dashboard holding
  a copy presents the very fingerprint you were told to verify. Reported as a caution rather than a
  failure: it is a property of the machine, and a Windows Home edition without the hardware for
  Device Encryption cannot simply turn it on. `docs/SECURITY.md` carries the residual risk, which
  it previously stated without the qualifier.
  <br>The status is read as a number from `Win32_EncryptableVolume`, not parsed from
  `manage-bde -status`, whose output is localised — the same reason the Administrators check
  queries a SID. The decision is unit-tested on every platform; the query itself is Windows-only
  and **has never executed**, so it is in `docs/WINDOWS-TESTING.md` as §E6, and a query that fails
  reports "couldn't read" rather than "not encrypted".
- **Three guards over the dashboard's markup, all adopted while already green.** Nothing in this
  repository has ever rendered these pages — the Node suite is deliberately DOM-free and the Rust
  side reads the markup as text — so a property that only exists once a browser lays the page out
  was checked by nothing. These three check what source text can: that no element claims modal
  semantics only a `<dialog>` can deliver, that all 116 methods the markup binds to actually exist
  on the component (Alpine renders nothing at all for one that does not, with no error), and that
  every colour pair the pages paint reaches WCAG AA in both themes. The first two locked in
  properties that already held; the third found the *Redeem* button above.
- **The Integrations card now shows which devices are paired to each app.** Both halves were
  already on the page — the app in *Integrations*, the device in *Signed-in devices* — in two
  cards that did not know about each other. An installed app that nothing has ever paired to now
  says so, which was previously invisible: it would sit there looking configured and could never
  grant anything.
- **A connected app can now tell "switched off" from "not installed" before it tries.** Its
  pairing screen could report a link as working while every grant behind it was being refused,
  because the link really was fine and the app was switched off — and the only way to find that
  out was to have your child do the work and watch nothing arrive. The app can now ask up front,
  and read the minutes you set, so it can say "3 of 20 questions towards 25 minutes" instead of
  leaving the reward unnamed.
- **You can now connect an app to a phone without walking to your child's PC.** Setting up StudyGo
  meant configuring it from anywhere and then finishing at the machine itself, in an administrator
  console, because that was the only place that could produce the QR code. The Integrations card
  now has a **Pair** button that shows the code directly. It asks for your dashboard password again
  first — the link it creates keeps working after you close the browser, so it is worth one more
  step — and the code stops working after fifteen minutes or the first phone that scans it,
  whichever comes first. The link can only add screen time, and *Signed-in devices* is where you end
  it.

## [0.7.0] — 2026-09-04

### Security

- **Signing in now lasts a month, however often you use it.** Sessions used to expire only after
  30 days of *inactivity* — and that clock reset every time you opened the dashboard, so a phone
  you used daily stayed signed in forever. There is now a firm ceiling as well: a month after you
  sign in, that device asks for the password again. This is the standard limit for a
  password-only login, and it matters more now that the dashboard is meant to be reachable from
  outside the house.
- **`nestwatch doctor` notices when your router hides which device is which.** If you reach the
  dashboard through a VPN, some routers rewrite every visitor's address to their own. When that
  happens the access log records the router instead of the phone, so it can no longer tell your
  devices apart, and the rate limit meant to slow an attacker is shared between all of them.
  `doctor` now says so, and what to change.

- **You can now see every signed-in device, and sign out just one.** A *Signed-in devices* card
  lists each phone, tablet, computer and paired app that currently holds a session — what it is,
  when it first signed in, and whether it is a full dashboard login or an app that can only add
  earned time. Each row has its own *Sign out*.
  <br>**Why it matters more than it sounds.** Until now, changing your control password was the
  only way to end a session, and it signs out *everything* — so a phone left in a taxi cost you a
  password change plus re-pairing every other device in the house. That is expensive enough that
  people put it off, which is exactly backwards for the one thing you want to do quickly. Now it is
  one click on one row, and nothing else is disturbed.
  <br>The card also shows what each device announced itself as, so you can tell the phone in your
  pocket from the one you are looking for. That name is a best guess from what the device reported,
  so the raw text is shown beside it rather than hidden — revoking the wrong device is the mistake
  worth guarding against.

- **An app you pair for earned time can now only do that.** Until this release, pairing a phone
  was the same privilege step as typing your password — the QR link minted an ordinary session,
  and nothing on it recorded that it belonged to an app rather than to you. A companion app that
  kept the cookie was not confined to pushing practice results: it could change what it earns,
  grant itself time directly, read your child's screen, or turn off the PC. The 0.6.0 notes below
  said the design prevented this, and they were wrong about it.
  <br>**A pairing QR now says what it is for.** `nestwatch pair` still produces the QR you scan
  yourself, which signs you into everything. `nestwatch pair --integration studygo` produces a
  different one: an app that scans it may add earned time **as that integration** and read today's
  total back, and nothing else. Its grants are recorded under its own name, so it cannot ask to be
  treated as you, and it cannot reach the rest of the dashboard at all.
  <br>**You will have to sign in again, on every device.** Sessions created before this release do
  not say what they are allowed to do, and the safe reading of "unknown" is "no" — so they are
  refused rather than trusted. That means one password login in the browser, and one fresh QR for
  each phone. It is the one upgrade in this project that costs you something, and the alternative
  was leaving the problem open on exactly the machines that already have it.
  <br>**What to do:** re-pair a companion app with `--integration`, and keep the plain QR for
  people. If you have paired an app you no longer trust, changing your control password still
  signs out everything.

## [0.6.0] — 2026-09-02

### Added

- **A routine can now run itself, so "no games during homework" is a setting instead of a chore.**
  Routines have always been presets you press. One can now carry a schedule — *16:00 to 18:00,
  Monday to Friday* — and apply itself while that window is open, handing back to your normal
  settings when it closes. This is the gap between the two limits that already existed: the daily
  budget knows *how much* and the curfew knows *when*, but the curfew's only move is to power the
  PC off, so there was no way to say "block the games for an hour and leave the machine on" without
  standing over it and pressing Apply twice a day, every day.
  <br>**Your settings are not overwritten.** A schedule *chooses* which rules are in force at each
  moment rather than writing over the ones you saved — so your normal rules are still there when
  the window closes, an edit you make mid-window is not reverted thirty seconds later, and nothing
  is rewriting `config.json` on a timer. **Pause still beats everything**: an install you paused
  stays paused inside a scheduled window, because pausing is a promise about the whole enforcer and
  a schedule is not allowed to break it. Where two windows overlap the routine higher in the list
  wins, which is the order you see on the card.
  <br>**Nothing changes for the routines you already have.** They load with no schedule, which
  means manual-only — exactly what they do today. The card, the child's page and the dashboard all
  read the same answer to "which rules are in force right now", so the budget shown is always the
  budget being enforced, and the Today card names the routine that put it there rather than letting
  a number change at 16:00 for no stated reason.
- **Integrations: apps that earn screen time, which you install and switch off from the
  dashboard.** The earned-time grant added earlier is now a first-class *provider* — StudyGo is the
  first, and a new Integrations card lists each one with an on/off toggle and the minutes it grants.
  Two things matter about where the numbers live. A provider push says only *that* its threshold was
  met; **how many minutes that earns is set here, on this PC, per provider** — so a push claiming 999
  minutes still grants exactly what you configured. (This entry originally said such a phone "cannot
  choose its own reward". That was too broad and is corrected under *[0.7.0]* above: it is true of
  the push, and a paired device has other ways to ask.) And an integration you turn off cannot grant at all, in one
  switch, without unpairing anything. A provider is data you toggle, never code this machine runs or
  a server it reaches out to — the reasoning, and the plugin architectures deliberately *not* taken,
  are in `docs/PLUGIN-SYSTEM.md`.
- **Another app can now grant earned bonus time — once a day, honestly labelled.** "Add bonus
  time today" grants exactly as it always did, and pressing it twice still means it twice. What is
  new is that a *named* caller — a companion app pushing "today's practice is done" over the same
  authenticated LAN API the dashboard uses — is treated as what it is: a robot whose reason for
  granting is true all day once it is true at all. Its grant lands **once per source per day**,
  judged by this machine's own tamper-anchored clock rather than any day the pushing device
  claims, and the latch survives a service restart. The audit line names the source instead of
  recording a robot as `"parent"`, so your log stays a record of who actually did what. A retried
  push whose reply was lost (phone schedulers are killed mid-flight routinely) can carry an
  `Idempotency-Key` and receive its original answer instead of a second grant — the standard
  header, doing the standard thing. Nothing here knows what "practice" is: the next source (a
  chores app, a reading log) is a name, not a server change. Nothing new listens, nothing dials
  out, and a household that never points an app at this endpoint sees no change at all.
- **Your child is now told which rule closed their app, and you can see that it fired.** A blocked
  app, one over its own daily limit, and one in a group whose shared pool ran out were all closed
  the same way: the window vanished on the next thirty-second check, with nothing said to the child
  and nothing written to your usage history. From their side that is indistinguishable from a
  crash — so the limit shaped no habit, and unsaved work went with it, while the *screen-time*
  budget in the same install warned three times and gave a minute's grace. The notice names the app,
  names the limit that fired (or the group, when it was a shared pool, since that is where the
  setting actually lives), is translated like every other message they see, and carries the address
  to ask for more time. Once per app per day: repeating "this app is blocked" says nothing new, and
  announcing per launch would let a relaunch loop raise dialogs as fast as processes can start.
  Your Usage history gains one `app_stopped` row per app per day, recording whether the notice
  actually reached them — so "did my Roblox limit work?" is now answerable from the dashboard
  instead of being invisible either way.
- **The dashboard warns you before the certificate expires.** Nothing renews it, and after 825 days
  browsers reject it outright — which means the dashboard is the thing that stops working, so a
  warning that arrives afterwards has nowhere to appear. The only alarms were a line in a log file
  you never open and `nestwatch doctor`, which needs an elevated console on the PC. The "at a
  glance" row now says how many days are left for the final thirty of them, and what to do about it
  (re-run `install`). The threshold stays on the server, so the dashboard holds no copy of it.
- **You can now see what this tool refused.** Nestwatch detects and declines several things a day
  and gets every one of them right — a clock moved to shift the day boundary, a second midnight
  rollover that would have wiped the day's tally, a shutdown cancelled with `shutdown /a`. Every one
  of those refusals went to a `tracing::warn!` in a daily-rotated file inside the ACL-hardened data
  folder, which needs an Administrator console on the child's PC to read. So the record existed
  precisely where a parent checking from their phone could not reach it: the dashboard could answer
  "what did *I* do?" from the access log in detail, and "has anything been pushed back against?"
  not at all.
  <br>A **Refused today** card now appears on the dashboard when — and only when — there is
  something to show, which is not most days. It counts rather than lists, deliberately: all three
  of these are things the child can repeat on a timer, and a row per occurrence would hand the
  person being limited a way to rotate the history out. A count cannot grow the file, so hammering
  any of them produces a bigger number and not a bigger store. The counts ride in the daily tally
  that is already rewritten in place, so they **survive a reboot** — which matters, because
  rebooting is the cheapest thing a child can do and an in-memory count would be cleared by the
  very person it describes.
  <br>**It says what the tool did, never what anyone meant by it.** A family that genuinely crossed
  a time zone produces exactly the same count as a clock moved on purpose, so the card does not
  claim to tell them apart: it reads "clock change ignored — screen time and bedtime kept using the
  trusted time", and adds that nothing needs fixing. That is a fact you can check. It is also what
  makes the card safe to show the child as well as the parent, which is the arrangement research on
  monitoring finds survives; an accusation is the one that does not. A test asserts the wording
  never uses "tamper", "caught", "cheat" or "suspicious".
  <br>Deliberately **not** included: signals whose meaning is ambiguous. An enforcer that stopped
  ticking might be tampering or might be a Windows update, and mixing "we blocked this" with "this
  looked odd" is how a warning becomes one nobody reads.
- **What to do if you forget the control password.** There is no reset link and no recovery email —
  there is no account and no vendor, which is the point — and until now there was nowhere that said
  what to do instead. The README has a section, and `install` says it before asking you to choose:
  the way back in is to run `install` again from an elevated console on the child's PC, which keeps
  your curfew, rules, app limits, routines and granted extra time, and reuses the certificate so
  **devices you have already paired do not warn again**. Only the password changes. The reason this
  needed saying is a consequence of something otherwise good: signed-in devices stay signed in for
  30 days of inactivity, so you will hardly ever type this password — which is exactly what makes
  it easy to forget, and it is not a thing you can fix from a hotel.

### Fixed

- **You can now remove an integration, not just switch it off.** Turning one off stopped it
  granting, but there was no way to get rid of it: an integration you had finished with stayed on
  the card forever, still listed with its name and its reward. There is now a *Remove* button, and
  the registry is capped at twelve so a runaway or buggy client cannot grow the settings file
  without limit. The two arrived together deliberately — a cap with no way to remove anything is a
  trap rather than a limit, and reconfiguring an integration you already have is never blocked by
  the cap, so filling the list can never leave you unable to switch something off.
  <br>**Removing does not hand back today's bonus.** If an integration already granted today, the
  once-a-day record survives it being removed, so taking it out and putting it back cannot be used
  to collect twice — by a child who got hold of the dashboard, or by a phone retrying a sync it
  should not. The confirmation box says so, because the obvious way to troubleshoot an integration
  is to remove it and add it again, and doing that silently would look broken.
- **Two integrations could collide on a retry, and the second one would silently grant nothing.**
  A retried push carries an `Idempotency-Key` so a lost reply cannot cause a double grant. Those
  keys were stored without recording *which* integration sent them — so if two apps happened to
  choose the same key, and picking today's date is the obvious thing for an app to choose, the
  second push was handed the first one's answer. It reported success, and no time was added. Keys
  are now filed per integration, so two apps cannot see each other's.
  <br>The same fix closes the other half: one key reused for two genuinely different grants is now
  refused outright rather than answered with the earlier grant's result, which is what a client
  that reuses a key by mistake needs to be told. See `src/idempotency.rs` for why that answers 400
  rather than the 422 the (now expired) IETF draft suggests.
- **A parent using a screen reader was read a stopwatch instead of being told the live view had
  stopped.** The line under the screenshot — "updated 4s ago" — was marked as a region a screen
  reader should announce whenever it changes, and it changes **every second** for as long as a
  frame is on screen, not only while Live is on. So the one thing worth interrupting for, the view
  going stale, arrived as the 61st announcement in a minute of counting rather than as news. The
  counting line is now left to be read; a separate line, present only for screen readers, says
  "Live view stopped updating" and changes **only** when that becomes true. Nothing moves on the
  page, and a sighted parent still sees the same red timer.
  <br>This is the opposite of the fix the known-limits list had recorded for it, which was to mark
  the counting line as read-in-full — that would have announced the whole sentence every second
  instead of part of one. The entry was written from a count of attributes rather than from what
  the attribute did at runtime.
- **The dashboard's two forms were announced as just "form".** Signing in and changing your
  password are now named, as the child's page already named its own. The guard that had held the
  child's page to this now holds every served page, and the exemption the dashboard had is gone.

- **A bedtime set for one weekday covered the wrong night.** If you set a curfew window on
  specific days and it ran past midnight — "Friday, 22:00 to 07:00", which is how a bedtime is
  normally written — the tool applied your day choice to whatever day it happened to be checking.
  So a Friday window shut the PC down at **3am on Friday**, a school morning nobody asked about,
  and left the small hours of **Saturday** alone, which is the night you were actually setting.
  Both halves were wrong and neither was visible: the log showed a curfew firing, and one had,
  just not the one you set. A window now belongs to the night it opens on, and the line beside it
  says so as you edit — "Applies: Fri night, ending Sat morning".
  <br>**This changes behaviour if you use per-day windows that cross midnight**, which is the only
  configuration that was affected: a window on every day, or one that starts and ends on the same
  day, behaves exactly as before. Worth re-reading your curfew card once after upgrading.
- **A forged report could have wiped out your screen-time history in a few days.** The figures the
  focused-time columns are built from arrive from a helper running as your child, and the tool
  bounds them carefully — how many apps may be listed, how many page titles, how many seconds each
  may claim. What nothing bounded was how *long* a single app name or page title could be. The
  512-character limit that exists lives inside the helper itself, so it constrained an honest one
  and nothing else. Measured with the real code: a single forged report left 29 page titles
  totalling **919,913 bytes**, which is then written to disk every thirty seconds and folded into
  that day's stored row — enough to push your whole retained history out in about four days, where
  it is normally years. Titles and app names are now cut to the same 512 characters an honest
  helper produces, so real data is untouched, and two that become identical after cutting have
  their minutes added together rather than one replacing the other.
- **A forged report from the child's own machine could claim more time than had actually passed.**
  Focused-time figures arrive from a helper that runs as your child — the design assumes it may be
  hostile, and scales any report that claims more seconds than the interval it covers. The scaling
  divided by a total that was itself capped, so once the claimed figures were large enough that
  total stopped growing and every entry was scaled by too much: two forged entries could report two
  seconds of a one-second interval, and forty could report forty. Only the *reported* focus columns
  were affected — screen time, bedtime and every limit are measured separately and were never
  involved — so the visible effect was a number in the report that was simply false. Found by a new
  property-based test rather than by review, and it had survived every hand-written test because
  reaching it needs two extreme values at once, which is exactly the shape a chosen example does
  not have.
- **`nestwatch doctor` and the service log disagreed about the certificate by exactly one day.**
  The log warned at 30 days remaining and `doctor` — which a parent runs *because* of that line —
  said everything was fine until 29. The constant was shared; the comparison against it was written
  out twice, once with `<=` and once with `<`, which is the contradiction the constant was made
  public to prevent. There is now one function both ask, and a test that sweeps every day of the
  certificate's life against the original formula rather than against itself. (The first version of
  that test compared the two new callers with each other, which was a tautology that stayed green
  under the very change it was written to catch; found by mutating it.)
- **The README said there was no phone app. There is one.** Under "Not included" it read "A phone
  app — not built", while `docs/MOBILE-APP.md` — linked from the sentence immediately after —
  records that an Android client exists and pins this install's certificate. It is not only a stale
  sentence: `security::require_same_origin` deliberately declines OWASP's advice to fail closed
  when a request carries neither `Origin` nor fetch metadata, **because that client sends neither**,
  and read against "there is no app" that exemption looks like it protects nothing but `curl`. The
  section now describes what exists and calibrates it honestly — a completed walking skeleton for
  Android and iOS with an installable APK and no tagged release, so buildable rather than shipped —
  and says plainly that notifications reaching you away from home remain impossible here, because
  they need a server outside the house.
- **`install --new-cert` worked but was documented nowhere a person looks.** It reissues the TLS
  certificate, which is what you need after the PC's addresses change; `install` mentioned it only
  in passing, on one branch, and it appeared in neither `nestwatch --help` nor the README. For a
  command-line tool the usage message is the last hop outward, so a flag missing from it does not
  exist as far as anyone is concerned. It is now in both, with the cost stated (every paired device
  warns once more). A new test ties the option table to the printed usage so the next flag cannot
  repeat this — two sides of that triangle were already guarded and this was the unguarded one.

### Security

- **A connection that stalls part-way through a request is now closed.** `hyper` documents a
  30-second timeout for exactly this and it was doing nothing here: applying it requires a timer
  that `axum-server` never installs, after which the documented default silently resolves to
  "no timeout". So any device on your home network could open connections, send half a request, and
  hold them — and the resources were never reclaimed. Both protocols are covered, which matters
  because the server offers HTTP/2 as well: fixing only HTTP/1 is a fix an attacker steps around by
  choosing the other one, and it would have *looked* closed. Measured against the real binary
  before and after rather than reasoned about — a half-sent request that stayed open past 65 seconds
  now closes within 31, and an idle HTTP/2 connection within about 60.
  <br>**One case remains open and is recorded as `O81` rather than left to be discovered:** a
  connection that sends *nothing at all* is still held, because the code that decides which protocol
  is in use runs before either timeout exists. It is a leak rather than a lock-out — measured at
  about 42 KB per connection, with the dashboard still responding normally under 300 of them — and
  screen-time and bedtime enforcement are unaffected either way, since neither goes near the web
  server.

- **A guard against a Windows privilege-escalation route could not see part of what it guards.**
  Rust resolves a bare program name by searching the running executable's *own directory* before
  `System32`, and this installer runs elevated from wherever you left the `.exe` — so a planted file
  next to it could be run instead of the real Windows tool. A test scans the whole codebase to make
  sure no program is ever launched by bare name. It matched the text `Command::new("`, so any such
  call the formatter had broken across two lines was invisible to it, and the test reported success.
  Demonstrated by inserting exactly that call and watching it pass. Now scans whole text rather than
  single lines, with its own fixture test so the tolerance cannot be quietly undone. The failure also
  names the program now: it used to print the line the call starts on, which for a call broken across
  lines is `Command::new(` and nothing else — so the one report that existed to identify the offending
  binary did not contain it, in exactly the case the scan was rewritten to catch.
  <br>This is the third guard found with the same blindness in one day, after the route guard in
  0.5.1 below and a sibling in the other session's work, and a sweep found no fourth. What makes the
  *next* such guard safe by default — one shared reflow-tolerant reader, plus a build-time check
  that new guards use it — landed separately in the other session's work. Both scanners in that file now read
  tokens through the shared helper rather than carrying private copies of the reflow rule, which is
  what let three guards drift into failing open on the same day. What is still open is recorded as
  `O79`, and is about how the meta-guard picks files to check rather than about any scan.
- **A connection that connects and then says nothing is no longer held forever.** Both network gates
  in front of this service act per *request*, so neither ever saw a client that completed the TLS
  handshake and then sent no bytes at all. Those connections were held indefinitely — measured at
  ~42 KB and one handle each, so not a lock-out, but an unbounded leak that nothing reclaimed and
  that anyone on the LAN could grow at will. The cause sat above every timeout setting: the server
  sniffed each connection to decide HTTP/1.1 versus HTTP/2, and until it knew, it had built neither
  protocol's timeout machinery.
  <br>**The service now speaks HTTP/1.1 only**, which removes the sniffing step and lets the
  30-second header timeout arm immediately. Measured over a socket against the real binary: a
  connection that sends nothing is now **closed after 30.0 seconds**, where it stayed open past 66;
  a half-sent request is closed the same way.
  <br>What HTTP/2 was doing here was multiplexing the live-update stream, which the dashboard treats
  as optional — it already falls back to its 60-second refresh, and that is what happens now if you
  keep a great many tabs open at once. Nothing else changes: the dashboard, the child's page and the
  phone client all speak HTTP/1.1 and always could.
  <br>**Recorded because it nearly went wrong:** the obvious one-line version of this fix is
  actively dangerous. Restricting the server without also narrowing what the TLS handshake
  advertises leaves it offering HTTP/2, which every current browser then chooses — and the browser's
  HTTP/2 opening bytes are gibberish to an HTTP/1.1 parser, so the dashboard would have gone blank
  for everyone. Both halves ship together and a test fails if either is removed alone.
- **The password hasher moved to one generation of its cryptography, and the secrets on the managed
  PC now name their own random source.** `argon2` was pinned at 0.5, which held an older RustCrypto
  stack in the binary alongside the current one — two copies each of `digest`, `block-buffer` and
  `crypto-common`, because `sha2` had already moved on. Upgrading collapses them: duplicate crates
  drop from 20 to 16 and the graph from 398 to 395.
  <br>**Verified before it was made, because getting it wrong locks every parent out of their own
  dashboard** — the hash is written once at `install`, there is no rehash-on-login, and there is no
  remote reset. A PHC string produced by the previously shipped `argon2 0.5.3` was checked against
  the new build: it still verifies the right password and still rejects the wrong one, and the
  defaults are unchanged at `m=19456, t=2, p=1`, OWASP's current minimum. That check now ships as a
  test carrying the real 0.5.3 hash as a constant, so a future bump that breaks compatibility fails
  in CI rather than on a locked-out household.
  <br>Pairing tokens and redeemable time codes previously drew their randomness through
  `argon2::password_hash::rand_core` — a re-export of a re-export of a password-hashing crate. They
  now call `getrandom` directly, which on Windows 10 and later means **`ProcessPrng`**, Microsoft's
  documented primary interface to the per-processor PRNGs. The old path reached the deprecated
  `RtlGenRandom` through `advapi32.dll`, which is itself a thin wrapper around `ProcessPrng` — so
  this is the same bytes from the same generator, with one fewer DLL and one fewer deprecated entry
  point between the child's PC and its secrets.

- **Someone guessing your password can no longer erase the record of what this tool did.** A failed
  sign-in and a failed pairing attempt are written for a caller who has presented no session, no
  password and no code, at whatever rate the limiter allows — five a minute per source address, and
  a home network lets one machine hold many addresses. Those shared a single 2 MiB ring with your
  own history, so the cheapest event in the system could evict the most valuable one: measured, four
  hundred wrong passwords removed a recorded screen-lock from the audit page, which is the only
  place you can see what happened. They now append to their own file, rotating on its own budget,
  and the audit page reads both with a separate row allowance each — so a guessing run can destroy
  its own attempt history and nothing else, and cannot push your actions off the page either.
  <br>**Kept in full rather than thinned, and that is the deliberate part.** The cheaper fix is to
  write fewer lines — coalesce the failures, or record only the lockout. OWASP ASVS 5.0 **16.3.1**
  forbids it: every authentication attempt is logged, successful and unsuccessful alike, because
  failed attempts are the early indicator of credential stuffing and password spraying. **16.4.2**
  requires that logs cannot be modified, and an attacker evicting entries is modifying them. Keeping
  every attempt while denying it the power to evict satisfies both. What remains is stated plainly:
  someone who already **has** a session can still flood the action log through any signed-in
  endpoint, which no partition fixes and which the tamper model already treats as lost. Which events
  sit on which side is a list in the code rather than a convention, and a test fails when a new
  recording site appears that nobody has classified.

### Changed

- **`POST /api/extra-time` now says what is actually true about `minutes`.** The field was required
  on every request, but it is only ever read when *you* press the button — an integration's reward
  comes from its entry on this PC, never from the push. So a companion app had to send a number it
  knew would be ignored, and the only reason sending `0` worked is that the range check happened to
  sit on the other side of the branch. `minutes` is now optional, required only for a parent's own
  grant and refused with a message naming the missing field rather than complaining that zero is
  out of range. Integrations may send it, send zero, or leave it out; all three behave the same.
  `POST /api/curfew/extend` no longer silently accepts (and discards) a `source` field it shares no
  meaning with.
- **You can now keep a copy of your settings, and put them back.** *Settings backup*, at the bottom
  of the dashboard, downloads your curfew, daily limits, app rules, groups, routines and your
  child's language as one file, and restores it. There was previously no way to do this at all:
  the settings live in a locked folder reachable only from an elevated console on the PC, and
  `uninstall --purge` deletes them for good — so rebuilding the machine, or setting up a second
  one, meant re-entering everything by hand, routines included. The file deliberately contains no
  password and nothing about the machine it came from: not the port, not the certificate, not
  today's granted minutes, and **not the trusted-clock anchor**, because restoring another
  machine's clock would quietly weaken curfew enforcement on this one. Restoring never resumes
  enforcement you had paused, never revokes a bedtime extension you granted tonight, and is refused
  outright if the file is incomplete rather than being applied in half.
- **The tool now records what it deletes when the history file rolls over.** History is kept in two
  generations and the older is overwritten; the report card already told you the oldest day it
  could still show, but that describes what survived and cannot tell a new install from one that
  has silently dropped a year. A line is now written at each rollover saying how much went and the
  date it went up to, and it appears in your history download.
- **The screen-time report is now checked against generated histories, not only chosen ones.** The
  numbers on that card have to agree with each other — the total with the columns it is drawn from,
  the average with the days it averaged, the comparison with its baseline — and a disagreement
  between any two of them is invisible to a test that checks either alone. Eight properties now
  hold across randomly generated stores including duplicated days, days in the future, malformed
  rows and an empty history. **They found nothing**, which is the result worth reporting: the
  arithmetic was already right, including the case where the previous period was measured and
  totalled zero, where the percentage is genuinely undefined rather than infinite.
- **Notifications to your child can now be tested.** Nothing in the test suite could observe a
  single thing this product says to a child: every countdown, every warning, and the notice above
  went to a log line the tests could not read. Two real defects had already been found on the one
  message that *was* observable — it was English on every install, and it was the only one that
  never told the child where to ask — and the same exposure sat unwatched on all the others. The
  test double now records them, and the first end-to-end test of a child-facing message that is not
  a shutdown ships with it.
- **The weekly build now actually checks the code against today's compiler.** Its comment claimed
  it already did — that `fmt` and `clippy` ran on a moving `stable`, so a new release's lints would
  surface on a quiet Monday. They never have. `rust-toolchain.toml` pins 1.96.0, and rustup ranks a
  toolchain *file* above `rustup default`, which is the only thing the toolchain action sets; the
  repo's own `build.rs` already said as much ("CI uses 1.96.0"), so two files disagreed and the
  comment was the wrong one. A separate `stable-lints` job now runs `cargo +stable clippy` — the
  one override that beats the pin — on the schedule and on demand, blocking, and nowhere else, so a
  lint shipped this morning cannot fail an unrelated pull request. Measured before adding it:
  current stable (1.98.0, two releases past the pin) reports zero warnings on this tree, so the
  gate starts green and earns its keep on the *next* release.
- **Dependency updates are now grouped by what cargo thinks is breaking, not by what the version
  number says.** Dependabot classifies `0.5.3 → 0.6.0` as a *minor* update; in cargo it is a
  breaking one, and **24 of this crate's ~28 direct dependencies are `0.x`**. So the single
  "minor-and-patch" group — whose entire purpose was to be safe to skim — was swallowing exactly
  the upgrades worth reading, including rustls, axum, argon2 and tower-sessions. The three crates
  the old rule named as needing care were two-thirds unprotected by it. Patch updates keep their
  grouped, skimmable pull request; minor ones now get their own, so the breaking-for-`0.x` class
  arrives labelled. CI catches what fails to compile; it does not catch a cookie default or a
  cipher-suite list that changes quietly, which is the shape these take.

## [0.5.1] — 2026-08-31

### Security
- **The dashboard is no longer open to a page on another port when you view it from an older
  iPad or iPhone.** The check that stops a page your child serves from a different port on the same
  PC from operating your controls relied on a browser header — `Sec-Fetch-Site` — that Safari only
  began sending in **16.4, March 2023**. An iPad Air 2, iPad 5 or mini 4 can never reach that
  version, and that is exactly the kind of device a household ends up using as "the dashboard
  device". On one of those, the check was doing nothing at all: your browser sent the login cookie
  and no header, and the request was let through. Requests that carry no such header are now judged
  on `Origin` instead, which every browser has sent on form submissions since 2008. Nothing that
  worked before stops working — `curl`, health probes and the Android app send neither header and
  are admitted exactly as they were.
  <br>The comment in the source explaining why the header-less case was safe said those callers
  "carry no ambient cookie authority to abuse". That is true of `curl` and false of an old browser,
  which has a full cookie jar — it was the wrong half of the sentence doing the work. `SECURITY.md`
  repeated it, and additionally dated it to "pre-2020 browsers", which was wrong by three years.
  Both are corrected.
- **A guard protecting the login boundary could not see part of what it was guarding.** A test
  scans this project's own source for routes reachable without a password, so one added to the
  wrong router fails the build. It matched the text `.route("` — so any route the formatter had
  broken across lines was invisible to it, and a new unauthenticated route in that shape would be
  absent from both sides of its comparison and pass silently. That formatting is what happens
  automatically as soon as a route gains any per-route setting. Demonstrated against the shipped
  0.5.0 code, which accepted a deliberately unguarded route without complaint. The scan now
  tolerates the line break.
- **The two pages your child can reach without logging in now cap how much data they can send.**
  Both were on the framework's 2 MB default. The existing per-IP limits cap how *often* they can be
  called and said nothing about size, so between them they allowed megabytes of parsing a minute
  from someone who has not signed in. The cap is now 8 KiB — over five times the largest request
  the child's own page can produce.
- Added `Cross-Origin-Opener-Policy` and `Cross-Origin-Resource-Policy`, both `same-origin`. These
  are enforced by the browser rather than asked of it, so they still apply on the older browsers
  the first item above is about.

- **A second guard, this one over the child's own notices, could not see part of what it guarded.**
  Every message the child reads is meant to be built by a translation function, and a test scans the
  codebase to catch one written in place instead. It read the source a line at a time, so a call the
  formatter had broken across lines — which happens automatically once the arguments grow, exactly
  when a message is being composed — was invisible to it. A hardcoded English shutdown notice in
  that shape passed. Demonstrated by inserting one and watching the test report success. It now
  reads whole statements, so a call and the text handed to it stay together however they are laid
  out.

### Documentation
- **The README now says that one install manages one child.** There is a single budget, curfew and
  set of rules per PC, because nothing stored has a person in it — so two children sharing a
  machine share one budget, and a parent using that PC spends their child's screen time. This was
  always true and was never written down, which made it something you discovered by watching the
  numbers behave oddly.

## [0.5.0] — 2026-08-31

### Fixed
- **Changes you make now take effect at once, instead of up to 30 seconds later.** Both enforcers
  woke on a 30-second timer, so anything you did to call off a shutdown — extending bedtime,
  granting time, pausing the rules, switching curfew off — reached them at their next tick. Against
  a 60-second warning countdown that meant acting in the last half-minute could still lose: the PC
  powered off after you had cancelled it. The enforcers now re-check the moment a setting changes,
  measured at well under a second where it was previously up to 30.
- **Approving more time during bedtime no longer looks like it worked.** Screen time and bedtime are
  two independent limits: granting minutes moves the daily budget and has never moved the curfew. So
  a request approved after bedtime had started was applied correctly and the PC shut down anyway,
  with the dashboard reporting nothing but success — the tool made you look like you had broken a
  promise. The grant still goes through (banking minutes is a fair thing to do on purpose), but the
  confirmation now says what will actually happen: *"Bedtime is in force now, so the PC will still
  shut down."* It also warns when a grant is long enough to run into tonight's window — *"Bedtime
  starts in 30 min, so only about that much of this is usable tonight."* Covers both the bonus-time
  buttons and approving a child's request.
- **The dashboard no longer scrolls sideways on a phone, and "Log out" is back on screen.** The top
  bar could not wrap and its buttons were forbidden to shrink, so it needed 461 pixels — wider than
  every phone held upright, including the one the pairing QR is meant to be scanned with. The page
  was pushed 79 pixels wider than the screen: "Shut down" was clipped in half, "Log out" sat off the
  edge entirely, and reaching either meant scrolling the whole page sideways first. A second, less
  visible cause sat underneath it — a card whose contents set a 442-pixel floor for the column every
  card shares — so both are fixed. The page now fits exactly, with nothing cut off and no card
  overflowing inside.
- **The day-of-the-week boxes in the curfew are big enough to hit.** They were 17 pixels wide with
  21 pixels between centres, below the 24 the accessibility guidelines ask for on both counts, and
  they are the fiddliest thing on the page — fourteen of them, aimed at with a thumb.
- **A day in the screen-time report can be opened from the list as well as the chart.** Picking a
  day previously meant hitting its column, which is nine pixels wide and narrower still over a
  90-day window. The dates in *Day by day* are now buttons that do the same thing, so the chart is
  no longer the only way in.
- **Password managers can save the sign-in.** The form had no user-name field, which is what a
  manager keys a saved password on, so it stored and filled the dashboard unreliably — on a page the
  guidance tells you to use a long passphrase with, entered on a phone.
- **`doctor` no longer blames the install's age for something else.** Run anywhere other than
  Windows it reported the clock as anchored by an install that "predates the zone check" — including
  for an install made seconds earlier by the current build — and told you to re-install, which
  cannot record a time zone the platform never reports. It now says which of the two it is.
- The child's page no longer requests a missing icon and takes a 404 on every load.
- **The link your child is given no longer breaks when the router hands out a new address.** The
  install output printed the PC's LAN IP as the child's request-more-time link. That address is
  whatever DHCP happened to assign at install time, so a reboot onto a new lease left the child with
  a link that no longer loaded — the same change that sends a parent hunting for the dashboard, aimed
  at the person least equipped to work out why. It now prints `https://localhost:<port>/ask`, which
  needs no lease, no name resolution, and no knowledge of what the PC is called. The two addresses
  printed above it are unchanged: those are for reaching the dashboard from your phone, which is a
  different problem with a different answer.
- **The shutdown notice is now in your child's language, and stops calling bedtime a "curfew".** The
  two notices Windows shows as it powers the machine off — one when screen time runs out, one at
  bedtime — were written in English on every install. So a Dutch household got a Dutch countdown, a
  Dutch lock warning, and then an English explanation of why the computer was going off, at the one
  moment a child most needs to understand what is happening. Both are now translated. The bedtime
  one also no longer says *"Curfew"*: that is the word for the setting on your dashboard, it appears
  nowhere the child can see, and the countdown they had been reading a minute earlier says
  *"Bedtime"*. Naming the same thing two ways across two messages a minute apart is a small cruelty
  at bedtime.
- **If you have screen time set to shut down rather than lock, your child is now told where to ask
  for more.** The countdown warnings carry the address of their own page; the shutdown notice was
  the one child-facing message that never did. That made it a coin-flip on a setting you probably
  chose for unrelated reasons: an install set to **Lock** told them where to ask, and an otherwise
  identical one set to **Shut down** never did — on the harsher of the two endings, where the
  Windows dialog is the only thing on screen and there is no notification beside it to carry the
  address.
- **Pushing bedtime back now warns you when screen time will stop them anyway.** Bedtime and screen
  time are two independent limits, and the warning only ran one way: granting minutes during a
  curfew window explained that the PC would still shut down, but moving bedtime while the daily
  budget was already spent reported nothing but success — and the machine locked regardless. That is
  the same silent broken promise, on the button added to fix it, which is the one you would reach
  for next. **Later bedtime tonight** now says so — *"Screen time is already used up, so the PC will
  still lock"* — and points at **Add bonus time today**. It also warns when only part of the
  extension is usable: *"Only 20 min of screen time is left."*

### Added
- **You can give a later bedtime for one night.** Screen time had three ways to grant more; bedtime
  had none, so allowing a late finish meant editing the curfew window and remembering to put it
  back. **Later bedtime tonight** (+15/+30/+60 on the Curfew card) pushes tonight's window back and
  then returns it automatically — press it twice for an hour. It survives a restart, it is not
  undone by saving the curfew form, and it cannot switch a disabled curfew on. Stored as a moment
  in time rather than a countdown, so a late-evening extension does not quietly expire at midnight
  and shut the PC down mid-way through the time you granted.
- **The countdown warnings tell the child where to ask.** *"5 minutes of screen time left — good
  time to save."* now carries the address of their own page underneath, so asking does not depend on
  having been told the URL once, months ago. Uses `localhost` and the port you installed on, so it
  works from the machine they are sitting at without depending on the PC's name or its current IP.
  **Not shown during a curfew window** — extra time cannot move bedtime, so inviting them to ask
  there would promise something that cannot be delivered, and you would be the one left saying no.
- **The child's own page now shows their last seven days, and how often you looked.** Two facts
  about the child, told to the child. The week is totals only — a small bar per day, with a day
  nothing was recorded hatched rather than drawn as a zero, the same way your own chart marks it.
  Underneath it, a count: *"Your screen was looked at 3 times today."* Counts, never times: a list
  of times would be a timetable to plan around, and nothing is lost by aggregating, because Windows
  already draws its yellow border while a screen is actually being captured — the child could
  always see a look happening, just never that it had happened. Both in Dutch too.
  <br>Deliberately no app names and no page titles: `/ask` needs no sign-in, so anyone on your home
  network can open it, and a per-app breakdown there would publish your child's browsing to the
  household. The rules stay off that page as they always have — no blocklist, no limits, no bedtime.
- **The screen-time report says how far back it can see.** *History from 2026-07-01* now sits beside
  *Measured days*. Recorded history is not kept forever — the oldest days are deleted as the log
  rotates, with no setting and, until now, no notice — so a 90-day report could quietly be all there
  would ever be. This does not change what is kept; it makes the limit visible rather than something
  you discover. The date is the oldest day held on disk, so it does not move when you switch between
  7, 30 and 90 days.
- **Releases now carry a signed list of everything compiled into the binary.** `nestwatch.sbom.json`
  is published beside the `.exe` and attested to it, so the components of a binary you already
  installed can be checked against a newly disclosed vulnerability without rebuilding it. Verify with
  `gh attestation verify nestwatch.exe --repo emrecdr/nestwatch --predicate-type https://cyclonedx.org/bom`.
- The dashboard has a skip link and a top-level heading, so a keyboard or screen-reader user can
  reach the last card without passing the roughly 120 controls in front of it.

## [0.4.0] — 2026-08-27

### Security
- **A time-zone change could push bedtime back by up to two hours, every night.** Changing the time
  zone needs no administrator rights and raises no prompt, so it was already defended against — but
  the defence compared the *offset* the machine reported, and allowed an hour of slack so that real
  daylight-saving changes still worked. That slack was measured from the install-time offset, and
  true local time also drifts an hour from it every summer, so the two added up: an install set up
  in winter could be moved **two hours** in summer by selecting UTC. A 21:00 curfew became 23:00.
  <br>The fix is to compare the time zone *itself* rather than the offset it produces. Two different
  zones share an offset for half the year — Amsterdam in winter and London in summer are both the
  same number — which is exactly the ambiguity that was being exploited. Daylight saving now works
  precisely rather than by tolerance, because the machine's own zone is believed outright.
  <br>**Re-run `install` once to get this**, or use the new re-anchor button. An install upgraded in
  place keeps the older, weaker check, and `doctor` now says so plainly rather than reporting the
  clock as fine.
- **The release build can no longer be tampered with by a third-party action.** Three of the actions
  used to build the released `.exe` were referenced by a name that their authors can move at any
  time, and they run *before* the compiler in the same job that signs the result. Anyone able to
  move one of those names could have changed the source between checkout and build, and the
  signature would then have vouched for the altered binary perfectly truthfully — `gh attestation
  verify` would have passed on your machine. All of them are now pinned to exact, unchangeable
  versions. The rule is no longer "pin the ones that hold a key" but "pin anything that runs in the
  job that builds or signs".
  <br>Building and signing have also been separated into two stages, so the stage that compiles the
  program no longer holds the signing key at all. Pinning stops a name being moved; this stops it
  mattering. Nothing about the released file changes — the same `gh attestation verify` command
  works exactly as before — but the signature now vouches for something built where nothing had the
  means to sign.

### Added
- **Take your own history off the machine.** A **Download** button on the screen-time report saves
  every day this install still holds as a single file. Until now the history lived in a folder
  locked to Administrators — which is what stops your child reading it, and also stopped you — and
  `uninstall --purge` deleted all of it with no way to keep a copy first.
  <br>The file is the rows exactly as stored: nothing merged, nothing filtered, so you can check it
  against what the dashboard shows rather than take the dashboard's word for it. If the same day
  appears twice, that is what is on disk and the file says so.
  <br>**Worth knowing while you are looking at it:** the history has a ceiling. Each log keeps two
  generations and the older is deleted when it rolls over, so the oldest days do eventually fall
  off, and nothing warns you when they do. How long that takes depends on your child rather than on
  this program — it is set by how many apps and pages they use in a day. For light use it is
  decades; for a child hitting the 40-page cap every day it is closer to two or three years.
- **Your child's page can be in Dutch.** Their own page and the countdown warnings that appear on
  their screen; this dashboard stays in English. Choose it under **The child's language**.
  <br>Set by you rather than picked up from their browser, and that is deliberate: the most
  important sentence on their page is the one telling them what this tool can see, and the person
  being watched should not be the one choosing the language it is written in.
- **Re-anchor the clock without reinstalling.** If the PC genuinely moves to another time zone, the
  curfew used to stay on the old one until you re-ran `install` from an elevated console, standing
  at the machine. There is now a button. It asks first, because doing it straight after your child
  has changed the zone would accept their change as correct — you are the only one who knows which
  happened.
- **`doctor` now reports the clock.** It says which time zone the enforcement is anchored to, and
  **fails loudly** when the machine is set to a different one — which means either the PC moved, or
  somebody changed it and the limits held.
- **A request reaches you the moment it is made.** The dashboard used to notice a new request
  within a minute; now it is a second or two. It still checks every minute as well, so a phone that
  slept through the notification is never left showing a stale page.
- **Today's answer sits at the top of the dashboard** and stays there while you scroll: minutes
  left, requests waiting, and whether enforcement looks stopped. Eleven cards on one page meant the
  thing you open it for several times a day was in the same queue as the things you set once.

- **The pairing QR now carries the certificate's fingerprint, so an app can check it instead of
  asking you to.** Groundwork rather than a feature you can see today: nothing in the browser flow
  changes, because the fingerprint rides in the part of a web address that is never sent to a
  server. Scan the QR with a phone camera and it behaves exactly as it always has.
  <br>What it is for is the difference between *trusting* the first connection and *checking* it.
  Any app that pins this PC's certificate has to learn what the right one looks like from
  somewhere, and until now the only honest answer was to show you 95 characters and ask you to
  compare them against `nestwatch fingerprint` by eye. People do not really do that, and the
  research on it is unkind — attacks on inattentive comparers succeed somewhere between 6% and 72%
  of the time depending purely on how the characters are laid out. A fingerprint that arrives in a
  photograph of your own console is one nobody on your network was in a position to substitute, so
  the very first connection is verified rather than assumed.
  <br>The one visible consequence is that **the QR is denser** — it holds about three times as
  much, which takes it from 41 to 53 characters wide in the console. That was measured against the
  longest computer name the printed address can use, not just against a short IP, because a QR that
  wrapped would be unscannable and the whole thing would be worse than not doing it. If your
  certificate file cannot be read for any reason, the QR is printed exactly as it was before rather
  than the install failing over a decoration.
- **The report now flags game portals by name.** A page called "Poki - Free Online Games" now
  carries a small **Poki** badge beside it, on today's card and on every day of the screen-time
  report. Roblox played through the native app was always measured exactly, by program name; played
  through a browser it was just another page title in a list, which is the route a child takes when
  the app itself is blocked. The badge costs nothing to produce — the title was already being
  recorded — and it changes no measurement.
  <br>**It is a label, not a claim of coverage.** A renamed tab defeats it, and so does any site not
  on the list. The card says so: no badge means nothing was recognised, *not* that nothing was
  played. The badge carries the site's name rather than only a colour, so it does not depend on
  being able to tell two shades apart.
- **`doctor` now tells you when the machine cannot take screenshots at all.** On Windows 10 older
  than version 1903 the capture cannot work, and `doctor` used to report everything green while
  every screenshot failed forever — sending you looking in the wrong place. It now names the build
  and says plainly that only the picture of the screen is affected. On a supported machine it says
  so too, rather than staying silent: a check that says nothing looks exactly like a check that
  never ran.

- **The screen-time card now tells you when it checked and found nothing.** A day that introduced
  no new program used to look exactly like a day the check could not run — both were blank space.
  It now says so in a line: "Checked — nothing new today, against 40 earlier days of history".
  Plain text rather than the warning panel, because most days are quiet ones and a warning that
  appears every day stops being read.
  <br>**And it now says when the check has stopped.** If thousands of different program names have
  been used, there is nothing dependable left to compare against and the check gives up rather than
  calling familiar programs new. That used to be silent and permanent, and looked identical to a
  freshly installed machine — so the one behaviour the limit exists to catch was the one that left
  no trace. It now shows a warning naming the cause.

### Changed
- **The settings card is now called "Limits & rules".** It sat directly above a card called
  "Screen time" while itself being called "Screen-time & app limits" — one sets the limits, the
  other reports what was used, and on a phone, where you see one card at a time, the name was all
  you had to tell them apart.
- **The dashboard is about four times smaller to load, and a repeat visit sends almost nothing.**
  It was re-downloading all 324 KB of itself on every single visit, because it told your browser
  not to keep any of it. It now sends roughly 85 KB the first time and, on later visits, only asks
  whether anything changed — which on a phone at the far end of the house is the difference between
  a wait and no wait. Nothing is ever served stale: the browser still checks every time, it just
  stops re-sending what has not moved.
- **A rejected setting now tells you what the limit actually is.** "Minutes out of range" became
  "minutes must be between 1 and 240". Four places did this, including the one that let your child
  ask for more time.
  <br>The dashboard now shows you those sentences. It had been throwing them away and printing its
  own copy of the number instead — so the two could disagree, and raising a limit meant editing it
  in two places or being told the old one. Granting bonus time, issuing a code and applying a
  routine all now repeat what the server actually said. Refusing a code is the clearest gain: it
  used to say "Minutes 1–240, and at most 50 active codes" because the page could not tell which of
  the two had stopped it, and now it tells you which.
- **Your child is told what happened to their request.** They could ask, and the page could never
  answer: a denial reached them through no channel at all — it looked exactly like being ignored —
  and an approval showed up only as a number that changed by itself. It now says which, as soon as
  you decide.

- **Time codes are now six characters instead of eight.** The code you leave for your child to type
  in — worth a set number of extra minutes — is shorter to read off a note and shorter to retype
  without a mistake. The alphabet already leaves out `I`, `L`, `O` and `U` so there is no character
  that can be mistyped into a different working code.
  <br>**This does not meaningfully weaken it.** Six characters is still over a billion
  combinations, and what makes a code unguessable here was never its length: redemption is limited
  to five attempts a minute from any one device, which puts guessing one at roughly four hundred
  years. Codes remain single-use, worth 1–240 minutes, capped at fifty outstanding, and are never
  written to the audit log.

### Fixed
- **Buttons that looked enabled and quietly did nothing.** While the live view was fetching a
  frame, **Take screenshot**, **Expand** and the overlay's **Refresh** accepted your click and
  discarded it — no message, no spinner, nothing. Because a capture can take up to 15 seconds
  while the live view refreshes every 5 seconds by default, and as often as every 2, that was the
  usual case rather than a rare one. Your click now takes priority and cancels the frame already
  in flight.
- **Expand now stays sharp while the live view is running.** Opening the full-size view fetched a
  full-resolution frame, and the live view replaced it with a stretched preview within one
  refresh — and the live view being on is exactly the state you are in when you press Expand.
  Frames now follow whichever view is on screen: full while the big picture is open, preview for
  the thumbnail.
  <br>That is the most expensive thing this tool does, so it is bounded: it lasts only as long as
  you keep the overlay open, the unattended-session cap still applies, and the refresh-rate buttons
  are on the card if you would rather trade sharpness for cost.

## [0.3.0] — 2026-08-26

### Before you update
**Screenshots and the live view now need Windows 10 version 1903 or newer.** This is the one
thing here that can take away something you already had: the capture backend was replaced to
fix a child being able to defeat screenshots from a game's own display settings, and the new
one has no fallback on older builds. Everything else — screen-time limits, curfew, blocked
apps, the whole enforcement half — works normally on an older Windows, and `install` tells you
rather than refusing. Check with `winver`; anything still getting Windows updates is well past
it.

**Windows also draws a yellow border around the screen while it is being captured.** That is
the operating system's own disclosure and this app neither can nor tries to suppress it. Your
child will see when you are looking.

### Added
- **The report now shows *when* the PC was used today, not just how much.** A 24-hour strip above the
  totals, so "was he on at two in the morning?" is a glance rather than a guess — the one question
  every other number on that card cannot answer. It marks a session that is still running, and it
  marks one whose end it does not know, which happens when the service stopped while your child was
  still using the machine. Those are drawn as a marker with no width on purpose: pretending to know
  when it ended would be worse than admitting it doesn't.
- **The report now tells you when an app turns up for the first time.** A total tells you how much;
  this tells you what *changed* — a game that appeared yesterday and never before, a chat client you
  have not heard of. It sits above the totals because it is the one thing on that card you might
  need to act on, and it names how much history is behind the claim: "against 32 earlier days" and
  "against 1 earlier day" are very different statements, and only you can weigh them.
  <br>It notices an app when it is **used**, not when it is installed — which is also how the
  commercial tools do it, and it is the only signal available to a tool that deliberately watches no
  registry. An app installed and never opened is not a fact about your child's day. On the first day
  of history it says nothing at all rather than declaring everything new, and a quiet day shows no
  panel: a notice that appears every day stops being read.
- **The live view is dramatically cheaper, and you can choose how often it refreshes.** It used to
  send a full, lossless picture of the whole screen every three seconds — on a 4K monitor showing a
  game that is **20 MB per frame**, over your home network, from a laptop that is often your child's,
  to fill a panel a few hundred pixels tall. Live frames are now sized for the panel they go in:
  around **30 KB**, and near enough the same on any monitor. Clicking the picture, or **Expand**,
  still fetches a full-resolution one, because that is the moment you actually want to read
  something. A **2s / 5s / 15s** choice sits beside the Live toggle, and the live view now stops
  itself after fifteen minutes rather than running all day in a tab you left open.
- **A light/dark switch, in the top bar.** ☀️ and 🌙, with **Auto** beside them and selected by
  default — Auto follows whatever your phone or laptop is set to, which is what the dashboard has
  been doing since the theme was unpinned. The switch is for when that setting is wrong for the
  moment: checking at eleven at night on a phone still in daylight mode, or the reverse. Your choice
  is remembered on that device, and choosing Auto forgets it rather than freezing today's answer.
- **The three things you open the dashboard for are answered before anything else.** Is enforcement
  running, how much time is left today, is anything waiting for you — they used to live in three
  cards that were not next to each other, one of them below the fold on a phone, which is the device
  the setup QR hands you. Each says *unknown* when it is unknown, rather than guessing the
  reassuring answer.
- **The tab title tells you when your child is waiting.** It reads `(1) Nestwatch` while a request is
  pending, so a dashboard left open in a background tab is enough — you no longer have to look at the
  page to find out. It never shows `(0)`: a count it could not fetch is not a zero.
  This is the whole of what is possible without sending anything outside your house. Push
  notifications need a company's servers in the middle; a home-screen app cannot inherit the
  certificate you approved. Both are declined deliberately, and the cost is that a tab has to be open
  somewhere.
- **The report can now show time by category.** If you have grouped apps together — Games, School —
  those totals were visible for today and thrown away overnight. They are now kept, and the report
  leads with them, because "Games: 14 h" is a sentence and twenty file names is a puzzle.
- **Today's screen time now shows which apps your child has actually been in front of** — not just
  a total, and not a day late. Those minutes were already being measured every thirty seconds and
  written to disk; they only ever reached you in the next morning's summary, describing an evening
  that had already happened. The Today card now lists the ten apps in front longest so far, and the
  browser pages beside them.
  It also tells you when it *cannot* answer. An empty list on a busy afternoon used to look
  identical to a quiet one; if the helper that measures this is not running, the card now says so
  rather than showing nothing and letting you assume the best. It stays quiet on a genuinely quiet
  morning — the warning only appears once there is enough use on the clock to contradict it.
- **The screen-time report can answer "how much Roblox this month?"** Every breakdown on that card
  used to show exactly one day, so you could see last Tuesday and never a total. There are now
  most-used lists across the whole window, for time running, time in front, and browser pages.
- **You can choose how far back the report looks — 7, 30 or 90 days.** The setting existed and
  worked from the first release; nothing in the dashboard ever asked for it, so everyone saw thirty
  days forever.
- **Clicking a day on the chart shows that day.** The chart invited the question and could not
  answer it: the lists underneath were pinned to whichever day the code picked. Choose a column and
  all three follow it, including saying "nothing recorded" for a day that has none. Choose it again
  to go back. The columns are proper buttons now, so they work from the keyboard and announce
  themselves.
- **Apps are named the way you would name them.** `RobloxPlayerBeta.exe` reads as Roblox,
  `javaw.exe` as Minecraft (Java). The real file name is still there if you hover, and nothing
  underneath changed — limits still match on the file name, because that is what Windows gives us.
  Long totals read as `2 h 30 min` rather than `150 min`.
- **Per-app screen time can now measure what was actually in front of your child — but this has
  never run on a real machine.** ⚠️ The code is written and its arithmetic is tested; the half that
  talks to Windows has not executed once, here or anywhere. **Work through §D2 of
  [WINDOWS-TESTING.md](docs/WINDOWS-TESTING.md) before relying on it**, because the failure is
  quiet: if it does not start on your PC the new columns are simply empty, which looks like a child
  who used nothing rather than a feature that did not run. Nothing else is affected — totals,
  curfew and every limit behave exactly as before; this only measures.
  What it does when it works: until now a minimised game and a game being played looked identical,
  because an app counted while its process ran. A small helper runs inside your child's session,
  notices which window has focus, and reports back every 30 seconds; the daily report carries those
  minutes beside the old ones, so you can see that Roblox was *open* for two hours and *played* for
  forty minutes.
  Time spent away from the keyboard doesn't count, and the away-detection is exact rather than
  approximate: Windows reports how long ago the last key or click was, so the moment your child
  stopped being at the PC is known precisely instead of being guessed at when a timer trips.
  Three deliberate limits, written down in
  **[docs/FOREGROUND-TRACKING.md](docs/FOREGROUND-TRACKING.md)**: it **reports, it never enforces**
  (per-app limits still count running time, and a test exists to keep focus figures out of the code
  that decides when the PC locks — the helper runs as your child, so its numbers are your child's
  to choose); it identifies web use from **window titles only**, because the alternative was
  reconfiguring your children's browsers to harvest every domain they visit; and **an unmeasured
  stretch stays unmeasured** — if the helper is killed, that time reads as unknown, never as a
  confident zero.
- **The report can say what the browser was showing, not just that a browser was open** — same
  helper, so the same ⚠️ applies: **never run on a real machine.** Roblox in its own app was already
  named; Roblox streamed through a cloud-gaming site in a tab looked exactly like homework, because
  both were "chrome.exe". Browser time is broken out by **page title** — what the tab was called.
  Titles only, deliberately: **not addresses, and not a browsing history.** Reading the title of a
  window that is already in front costs nothing, while collecting the domains your children visit
  would have meant changing their browsers' DNS settings behind their backs. The list is capped at
  the heaviest few dozen titles a day, so a page that retitles itself in a loop cannot bloat the
  stored history.
  **Do not assume private browsing is covered.** Reading a window title *should* work there, since
  private modes hide history rather than window titles — but that has not been confirmed on a
  running machine, and until it is, treat Incognito as a gap rather than as watched.
- **[docs/MOBILE-APP.md](docs/MOBILE-APP.md) — what a phone app would and wouldn't buy.** Researched,
  not built. It would remove the certificate warning; it could not tell you about a time request
  while you're away from home, because that needs a cloud service this design refuses; and it would
  be a second interface to keep in step with the first, forever. Includes the two findings that
  cost the most to establish: an installable web page **cannot** work here (an iOS home-screen app
  doesn't inherit Safari's certificate exception), and the certificate-pinning recipe in the most
  popular Dart HTTP client's own documentation sends your password before it checks the certificate.
- **[docs/REMOTE-ACCESS.md](docs/REMOTE-ACCESS.md) — reaching the dashboard from outside the
  house.** Off-LAN access is still not a feature and still unsupported; what the guide adds is an
  answer to the question people ask anyway. Which arrangements work (a VPN that puts you on the
  home subnet), which quietly don't (port-forwarding, and tunnels that terminate at somebody
  else's server), why the monitored PC must never be the one running the tunnel, and what each
  choice costs — including what it does to the source addresses in your access log.

### Improved
- **The picture now tells you how old it is.** Under a live view you get "updated 4s ago", counting
  up on its own — and if the frames stop arriving it says so, in red, naming the time of the last
  one. Previously a live view that had stopped working looked *exactly* like a child sitting
  perfectly still: the last good picture stayed on screen, the toggle stayed lit, and nothing
  anywhere said the service had stopped, the child had signed out, or the capture had failed. For a
  feature you open at the moments you are most worried, that was the worst thing it could do.
- **Turning the live view off now stops it at once.** A capture already in flight is cancelled
  instead of being allowed to land afterwards — a picture that appears seconds after you said stop.
- **Five panels you rarely open are now folded away.** Routines, Time codes, Recent access, Usage
  history and Change password sit behind a heading you tap to open. On a phone — the device the
  setup QR hands you — you passed all five in full before reaching anything else, in the order they
  happened to be written rather than the order you need them. They stay one tap away, remember
  nothing, and work from the keyboard.
- **The dashboard now follows your device's light or dark setting.** ⚠️ *This changes how it looks.*
  A light theme was being built into every release and then made unreachable — both pages pinned
  themselves to the dark one, so roughly half the stylesheet shipped to every install and could
  never be shown. The pages no longer pin a theme, so a phone or laptop set to light mode gets the
  light dashboard and one set to dark gets the dark one. If you preferred it always dark, that is a
  one-line change in `web/src/app.css` — set `themes: dim --default, light;` and rebuild.
- **Eight more controls can be used with a screen reader.** The curfew on/off switch announced only
  as "checkbox, not checked", with nothing tying it to the heading beside it, and seven boxes in the
  rules editor — blocked apps, per-app limits, app groups, the routine name — had nothing but a
  greyed-out example inside them, which is a hint and not a name, and which disappears as soon as
  you type. Continues the pass that gave the tables their headers; the ✕ buttons beside those same
  rows were already labelled, which is what gave the omission away.
- **The dashboard is readable with a screen reader.** Its six tables had no column headers as far
  as assistive software was concerned — the header row was styled, not labelled, so a figure was
  read out without the column it belonged to. And the two panels that refresh by themselves every
  minute, today's usage and the more-time requests, changed silently: you were told the numbers
  once, on load, and never again. Both fixed, and a test now refuses a seventh table that repeats
  the first mistake.

### Fixed
- **Days over budget are now marked by a pattern, not only by colour.** The screen-time chart showed
  them in red against green, and in this theme those two are almost exactly as bright as each other
  — so to a red-green colour-blind parent the chart's whole point was invisible. Over-budget bars
  now carry diagonal stripes as well, at the opposite angle to the ones already used for days that
  weren't measured, so those two can't be confused either. The wording screen readers get was always
  correct and is unchanged.
- **The key beneath that chart now matches the bars it explains.** Adding the stripes above fixed the
  bars and left the little key underneath showing the old flat colours — so "over budget" was a plain
  red square sitting next to striped red bars, and "not measured" a plain grey one next to hatched
  ones. Two of the three were wrong, and wrong in exactly the way the stripes were added to fix: a
  parent who can't separate those two colours was handed a key written in the pair they can't read,
  explaining bars that had already been corrected. The key is now drawn by the same code that draws
  the bars, so it can't drift from them again.
- **The "updated 4 seconds ago" line under the live view no longer stops telling the truth.** The
  live view now switches itself off after fifteen minutes, and when it did, that line simply froze —
  still reading "updated 4 seconds ago", in the same ordinary grey, above a picture that could by
  then be hours old. That is worse than having no line at all: instead of leaving you unsure how
  fresh the picture is, it answered confidently and wrongly, which is the one thing the line exists
  to prevent. It now keeps counting for as long as a picture is on screen, however the live view
  stopped — whether it timed out, you switched it off, or it failed.
- **Pausing the rules now records that it happened, and says which kind of pause it was.** The usage
  history logged when a session of active use *began* but, on the pause path, never that it ended —
  so a history read back later showed sessions starting and never finishing. It also called two
  different things "paused": the toggle you pressed, and simply having no rules set up. Those now
  read as **paused** and **no rules** respectively, because only one of them is something you did.
- **The screen capture no longer comes back black for fullscreen games or for Netflix.** This is
  the most serious thing in this release. The capture was reading the composited desktop, which
  covers ordinary windows and ordinary browsing, and misses anything drawn straight to the screen —
  a game in **exclusive fullscreen**, and DRM-protected video. It was not a rare edge case: it is a
  radio button in nearly every game's own display settings, so a child who noticed could switch it
  on and permanently defeat the screenshot with no prompt, no password and no administrator right.
  You would have seen a black rectangle, which looks identical to a monitor that is switched off.
  <br>Windows now draws a **yellow border** around the screen while you are watching. That is the
  operating system's doing and this app neither can nor tries to suppress it — and on reflection it
  is the right trade for a tool that already tells your child, on their own page, that you can see
  their screen. The border makes that promise something they can verify rather than something they
  have to take on trust.
  <br>This raises the Windows requirement to **version 1903 or newer** for screenshots specifically.
  Everything else — screen-time limits, curfew, blocked apps, per-app limits — still runs on older
  builds, and the installer says so rather than refusing.
- **Screenshots on a scaled display should no longer lose part of the screen.** On the 125% and 150%
  scaling Windows picks by default for most laptops, the capture asked the system for a picture
  larger than the screen it was reading from — predicted to lose about a third of the frame at 125%
  and over half at 150%. Marked *should* deliberately: this one is reasoned from the two APIs
  involved and has not yet been confirmed on real hardware.
- **The screenshot is now of the primary monitor, as the app always claimed.** With two screens it
  took whichever Windows happened to list first, which is not necessarily the main one — so it could
  have been quietly watching the wrong screen, indefinitely, with nothing on the page to say so.
- **Updating over an existing install could silently do nothing.** If anyone was signed in to the PC,
  the update failed to replace the program file and quietly restarted the old version instead — so you
  would run the installer, see it finish, and still be on the previous build. The cause was a
  background process left over from the running version, which keeps the program file open; the
  installer now closes it first. It never showed up in testing because it only happens when someone
  is actually logged in, which is most evenings and no test machine.
- **Uninstall could report success while leaving parts of itself behind.** Same cause: a file it could
  not delete produced a note in passing and an otherwise cheerful ending. It now stops and tells you
  exactly what is still there and how to finish the job. Getting this wrong in the reassuring
  direction is the worst option available — you would walk away believing the controls were gone.
  It also now checks the end state rather than each step: the firewall rule is confirmed gone
  (removing it was previously fire-and-forget, so a failure was silent), and a service that Windows
  has only *marked* for removal — which happens whenever the Services window is open — is reported
  while you are still looking at the uninstall, instead of surfacing later as an unexplained error
  on your next install.
- **`doctor` now tells you if you are running a different build from the one installed.** Copying a
  new version onto the PC does not update the service, so it was possible to download a fix, run the
  check from the download, and be told everything was fine about a service still running the old
  code. It now says which build is installed and which one you just ran.
- **The switch beside "Curfew" now says what it is doing.** It was a bare toggle: you could see that
  it did *something* and had to guess what. It now reads **Off**, **On**, or **On — no hours set**,
  matching the switch on the screen-time card, which has always shown its state. The third case is
  real — a window whose start and end are the same time never fires, so a curfew can be switched on
  and still do nothing.
- **The bedtime time boxes were clipping their own clock icon.** The field was about 39 pixels wide
  inside its padding; "22:00" needs 33 of them, which left no room for the picker button and it
  landed on top of the digits. Both pairs are now wide enough.
- **The selected item in a group of buttons no longer wears the "do this" colour.** The chosen theme
  and the chosen report window were painted the same green as **Save** and **Take screenshot**,
  which made a settled choice look like something you still had to press. They now use a quieter
  selected style. The green means "this is the action to take" and is worth keeping for that.
- **Your child is now told the screen can be seen.** One line on the page they use: *"A parent set
  this up and can see this screen, which apps you use, and how long for."* Nestwatch already goes out
  of its way not to know things — it records what a tab was called and never its address, and refuses
  to read browser history at all. Being silent about the screen was the one place that did not match.
- **A pending request from your child could be completely invisible.** If the dashboard could not
  reach the service, the "More-time requests" card and its counter were both hidden — they only
  appeared when the count was above zero, and a failed check left the count at zero. So a child who
  had asked for twenty more minutes and was waiting looked exactly like a child who had asked for
  nothing. The card now stays on screen and says the answer is unknown, and the counter reads `?`
  rather than claiming a number it does not have.
- **Signing out left the previous session's figures on screen.** Only three things were cleared;
  the access log, usage history, screen-time report, time codes, pending requests and saved routines
  all survived, so the next sign-in showed stale numbers as current until each was re-fetched. A tab
  left open overnight showed yesterday as today.
- **Clearing every day on a bedtime window made it apply every day.** Unticking all seven boxes is
  the natural way to say "not this week", and it does the opposite — an empty selection means daily.
  That was true before and is still true, because it is what an unset schedule has to mean; what
  changed is that the window now says *"Applies: every day"* beside itself, in a warning colour when
  it happens by accident. Previously the only hint was the smallest text on the card, below the
  whole set of windows, and it never reacted when you cleared the last box.
- **The bedtime day boxes could not be told apart.** They were labelled with one letter each —
  `M T W T F S S` — so Tuesday and Thursday looked the same, as did Saturday and Sunday, and a
  screen reader announced nothing more than "T, checkbox". They now read `Mo Tu We Th Fr Sa Su` and
  announce the full day name.
- **Forms across the dashboard had been rendering unstyled since the interface library was
  upgraded.** Four class names were removed by that upgrade and left behind in the markup — 69
  references across both pages. Nothing reported it, because a class that no longer exists still
  looks like styling to anyone reading the source; the browser simply has no rule to apply. Two of
  the four were doing real work: one set the size of every field label, the other stacked labels
  above their inputs. Both are restored, and a test now compares every class in the markup against
  the stylesheet that actually ships, so the next upgrade's leftovers fail the build instead of
  quietly changing how the product looks.
- **"0 min used today" was shown before anything had been loaded.** The card started from a
  placeholder of zeroes and read them out as measurement, so a dashboard that had not yet reached
  the service — or could not reach it at all — stated as fact that your child had used no time. It
  now says the figures have not loaded until they have. Figures that *did* arrive stay on screen if
  a later refresh fails: they are then out of date rather than unknown, and the staleness warning
  already covers that case. Signing out forgets them too — otherwise the next sign-in showed the
  previous session's numbers as today's, and a tab left open overnight made "today's" mean
  yesterday's.
- **A failed request for more time looked exactly like no request at all.** When the dashboard could
  not load a list, it kept whatever it had and said nothing, so a card with nothing in it meant
  either "nothing to show" or "this failed and you were not told" — and there was no way to tell
  which. That is worst on pending time requests, where both the header badge and the card itself
  are hidden when the list is empty: a server error rendered as a child who had asked for nothing,
  on the screen whose whole job is to show that they had. Failures are now reported, and the lists
  that had no message to show — routines, time requests, one-time codes — have one. The error
  messages the other lists already carried were dead code for the case that actually happens: they
  fired only if the network dropped, never if the server itself returned an error.
- **A day's per-app detail could be silently dropped.** When the same date turned up in both
  `usage.jsonl` and `screentime.jsonl`, the report kept whichever row listed more apps — so a row
  holding the same apps *plus* richer detail could lose the tie and have that detail discarded. The
  day still displayed, with less in it than was recorded, which is why nothing looked wrong. Found
  while adding the `focused` map, and it would have thrown that map away on exactly the installs
  that upgraded mid-life.
- **Denying a request could have granted it.** The approve/deny handler took a yes/no flag, and
  anything that was not literally "no" counted as yes — so a wrong value granted the child the
  minutes instead of refusing them. The two buttons on the page always passed the right thing, so
  this was never wrong in normal use; it is fixed because the direction it failed in is the wrong
  one for a parental control, and because the mistake is invisible at the call site. The decision
  is now spelled out, and anything unrecognised denies.
- **The dashboard could tell you enforcement was fine when it could not reach the PC at all.**
  The "enforcement may not be running" warning is the one that matters most — every other number
  on the page looks normal when the limits have quietly stopped being applied. It was suppressed
  in exactly the case it exists for: if the dashboard's request to the service failed, the page
  kept its starting values, read the missing answer as a good one, and showed nothing. It now
  stays quiet only until the first answer has been *attempted*, and reports honestly after that —
  including when the attempt failed. Both banners go through the same check, so they cannot
  disagree.
- **The screen-time chart drew nothing.** Thirty days of data, an empty chart, and no message to
  say why — the figures above it and the day-by-day table below it were right the whole time, so
  the page looked merely bare rather than broken. Shipped in 0.2.3, found by opening the dashboard
  in a browser rather than by reading it. The bars are now built as HTML instead of SVG, which
  removes the cause rather than working around it, and a test refuses the shape that caused it.
  *Cause, for the curious:* the bars were repeated by an Alpine `<template>` placed inside the
  `<svg>`. A `<template>` written inside `<svg>` is parsed into the SVG namespace, where it is not
  an HTML template and has no content to clone, so the loop produced nothing.
- **A new security advisory could go unnoticed for as long as nobody pushed.** The check that fails
  the build on a vulnerable dependency only ran when something else triggered a build, and GitHub's
  own alerting was switched off for the repository — so for a tool that gets installed and then left
  alone for months, nothing was watching in between. Alerts are on, advisories now open a pull
  request by themselves, and the full check also runs every Monday.
- **The build now notices when the compiled stylesheet is older than the toolchain that compiles
  it.** It already warned when the CSS was older than the markup. It could not see a Tailwind or
  daisyUI bump, so a build here could be styled by one version while the release was styled by
  another — which is exactly what had happened: 0.2.3 shipped with 4.3.3 against a local 4.3.2.
- Four `unsafe` blocks in the Windows code kept their safety reasoning in the function's
  documentation rather than beside the block. The reasoning was right; it was in the place a reader
  scrolling to the block does not look. All eight now match, and the lint that catches it is on.

### Security
- **An hour of live viewing no longer erases your security history.** Every live frame wrote its own
  line to the access log. At the old refresh rate that is 1,200 lines an hour, and the log keeps
  about 4 MB — so roughly **two days of live viewing would push out every login record**, every app
  closed, every password change, to make room for a timer. Watching a screen and losing the record
  of who signed in is a bad trade. Detailed captures — the button, and **Expand** — are still logged
  one for one, because those are few and deliberate; the live view's small frames are now counted
  and written as one line every five minutes. The log reads better for it: *the screen was watched
  for forty minutes, and looked at closely five times*.
- **Nothing served by Nestwatch is stored in your browser's cache any more.** A picture of your
  child's screen is the most sensitive thing this app produces, and nothing had ever told the
  browser not to keep it on disk.
- **The dashboard can no longer run code built from a string.** `script-src` is now `'self'` alone
  — earlier this release it stopped allowing inline scripts, and it now also refuses `eval` and
  anything like it. That closes the last route by which injected text on the page could become
  running code.
  The interface library was the reason it was ever allowed: its normal build turns every expression
  written in the markup into a function at runtime. The page now ships that library's strict build,
  which reads those expressions with its own parser and cannot reach anything outside the component.
  Twenty-six expressions moved out of the markup to suit it. Verified with the tighter rule actually
  in force: the dashboard loads with no errors and everything still works.
- **A tampered-with screen-time helper can no longer grow the service's memory or your disk without
  limit.** The helper that measures which window is in front has to run as your child to see your
  child's windows, so everything it reports is treated as something your child could have chosen —
  and the checks on it bounded what the numbers could *say* without bounding how many of them there
  could be. A modified helper could name thousands of invented programs, or send one line that
  never ends. There are now ceilings at each point the data comes to rest, set far above anything a
  real machine produces, and the busiest genuine entries are the ones kept — so a flood costs the
  flood, not the record of what your child actually used. This only ever affected the new
  never-yet-released tracking; nothing that was shipped behaved this way.
- **The dashboard can no longer run a script that arrives in its markup.** Both pages kept their
  JavaScript in the page itself, which meant the policy had to permit inline scripts in general —
  and that permission is what an injected `<script>` would have needed. The code now lives in two
  ordinary files, so the permission is gone. Nothing about the page changes for you; this closes
  the gap between "we don't do that" and "that can't happen".

### Internal
- **The build no longer claims the stylesheet is out of date when it isn't.** Tailwind skips writing
  the file when the compiled output would be byte-identical, so the build's freshness check — which
  compares modification times — reported a successful rebuild as stale after almost any edit that
  didn't change a class name. A warning that fires when nothing is wrong is worse than no warning,
  because it teaches you to ignore the one time it's right. The build now stamps the stylesheet on
  success. Contributor-facing only; nothing about the app changes.
- **The capture backend is now named in `Cargo.toml` instead of inherited**, with a test that fails
  if it is ever left to a default again. The dependency declares no default, so a plain version
  requirement silently selected the older of its two implementations — no warning, no error, no
  failing test, which is how it survived thirteen review passes. The test reads the manifest as
  text, so it works from any machine rather than needing Windows and a game.
- Screen captures are JPEG rather than PNG. Two crates added; the PNG stack stays regardless,
  because the capture library pins that feature itself — verified with `cargo tree` after
  predicting the opposite and being wrong. Raising PNG's compression instead was measured at
  **1,477 ms per frame** against 44.7 ms today, and rejected.
- **Curfew's two halves are one decision again.** The part that schedules the shutdown and the part
  that gives your child the heads-up were separate machines, joined only by the loop that called
  them — so rules about how they interact ("don't promise bedtime is coming while it is already
  happening") had nowhere to live and no way to be tested. They now come out of a single call, and
  the tests drive the real thing rather than a stand-in. Nothing behaves differently; what changed
  is that it can no longer *start* behaving differently by accident.
- **The stylesheet shrank by 15%, and the reason was not what two earlier passes assumed.** Both had
  hunted individual words in comments, because a comment mentioning a component ships that component.
  That was real but tiny. The actual cause: Tailwind's `@source` setting does not *replace* its
  automatic file detection, it adds to it — so the build had been scanning the whole tooling
  directory, including its own configuration and test files, since the beginning. Turning automatic
  detection off took the stylesheet from 102,181 to 86,736 bytes.
  The comment problem is fixed structurally too: the build now scans comment-free copies of the two
  pages rather than the pages themselves, so prose can no longer ship anything. Two things were
  learned by measuring rather than reading. The first build after that change made the stylesheet
  *grow*, because the new script's own documentation lists the component names it exists to keep out
  — a file explaining the trap was springing it. And pointed at the bundled Alpine library, the
  comment stripper removed 13,543 bytes from a file containing no comments, because minified code is
  full of slashes that are not comment markers. Bundled files are now left alone, and the script
  refuses to continue if any file loses more than half its bytes.
- **The enforcement check stopped gathering four things it immediately threw away.** Every thirty
  seconds, forever, it asked Windows for the CPU share, disk-I/O counters, memory use and full
  executable path of every process on the machine — several hundred of them — and read two fields.
  It now asks for the two. The dashboard's process panel, which genuinely needs the memory figure,
  keeps its own richer call; the two are separate types now so the cheap path cannot quietly be
  asked for the expensive number again. **Windows-only code that has never run** — it compiles clean
  for the target and is covered by tests through the fake, which is worth exactly what that is
  worth.
- **The screen-time report stopped reading the entire usage history to find thirty rows.** It parsed
  every line ever written to `usage.jsonl` — session starts, locks, warnings, grants — and then kept
  the daily summaries, which are one line a day. The cost grew with how long Nestwatch had been
  installed rather than with the window asked for. Lines that cannot match are now rejected before
  they are parsed, with the real check still done on the ones that survive, so a routine named after
  an event cannot sneak into the report.
- **A test now pins which pages work without signing in.** The handlers for you and the handlers for
  your child live in one file, and what separates them is which of two routers they are registered
  on, in a different file. Both look identical where they are written, so putting one in the wrong
  place is a single-line mistake with nothing local to catch it — and one direction of that mistake
  hands your child a control meant for you. Adding a route to the unauthenticated set now fails the
  build unless it is listed deliberately, with a note saying why it needs no password.
- **The stylesheet grew by 1.5 KB from three words in code comments, and shrank again.** The same
  defect as the `steps` one below: `tab`, `list` and `step` are all names of interface components,
  and prose containing them ships the component. This is the second time in one day, which says the
  hazard is structural rather than careless — the scanner reads comments as candidate class names,
  and no amount of care makes English avoid a vocabulary that includes "list".
- **The stylesheet shrank by 2.4 KB because two code comments stopped using the word "steps".**
  Tailwind finds class names by scanning the source files as raw text, so it does not distinguish a
  class from English prose — and daisyUI ships a `steps` component. A comment reading "Width steps
  up with the screen" was therefore emitting that entire component into every build, for a widget
  the product does not have. Measured by stripping every comment and rebuilding: prose was
  responsible for ~2.4 KB, and is now responsible for 21 bytes. Worth knowing before writing the
  next comment, and worth knowing that it cuts both ways — a class named only inside `:class` in
  JavaScript is found for the same reason, which is why `@source` scans `.js` too.
- One `accrue_capped(map, data, cap)` replaces `accrue` + `retain_top` at four call sites, and both
  halves are now private. The module's own doc had argued that `accrue` was kept separate from
  `clamp` "so the bound cannot be skipped" — while leaving the *count* bound skippable, which is
  exactly how the persisted tally ended up as the one map without it. Outside the module there is
  now no way to fold data in without bounding it, and the compiler says so. One mutation to that
  single function now fails all three flood tests; it previously took breaking three call sites.
- Two markup guards, both for defects with no symptom, joining the three that already scan these
  pages. `every_class_in_the_markup_has_a_rule_in_the_shipped_css` compares every static `class`
  against the compiled stylesheet — it reports all 69 dead references when run against the markup
  as it was, and nothing against the markup as it is. It also fails on a stale `assets/app.css`,
  which `build.rs` could previously only warn about, and a warning that scrolls past is
  indistinguishable from none. Two things it deliberately gets right, both of which produced false
  findings first: it reads only static `class="…"`, because Alpine's `:class` holds JavaScript and
  scanning it reports `===` and `null` as missing classes; and it undoes CSS escaping first,
  because Tailwind writes `2xl:max-w-[110rem]` as `.\32 xl\:max-w-\[110rem\]`.
  `every_form_control_can_be_named_by_a_screen_reader` counts a wrapping `<label>` as a name, so
  the per-weekday budget boxes pass as they stand. The class scan reads both quote styles and has
  its own test pinning what it picks up: a scanner that quietly covers less than it claims is a
  worse defect than the one it was written to catch, because it looks like coverage.
- `the_read_limit_clears_the_largest_honest_line` pins `foreground::MAX_LINE` against the biggest
  line a well-behaved watcher can emit — 170,170 bytes at the worst case for JSON escaping. The
  three numbers that decide it (`MAX_PAGES`, the title and process-name buffers in `watcher.rs`,
  the 30-second emit cadence) live in three files and are edited independently, and a limit set
  below that figure discards real samples as if forged. 64 KiB, the obvious round number, is under
  it by a factor of three.
- Lint policy moved from CI's command line into `Cargo.toml`, so `cargo clippy` and the editor
  enforce what CI enforces. Turning on `undocumented_unsafe_blocks` is what found the four above —
  it is allow-by-default, so `-D warnings` had never switched it on.
- The dashboard's 744-line script and the child page's 136-line script moved out of the markup
  into `assets/app.js` and `assets/ask.js`. Beyond the policy change above, this is what made it
  possible to test them at all. Three source scans guard the shapes that would silently undo it:
  no inline script, no `<template>` inside `<svg>`, and `scope` on every column header.
- **Tests for the dashboard's own logic, where there were none** — 81 of them as this is written:
  the version comparison, the
  enforcement-staleness check, the chart's bar heights, the shared day formatting, and the
  "any limits set" check. They run on `node:test`, which ships with Node, so nothing was added to
  the project's dependencies; `npm test` in `web/` runs them, and CI runs them on both Linux and
  Windows. The first run is what found the staleness bug above.

## [0.2.3] — 2026-08-24

### Added
- **Install offers to fix what it finds.** The checks added in 0.2.2 reported problems and left
  you to run the commands. Three of them it can now do itself, if you say yes: setting the
  network to Private, unblocking a file Windows marked as downloaded, and re-enabling a service
  left disabled. Asked one at a time, defaulting to **no**, since these change the machine's
  settings. `install --fix` answers yes in advance for an install with nobody at the console.
- **The dashboard shows which version is on that PC**, with a button to check whether it is the
  latest. The check runs in *your* browser, on the device you are reading the dashboard on —
  the monitored PC still contacts nothing, and nothing is checked unless you press it.
- **`nestwatch remote-setup`** prints a script that turns on remote administration properly, so
  you can install a new build over the network instead of walking to the PC. It generates the
  whole thing with this machine's name filled in — the usual step-by-step advice is dangerous to
  follow halfway, because the first command opens an unencrypted way in that later ones close.
  `--off` prints the teardown. See the new
  [docs/REMOTE-UPDATE.md](docs/REMOTE-UPDATE.md), which also explains why there is no auto-updater.
- **`doctor` now notices remote administration.** Unencrypted remote management is reported as a
  failure — on a home network anyone can capture the sign-in exchange and crack it later — and
  encrypted remote management as a reminder that you left a way in open.

### Improved
- **The dashboard uses the width of a large screen.** It stopped at 1024px, so on a 1920 monitor
  it used barely half. Now 1280 at large sizes and up to 1760 on very wide ones — still bounded,
  because a table stretched across a 4K display is harder to read, not easier.
- **The screenshot opens full-window.** It was capped at a size where you could see something was
  on screen but not read it. Click the picture or press Expand; Escape closes it. There is a
  Fullscreen button for the whole monitor, and live refresh keeps working while it is open.
- Warnings that tell you to change a Windows setting now give the command, not a path through
  Settings — you are usually already at a prompt that can do it in one line.

### Fixed
- **A first-time install could fail even though the service had started.** The installer asked
  Windows for permission to start and delete the service but not to *read its status*, so every
  check came back refused and it concluded the service never started — then deleted it. Only
  fresh installs were affected; upgrades worked, which is why it went unnoticed.
- **Installing over a running Nestwatch was refused.** The pre-flight port check added in 0.2.2
  saw the port in use — by the copy already running — and reported it as a conflict that stops
  the install. Fresh installs were fine, which is why it went unnoticed; every *upgrade* was
  blocked, including the remote one this release documents. It now recognises its own running
  service, and only when the port matches: a service on 8443 no longer excuses something else
  holding the 9000 an `install --port 9000` asked for.
- **A refused install could claim nothing had changed when something had.** Accept an offered fix,
  then fail on a different blocker, and the report still signed off with "Nothing has been
  changed on this machine." — printed immediately after changing the machine. It now says so.
- **Install error text printed with large gaps mid-sentence** ("the registered path may⎵⎵⎵⎵⎵⎵be
  wrong") — line continuations had been removed without collapsing the indentation.
- `nestwatch help` listed the `install` flags out of alignment and omitted `--reset-config`,
  which the README documents.
- **A mistyped option was ignored instead of refused, and one of them inverted the command.**
  `remote-setup --of > teardown.ps1` wrote the script that *enables* remote administration into a
  file named teardown — which the next step tells you to run, elevated. `install --prot 9000`
  installed on the default port and said nothing. Unrecognised options are now refused, naming
  the option and listing what the command does accept.
- **The remote-setup script's firewall step could look hung.** It selected the plaintext-WinRM
  rules by piping every firewall rule through a port lookup — one query per rule, hundreds on a
  stock Windows install. That matters more than the seconds: it is step 4 of 6 in a script that
  must not be interrupted, since step 1 opens the unencrypted listener step 3 closes, so the step
  most likely to be cancelled was the one whose cancellation does the most harm. It now queries
  the port filters directly, which is Microsoft's documented way to select rules by port. The
  script also **verifies the firewall result** now, not just the listeners, and refuses to finish
  while any inbound rule still admits 5985.

### Internal
- **Pre-flight now warns when the tools that enforce bedtime are missing.** It checked the four
  that `install` itself needs and none of the two the curfew needs — so `shutdown.exe` or
  `rundll32.exe` missing from a stripped Windows image meant a clean install, a working dashboard,
  and nothing happening at bedtime. A caution rather than a blocker: the install is genuinely
  fine. A test derives the list from the call sites, the way `tests/spawn_paths.rs` already does,
  because the hand-written list is what fell behind.
- `Finding` carries `Option<Remedy>` rather than a `Remedy::Manual` variant, so every value of
  that type is something the installer can actually perform. `apply` no longer has an unreachable
  arm returning an empty success.
- `tool_output` moved from `preflight` to `syspath`. The installer's *mutation* path depended on
  the pre-check module purely to format a subprocess error; `syspath` already owns how Windows
  tools are invoked.
- `cargo deny` now refuses HTTP-client crates (`reqwest`, `ureq`, `curl` and friends). "Nothing
  leaves the house" was stated in `SECURITY.md` and enforced by nothing: the dashboard's CSP is
  checked by a test, but a CSP constrains the browser, not the service. Adding one outbound call
  to `src/` would have kept every gate green. The `[bans]` policy was empty while CI was already
  running `cargo deny check bans`.
- Three more facts that were stated in two places now have something holding them together: the
  page's external URLs against the CSP allowlist, the installed binary's name against the paths
  the docs spell out, and the accepted-options table against the code that reads the flags.
- The guide and the generated remote-setup script are pinned to each other by a test. They had
  drifted: the guide named a firewall rule and a certificate file that the script does not
  create, so setting up with the script and tearing down with the guide would have left the
  encrypted-remoting port open.

## [0.2.2] — 2026-08-24

### Added
- **Install checks everything before it changes anything.** It used to find problems as it hit
  them, part-way through registering a service and overwriting files — so a machine with three
  problems cost three separate attempts, each ending somewhere different. Now every precondition
  is checked first, together, and *before* the password prompt:
  - the port is free (otherwise the service starts, can't bind, and exits within a second)
  - the Windows tools it needs are present
  - no leftover service is sitting disabled or still being deleted
  - the file isn't still marked as downloaded-from-the-internet
  - the network is Private, not Public

  Anything that would stop the install is reported **before a single change is made**, so it can
  say — truthfully — that nothing on the machine was touched. Anything that only *affects* the
  result is reported and the install continues.

### Fixed
- **The most common reason the dashboard "doesn't load" is now caught at install.** The firewall
  rule only applies on Private and Domain networks. On a Public one Windows blocks every
  incoming connection, so the address and QR code time out from every device — while the install
  reports success and the service runs perfectly. Previously this was a reminder printed on
  every install, next to an unrelated one, whether or not it applied.
- **A first install no longer prints two alarming errors about settings that were applied.** The
  restart-on-failure configuration ran once before the service existed (failing with "the
  specified service does not exist") and again afterwards, where it quietly worked.

## [0.2.1] — 2026-08-24

### Fixed
- **A first-time install could destroy a service that had started correctly.** The installer
  registers the service, starts it, then watches until it reports running. It was asking Windows
  for permission to start and delete the service but not to *read its status* — so every check
  came back "refused", the installer concluded it had never started, and deleted it. Upgrades
  were unaffected, which is why this went unnoticed: only a fresh install could hit it. If your
  install failed with *"the service did not reach a running state"*, this was almost certainly
  why, and the service was probably running at the time.

### Improved
- **Failures now say what Windows said.** Errors from the service manager were reported as "IO
  error in winapi call" regardless of the actual problem, discarding the error code that names
  it. Every failure now reports the code, what it means, and what to do — including the common
  ones: a leftover service still being deleted, a service left disabled by a half-finished
  removal, and permission refusals.
- **The install prints its own progress, not other programs'.** Lines like `processed file:`,
  `Successfully processed 1 files` and `Deleted 1 rule(s)` came from the Windows tools the
  installer calls and are now hidden unless something fails, where they explain it. One of them
  was worse than noise: a `[SC] ... FAILED` line that the installer printed and then ignored.
  If that step fails it now says so, and what it costs — the service still installs and runs,
  it just won't restart itself automatically.
- The install banner names the version: `== nestwatch v0.2.1 :: install ==`.

## [0.2.0] — 2026-08-24

### Changed
- **The password minimum is 8 characters, down from 10** — and there are still no rules about
  mixing letters, digits and symbols. Current guidance (NIST SP 800-63B Rev 4) says requiring
  those makes passwords worse, not better, so instead the obvious guesses are refused:
  `12345678`, `password123`, one character repeated, a straight run, a short pattern repeated.
  An all-digit password is fine if it isn't one of those. `docs/SECURITY.md` explains the
  reasoning, including where this departs from the standard and why.

### Fixed
- **Two settings saved at the same moment could corrupt `config.json`.** Every writer shared one
  temp file, so two overlapping saves interleaved into it and the result was published over the
  real config. A corrupt config stops the service from starting, which locks the parent out until
  a reinstall — the worst thing this file can do. Each save now writes to its own temp file, and
  the mutate-and-persist pair is serialized, so a save can no longer land an older snapshot on
  top of a newer one and silently revert a setting at the next restart. Reachable from ordinary
  use: approving a time request while a rules change is still saving.
- The certificate and its key are written the same way as everything else in the data folder, so
  an interrupted write cannot leave a half-cert whose fingerprint no longer matches the one
  printed at install.
- **Install no longer gives up on a service that is merely slow to start.** It waited 6 seconds,
  which is less than Windows Defender can spend scanning a newly written program the first time
  it runs — so a service that was about to come up fine was rolled back. It now waits 30 seconds,
  the same as Windows itself.
- **A failed install now tells you what happened.** "The service did not reach a running state"
  named no cause and suggested nothing. It now reports what the service was last seen doing,
  which separates *never started* from *started and stopped* — different problems that had the
  same message — names the likely causes in order, and points at the log and Event Viewer. It
  also says plainly that nothing was left behind, so it is safe to fix and try again.
- **A typo in the password confirmation no longer aborts the whole install.** It asks again.

### Improved
- **Every password rejection now says what was actually wrong.** Too short reports the number of
  characters it counted, so "it says 8 but I typed 10" is answerable instead of an argument. A
  mismatch says whether the two entries differ in length and by how much, without showing either.
  A leading or trailing space is pointed out rather than silently accepted or silently removed.
  The dashboard shows the same explanations as the installer instead of its own guess.

### Security
- The dependency license and duplicate-version policies are now enforced on every push. They were
  written but never run, so nothing checked that the dependency tree stayed compatible with the
  MIT license the project ships under.
- Released binaries carry a **signed build-provenance attestation**. The published checksum only
  proves a download wasn't corrupted; the attestation proves the binary came from this
  repository's release workflow, and is checkable with
  `gh attestation verify nestwatch.exe --repo emrecdr/nestwatch`.
- Dependency and workflow updates are proposed automatically, so a pinned action can no longer sit
  quietly on a version with a known advisory.

## [0.1.0] — 2026-08-19

First release of the current codebase. The project was developed privately before this point;
the history was reset and versioning restarted, so this entry describes what the software does
rather than what changed.

### Screen-time limits
- **Daily budget** in minutes, optionally different per weekday, counting only *active* use — not
  idle, locked or logged-out time. Survives reboots and resets at midnight.
- **When the budget is spent:** lock, shut down, or warn only.
- **Countdown warnings** to the child at 15, 5 and 1 minutes, for both the budget and bedtime.
  A budget shorter than a threshold never announces it, a mid-day restart does not replay warnings
  already passed, and granting extra time re-arms them.
- **Curfew** — one or more time windows per weekday, with the same countdown, then shutdown; a
  cancelled shutdown is re-issued rather than offering another countdown to cancel.
- **Resists clock tampering.** Changing the PC's time zone — which Windows lets a standard user do
  with no prompt — cannot reset the day's tally or move the curfew window. Real daylight-saving
  changes are still followed.

### Visibility
- **Today's usage** — minutes used and remaining, with per-app and per-group bars.
- **Screen-time report** — the last 30 days as a chart, with per-app minutes for apps that have a
  limit, plus a comparison against the previous period. Days the service was not running show as
  **not measured** rather than zero, so a stopped enforcer cannot be mistaken for a quiet week.
  The figures count time the PC was unlocked with an app *running* — not focused attention, and
  not per-account — which the card states, because that makes them different from a phone's.
- **Usage history** and an **access log** of logins with their source address.
- **`nestwatch doctor`** — is the service up, the port listening, the firewall rule right, the
  network private, the certificate valid, and is anything actually being enforced. Every problem
  prints its fix. The report leads with the build version.

### Remote control
- Screenshot the desktop (with optional live refresh), list and kill running apps, lock the
  screen, or shut down with a warned countdown — from any device on the same home network.

### Asking for more time
- The child's own page shows the time left and can request more; the parent approves or denies.
- Single-use offline codes cover times the parent is away or the network is down.

### App rules
- Blocklist, per-app daily limits, and groups sharing one pool. Deliberately documented as
  habit-shaping rather than a wall: matching is by filename, so a renamed copy escapes them. The
  budget and curfew are the controls that hold.

### Security
- **LAN-only** — a Windows firewall rule *and* an application-level check, two independent gates.
- **HTTPS** with a self-signed certificate whose fingerprint is printed at install and reprintable
  on demand, so a new device can be verified.
- **Argon2id** password hashing with per-IP throttling that a stranger cannot use to lock the
  parent out; sessions survive reboots.
- **Origin-checked requests** — a login cookie alone cannot distinguish this dashboard from a page
  served on another port of the same PC, so every request is checked against the browser's own
  report of where it came from. Links, bookmarks and the pairing QR still work.
- **Windows system tools are called by absolute path**, never by bare name, so a look-alike file
  beside the executable cannot be run with administrator rights.
- **Data directory restricted** to the system and administrators: the password hash, TLS key and
  every log are unreadable and undeletable by a standard user.
- **Tamper-resistant service** a standard user cannot stop, with automatic restart configured.

### Known limits
Recorded openly in [docs/OPEN-FINDINGS.md](docs/OPEN-FINDINGS.md) and on the project page, because
a tool like this is worth less if it overstates itself: app rules lose to a rename, time is counted
while an app runs rather than while it is watched, totals are per-machine rather than per-account,
a wedged enforcer is reported but not yet restarted automatically, and a local administrator on the
PC can defeat all of it by design.
