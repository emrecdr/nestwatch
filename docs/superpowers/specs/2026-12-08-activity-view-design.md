# Activity: a Day / Week / Month view of what the child does on the PC

Date: 2026-12-08. Status: approved by the owner and built, with two calls made while checking it
in a browser: a running week or month keeps an empty slot for each day still to come, and on a
phone each app's bar sits on its own line under the name.

## Intent

The parent wants to see what their son does on the PC: **every app he used, not only the limited
ones**, how long, and for a **day, a week and a month**, with the apps he spends most time on at
the top. Apple's Screen Time is the model they named. They find the current dashboard confusing
even though most of the data is already there.

Why it is confusing today (read from the code, 2026-12-08):

1. Each app has two numbers in two lists. "Most-used apps" is **open** time, and it only ever lists
   apps that have a limit, because `rules::Usage::per_app_secs` is tallied only for limited apps.
   "Most time in front" is **on-screen** time, for every app (`foreground_secs`). The second is the
   one the parent wants, and it is the one that is easy to miss.
2. Today and the past are in two cards far apart. The report card ("Screen time") is the 15th card
   on the page, and its history stops at yesterday.
3. The day bars show only a total, and the app lists are plain numbers.
4. Periods are rolling (7 / 30 / 90 days), not calendar weeks and months you can step back through.
5. You cannot pick one app and see its time day by day.
6. There are no hours for past days. The rollup row is one summary per day. Only today has a
   timeline, built from session events.

## Goals

- One card, **Activity**, that answers "what is he doing on the PC" for a **Day**, a **Week**
  (Monday to Sunday) or a **Month** (calendar month), with arrows to step back and forward.
- Every app with on-screen time in the chosen period, heaviest first, each with a bar and its time.
  The top ten show by default; "Show all" shows the rest.
- Today included: the Day tab opens on today, and this week and this month include today so far.
- A chart: per-day bars for Week and Month, coloured by his top apps. Per-hour bars for Day.
- Pick an app to see its time on each day of the period.
- Keep what the current card does well:
  - unmeasured days shown as unmeasured (hatched), never as zero
  - over-the-limit days marked
  - the "new app" notice
  - browser page titles
  - the download
  - "History from"
  - the enforcement-may-not-have-run warning
  - a text alternative for the chart

## Non-goals

- Automatic categories like Apple's (Games, Social, ...). That needs a maintained catalogue of
  Windows programs.
- On-screen time per app group. See Categories under Design.
- Hours per app. Only a per-hour total is recorded, because per-app hours cost 24 times the
  storage for every app, for years.
- Pickups and notifications (Apple-specific).
- Any change to the phone app (nestwatch-mobile). It does not read `/api/screentime`.
- Any change to retention. The logs keep what they keep today, which is years of rollups.
- Open (background) time for apps without a limit in history. `running_secs` covers every program
  under the child's account, system processes included, so as a report it is noise.
- Any change to what a limit, a group or the budget enforces. On-screen time stays report-only
  (`foreground_time_cannot_trigger_a_per_app_limit`).

## Anti-goals (a failure even if it works)

- A headline number that disagrees with the daily limit's count ("Today's screen time").
- An unrecorded day, or a day with no on-screen data, drawn or summed as zero.
- More places on the page showing app time than before.
- A view that only works at desktop width. The parent may read it on a phone.

## Constraints

- The dashboard's CSP: scripts from self only, no inline script. Alpine's CSP build: no template
  literals or complex expressions in attributes. Bars must be HTML, never an Alpine `<template>`
  inside `<svg>` (`web::tests::no_alpine_template_inside_svg`). A `:style` binding is allowed
  (`style-src-attr 'unsafe-inline'`).
- Three dashboard languages, English, Dutch and Turkish (`LANGS` in `assets/app.js`). Every new
  string goes in all three. `web/test/app.test.js` holds every table to `en`'s shape.
- On-screen time comes from the watcher, which runs as the child. It is untrusted and report-only.
  An empty `focused` map means "not recorded", never "nothing".
- Rollup rows are kept for years. Anything added to a row is small and bounded.
- The per-hour tally must use the same trusted clock and time zone as the day boundary
  (`clock::now()`, `config::today()`), so an hour cannot land in the wrong day at midnight.
- Accessibility at the level the current card holds: bars are buttons with labels, colour is never
  the only carrier, a text list mirrors the chart, and every control has a target of at least
  24 px or an equivalent control that does.
- Mutation testing runs on new code in CI (Rust and web). Test both sides of every bound.

## Approaches considered

1. **Rebuild the Screen time card into the Activity view, with calendar periods and today's live
   row from the server, and per-hour recording from now on.** Chosen. One card replaces the old
   one, and every number in it comes from one server call.
