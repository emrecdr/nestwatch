# App-limit warnings — design

Approved by the owner on 2026-12-15. A small change: mostly `src/rules.rs` and its tests.

## Why

The owner's son reported that when an app's own time limit runs out, NestWatch closes the app with
no warning. That is true today: `RulesEnforcer::decide` sends `Kill(pid)` and, once, an
after-the-fact `AppStopped` notice ("Roblox.exe has used its 60 minutes for today, so it was
closed."). Only the PC's daily budget gets a heads-up, at 15, 5 and 1 minutes (`src/countdown.rs`),
and so does bedtime. The owner wants an app's own limit to warn the same way, so the child can save
and wrap up, with nothing harder to manage for the parent.

## Goals

- 15, 5 and 1-minute warnings before an **app limit**, a **`*` limit** or a **group limit** closes
  an app.
- Only while the apps it covers are open. App time is charged only while the app is open and
  someone is using the PC (`Usage::accrue`), so the time left only moves then, and a warning can
  only fire then.
- Each threshold once on the way down, the same rules as the PC countdown (`Countdown::observe`):
  - the first reading after a restart primes silently;
  - a limit shorter than a threshold never announces it;
  - more time re-arms the warnings;
  - a limit lowered past a threshold announces the minutes there are, not the threshold. (Changed on
    2026-12-22, for the PC's time and bedtime too: it said 15 with 6 left.)
- In English, Dutch and Turkish, like every other child-facing message.
- Recorded in the usage history, like `budget_countdown`.

## Non-goals and anti-goals

- **The app still closes exactly at its limit.** No grace minute and no new setting. The owner
  declined both a one-minute grace at zero and a single 5-minute warning.
- **Blocked apps get no warning.** They are closed on sight, with no time involved.
- **No warning when the PC's time ends first.** The PC's own countdown already covers that moment,
  and two popups for one ending would be noise.
- No new dashboard view. Countdown rows go to the usage history, which the dashboard's **Usage
  history** card lists, as it lists `budget_countdown` rows. The export's download carries neither:
  it holds the daily totals only. (Corrected during the build: this line first said the export
  carried these rows and the dashboard showed neither.) Since 2026-12-16 that card's detail column
  says what a countdown row counted down and how much was left ("Games: 5 min left"), where it
  showed only the reason tag, or nothing for the PC's and bedtime's rows.

## Approaches considered

1. **One countdown per limit** (chosen). An app limit, a `*` limit and a group each count down on
   their own remaining time, with the same `Countdown` the PC uses. This matches what the owner
   described: warnings "for app limits, `*` limits and group limits". A group warning is one popup
   for the whole group, however many of its apps are open.
2. **One countdown per open app, on the earliest of its limits.** This is more precise for an app
   under two limits. But a group with two open apps gives two popups at the same moment for one
   pool, and the child is told about apps instead of the limit the parent set. Rejected.
3. **Warn only at 5 minutes, from the kill path.** Less code, but the owner chose 15, 5 and 1.
   Rejected.

## Decided

**By the owner:** everything under Goals and Non-goals above.

**Calls I made, approved with the design:**

- **"The PC's time ends first"** means the daily budget or bedtime, whichever is sooner. The budget
  is read the way the PC countdown reads it, including a routine about to start below what is
  already used. Bedtime is minutes until the curfew window opens, and counts as zero while it is
  open. A limit's warning is skipped when that time is **at or below** the limit's remaining time;
  on a tie the PC warns. A skipped warning is still observed, so its countdown stays in step.
- **What the warning says:**
  - An **app limit** names the app, as the process calls itself (the name the closing notice uses):
    *"Roblox.exe: 5 minutes left today — good time to save."*
  - A **group** or **`*` limit** names the limit as the parent wrote it, then the open apps that
    will close: *"Games: 5 minutes left today — good time to save. Then Roblox.exe and Minecraft.exe
    close."* A `*` limit that matched a page names the browser, because the browser is what closes.
  - The 15- and 1-minute texts follow `budget_countdown_message`'s pattern. 15 states the time;
    5 adds "good time to save"; 1 is short and ends with "!".
  - The same ask-for-more hint is appended as on the PC countdown (`with_hint`). Approving the
    request it leads to adds time to the whole PC, not to the app, so after the build (2026-12-17,
    the owner's choice) the dashboard's requests panel says so and points at the app's own
    **More today** raise. The hint was kept: it is the child's only way to ask, and the reason he
    writes tells the parent which app.
- **More time today re-arms an app's warnings**, as a grant re-arms the PC's. This falls out of
  `Countdown`: remaining rises, then crosses again.
- **A spent limit stands its countdown down** (`reset`), as the PC's does. The closing notice takes
  over, and a later raise primes silently rather than announcing a threshold the child never
  crossed.
- **One app under two limits** (its own and a group's or a `*` limit's): the app's own limit gives
  way, as it does to the PC, when the other limit closes the app at or before it does; otherwise
  each limit warns for itself. (Changed during the build, 2026-12-16, at the owner's choice: the
  design first let each limit always warn for itself, which could show "Game.exe: 15 minutes left"
  beside "Games: 5 minutes left … Then Game.exe closes" in the same tick.)
- **History row:** `app_countdown`, written only when the popup was shown (`notify_child` returned
  true), the same rule as `budget_countdown`. Fields: `limit` (the name shown), `reason`
  (`app_limit` or `group_pool`, the existing `StopReason` tags), `minutes_remaining`,
  `limit_mins`, `closes` (the app names).

**Settled during the build**, where the design was silent (reported to the owner with the build):

- **Nothing is said while nobody is at the PC** (the screen locked, or nobody signed in). The
  countdowns are left alone, as the PC's is, so a threshold is still there to cross when somebody
  is back, rather than a popup going to a locked screen.
- **An app closed in the same check is never named as about to close.** Blocked, or over another
  limit, it is gone before the warning is given.
- **Two groups may share a name.** Each counts down against its own limit, so a group's countdown
  is kept by its name and its place among the groups of that name.

## Constraints

- `decide` stays pure. Bedtime reaches it as a new `Tick` field, read in `run_rules_enforcer` from
  the same config guard and clock reading the tick already takes
  (`Curfew::mins_until_active`, `Curfew::is_active_at`).
- Thresholds come from `WARN_AT_MINS`, so they can never differ from the PC's. Remaining minutes
  are rounded down, as the PC's are, so "5 minutes left" never promises more than there is.
- Memory is bounded: one `Countdown` per configured limit, and entries for removed limits are
  dropped. The rules already cap their entries (`MAX_RULE_ENTRIES`).
- Child-facing text goes through `*_message(lang)` functions with a test over `Language::ALL`, as
  `tests/translated_strings.rs` requires.

## Left to the builder

- The `RuleAction` variant's exact shape, and the type keying the countdowns. App, pattern and
  group names live in separate namespaces, so a group named like an app must not share its
  countdown.
- Dutch and Turkish wording, following the existing messages' register.
- Docs: a README line in the **Warnings** row; a CHANGELOG "Added" entry; and a Windows checklist
  item. A new checklist item changes the counts quoted in README, `docs/OPEN-FINDINGS.md` and
  `docs/WINDOWS-TESTING.md`.