2. **Dashboard only.** Fetch 90 or 365 days and work out weeks and months in the browser. Cheaper,
   but today is missing (the report ends at yesterday) and hours are impossible. Those are what
   "during the day" needs.
3. **A separate page next to the old card.** Leaves three places showing app time, the confusion
   the parent wants gone.

The owner handed the how to the builder ("research, analyze, decide"). Approach 1 is the builder's
pick, stated to the owner on 2026-12-08.

## Design

### On the PC: record minutes per hour (from the update on)

- `rules::Usage` gains `hour_secs: [u64; 24]` (`#[serde(default)]`, so an older tally still
  parses). It is reset with the rest of the day in `read_on`.
- `Usage::accrue` adds `delta_secs` to `hour_secs[hour]`, where `hour` is the local hour of the
  tick on the trusted clock. `Tick` gains that hour, set where `today` is set and from the same
  reading. `Tick` is built in one place in production and four test helpers, all in `rules.rs`.
- So the hours of a day add up to `total_secs`: they count the same thing the daily limit counts.
- `PreRollover` carries the hours, and `rollup_row` writes `"hours": [m0, ..., m23]`, minutes per
  hour, rounded to the nearest minute. It is always written on new rows. An absent key on an old
  row means "not recorded".
- A paused day's row (`paused_row`) is unchanged.

### On the PC: `GET /api/screentime?period=day|week|month&date=YYYY-MM-DD`

- `period` and `date` pick a calendar period: the day itself; Monday to Sunday containing `date`;
  or the calendar month containing `date`. A `date` after today is treated as today. Bad values
  get 400.
- The response is the existing `Report` with these changes:
  - `period`, `from`, `to`, `prev_from`, `prev_to` (dates), and `includes_today`.
  - `days`: one `DayRow` for each date from `from` to `to`, not past today. A day with no row is
    unmeasured, as now. When the period includes today, its last row is **built from the live
    tally** (`Usage::load_for_today`) by the same `rollup_row`, so today looks like any other day,
    and is marked `today: true`.
  - `DayRow` gains `hours: Option<Vec<u64>>`. `None` means not recorded.
  - `total_mins` includes today so far.
  - `daily_avg_mins` is the average over **completed** measured days in the period, so a half-over
    today does not drag it down. `prev_daily_avg_mins` is the same for the previous period
    (previous day, week or month). `change_pct` compares the two averages, not the totals,
    because periods differ in length and the current one may be unfinished. `None` when either
    side has no measured completed day.
  - `focus_totals` lists every app (cap `foreground::MAX_APPS`, 200) instead of 25. `page_totals`
    stays at 25. `app_totals` (limited apps' open time) is still served, for the app view.
    `group_totals` is still served but nothing reads it now that the card no longer lists group
    totals (see Categories below); the download writes stored rows and never used it. Removing
    it would leave each day's `groups` unread too, so that is a cleanup of its own.
  - `first_seen` becomes **period-aware** (builder's call, 2026-12-08). It lists the apps whose
    first day with on-screen time, across the whole retained history plus today's live row, falls
    inside `from..=to`. Today counts, so "New today: Fortnite" appears the same evening. It keeps
    today's rules:
    - `None` when there is no earlier day with on-screen evidence to compare against, or when the
      history holds more than `MAX_BASELINE_APPS` (2,000) distinct names.
    - At most `TOP_FIRST_SEEN` (8) named, with the full count.
    - Its wording says "this day", "this week" or "this month" instead of "today".

    The old rule, which looked only at the newest completed day, would show the same notice on
    every period the parent stepped back to.
  - `history_from` is unchanged.
- `?days=N` is retired. Its only caller is the card this replaces: the phone app never calls
  `/api/screentime`, and an integration cannot reach it. With no parameters, the route answers for
  this week. `docs/SECURITY.md`'s row ("up to a year back") becomes "any day, week or month still
  held".
- Access is unchanged: the route stays behind the dashboard session, and an integration still
  cannot reach it (`integration_may_reach`).

### On the dashboard: the Activity card

Placed directly under **Today's screen time**, replacing the **Screen time** card. The title is
"Activity" (Dutch "Activiteit", Turkish "Etkinlik"), so it is no longer confused with
"Screen-time & app limits".

```
 Activity                               [ Day | Week | Month ]
 ‹  Mon 1 – Sun 7 December 2026  ›                     Download
 Total 14 h 20 m · Daily average 2 h 03 m · 12% less than last week
 ▇ ▅ █ ▃ ▆ ▇ ▂        bars = screen time per day, coloured by top apps
 M T W T F S S        ■ Roblox ■ Chrome ■ Discord ■ Minecraft ■ Other
 New this week: Fortnite (40 min)
 Apps (17)
 Roblox          ████████████   6 h 10 m
 Google Chrome   █████          2 h 40 m
 Discord         ███            1 h 30 m
 ... Show all 17
 In the browser (page titles, top 25)
 History from 3 March 2025
```

- **Tabs.** Day, Week, Month. The last choice is remembered in `localStorage`, as the language
  is. The first visit opens on Day, which shows today.
- **Arrows.** Step to the previous or next period. "Next" is disabled when the period includes
  today. A "Today" button appears once the parent has stepped away from the current period.
- **Headline.** Total, daily average and the change against the previous period. The total is the
  daily-limit count (`minutes_used`), the same number "Today's screen time" shows.
- **Week and Month chart.** One bar per day; the height is that day's total. Segments show the
  period's four heaviest apps by on-screen time, each in its own colour. Everything else, the
  remaining apps and time with no app in front, is one neutral segment, "Other". An unmeasured day
  is hatched, as now. A measured day with no on-screen data is a plain neutral bar labelled "apps
  not recorded". Choosing a bar opens the Day tab for that date.
- **Over the limit** (builder's call, 2026-12-08). The current chart's main signal is kept, by
  shape rather than colour, because colour now names apps:
  - Each bar with a known budget has a dashed line at the budget's height.
  - A day over its budget has a marker above its bar.
  - The key, the bar's label and the day list all say "over the limit".

  The line is also what shows *how far* over a day went.
- **Day chart.** 24 bars, one per hour, the minutes he was on in that hour. A day recorded before
  the update has no hours, and says so in a line instead of an empty chart.
- **Apps.** Every app with on-screen time, heaviest first: name (`appLabel`), a bar relative to
  the heaviest, and the time. The top ten show, then "Show all N".
- **Choosing an app.** In Week and Month the chart redraws for that app alone (its minutes per
  day), with its total and daily average. For an app that has a limit, a line adds its open time
  ("counted toward its limit: X"). In Day it shows the app's minutes that day and offers "See its
  week". A clear "Show all apps" returns.
- **Empty and missing.** A day or period with no on-screen data and some screen time says "Which
  apps he used wasn't recorded" (the threshold `FOCUS_EVIDENCE_SECS` already used for today). A
  period entirely before the history starts says so.
- **Kept from the old card.** The enforcement-may-not-have-run warning, the "new app" notice and
  its quiet and gave-up states, In the browser, History from, the download link, and the
  newest-first text list of days (now the text alternative for the bars, with each date a button
  that opens that day).
- **Categories, retired from this card** (builder's call, 2026-12-08). A group's history is
  recorded only for groups with a limit (`AppGroup::has_pool`). It counts the time a member was
  *open* plus matched page time, not on-screen time. Listed beside an on-screen app list, it would
  bring back two disagreeing numbers. A parent who made groups only to sort apps would see nothing
  at all.
  - Each limited group's progress stays on the Today card, as now.
  - The group history stays recorded and in the download.
  - On-screen time per group, for every group, is possible later: match each day's on-screen apps
    against today's group definitions. It is left out here as its own piece of work.
- **Retired.** The 7 / 30 / 90 buttons, the pinned-day panels, the "Most-used apps" list (open
  time moves into the app view, where it means something), and today's session timeline (the Day
  tab's hours replace it).
- **Today's screen time card.** Loses "In front today" and "In the browser today", which move to
  Activity's Day tab. It keeps the budget bar, extra time, the per-limit rows with their +15 / +30 /
  +60 buttons, and its focus-missing note only where it explains a limit row.
- **Colours.** A palette chosen with the dataviz skill, checked in the light and dark themes. Every
  colour is repeated by the legend, the bar's label and the app list, so colour never carries
  meaning alone.

### Docs, checklist, changelog

- `CHANGELOG.md` `[Unreleased]`: Added (the Activity view, hours recorded per day) and Changed (the
  report's place and the Today card's lists).
- `README.md`'s feature description, `docs/FOREGROUND-TRACKING.md`'s pointers to the report, and
  `docs/SECURITY.md`'s endpoint row (the new parameters).
- `docs/WINDOWS-TESTING.md`: a new §H15 with items for what reaches the PC. Hours appear for today
  after the update. Every used app is listed, limited or not. A day the PC was off is hatched.
  Stepping back a week and a month works. The per-limit rows still work. The checklist's size
  citations move with it (`tests/doc_claims.rs`).

## Left to the builder

- The exact palette, spacing and wording beyond what is above, in all three languages.
- How the client caches periods it has already loaded.
- How `build_report` is reshaped around a date range. The child's own week (`recent_totals`,
  served at `/status`) is a separate function and stays as it is.
- Test names and structure, as long as every new bound is tested on both sides and each new test
  is shown to fail when what it guards is undone.
