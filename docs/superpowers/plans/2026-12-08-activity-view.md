# Activity View Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the dashboard's "Screen time" card with an Activity card that shows every app the
child used, by on-screen time, for a calendar Day, Week or Month, today included, with hours for
days recorded from now on.

**Architecture:**
- The PC records one more thing: minutes per hour, in the existing daily rollup row.
- `GET /api/screentime` answers for a calendar period (`period`, `date`). It adds today's row,
  built from the live tally by the same `rollup_row` that writes completed days.
- The dashboard's Alpine component draws the period from that one answer.

**Tech Stack:** Rust (axum, chrono, serde), Alpine.js (CSP build), Tailwind v4 + daisyUI 5,
`node:test`.

**Spec:** `docs/superpowers/specs/2026-12-08-activity-view-design.md`

## Global Constraints

Periods and recording:
- Week = Monday to Sunday. Month = the calendar month. Day = one date. A `date` after today is read
  as today.
- Hours: rollup key `"hours"`, exactly 24 numbers, minutes per hour rounded to the nearest
  (`(secs + 30) / 60`). An absent key means not recorded. Counted from the same `delta` as
  `total_secs`.

Caps and thresholds:
- `focus_totals` cap: `crate::foreground::MAX_APPS` (200). `page_totals` cap: `TOP_OVER_WINDOW`
  (25).
- New-app notice: `MAX_BASELINE_APPS` (2,000), `TOP_FIRST_SEEN` (8).
- Chart: 4 coloured top apps plus one neutral "Other". The app list shows 10 rows until "Show all".
- "Apps not recorded" threshold: 5 minutes of screen time (`FOCUS_EVIDENCE_SECS` is 300 s).

Dashboard rules:
- Every new dashboard string exists in `UI.en`, `UI.nl` and `UI.tr`.
- No template literals or complex expressions in HTML attributes (Alpine CSP build).
- No `<template>` inside `<svg>`. Bars are HTML.
- Colour never carries meaning alone: a legend, a label and a list repeat it.

PC-side rule:
- On-screen time stays report-only: nothing in `RulesEnforcer::decide` reads `foreground_secs` or
  the hours.

Docs:
- rustfmt's 100-column lines. In a public item's doc comment, name private items in plain
  backticks, not intra-doc links (the doc gate expects exactly 38 warnings).

Working rules:
- Insert new items above the target's `///` doc block, never between the doc and its `fn`.
- Undo a mutation probe from a `cp` backup, never with `git checkout`.
- No `| tail` on a gate command, so its exit status shows.
- No git writes while building. One commit at the end, after the owner approves it. No
  Co-Authored-By trailer.

## Review Focus

1. **Midnight.** A tick just after midnight lands in hour 0 of the new day, never in yesterday's
   hours. Pinned in Task 1 (`the_hours_reset_with_the_day`).
2. **Today paused from the start.** Today shows as unmeasured (hatched), not as a zero day. Pinned
   in Task 2 (`live_row_is_none_for_a_day_paused_from_the_start`) and Task 4
   (`a_paused_today_is_unmeasured_not_zero`).
3. **Calendar edges.**
   - A week crossing the new year, February in a leap year, January's previous month.
   - A date whose period cannot be represented gives 400, not a panic.

   Pinned in Task 3 and Task 6.
4. **On-screen minutes above the day's total.** The segments still fit the bar. Pinned in Task 7
   (`on-screen time above the day's total is scaled to fit`).
5. **A chosen app not used in the period shown.** It reads as "not used", with zero bars on
   measured days and gaps on unmeasured ones. Pinned in Task 7 (`choosing an app shows that app
   alone, day by day`).

---

### Task 1: Record minutes per hour on the PC

**Files:**
- Modify: `src/rules.rs` (`Usage` ~L441–520, `read_on` ~L860, `Tick` ~L1068, `snapshot` ~L1326,
  `decide` ~L1497, `rollup_row` ~L1957, the production `Tick` ~L2298 and its clock reading
  ~L2133–2142, the four test `Tick` helpers)
- Test: `src/rules.rs` tests module

**Interfaces:**
- Produces:
  - `pub hour_secs: [u64; 24]` on `Usage` (`#[serde(default)]`) and on `PreRollover`.
  - `pub(crate) fn count_hour(&mut self, hour: u32, delta_secs: u64)` on `Usage`. It ignores
    `hour >= 24`.
  - `pub hour: u32` on `Tick`.
  - `rollup_row` writes `"hours": [u64; 24]`.

- [ ] **Step 1: Write the failing tests**
  - `count_hour_adds_to_its_hour_and_ignores_an_hour_past_23`:
    - after `count_hour(23, 30)`, `hour_secs[23] == 30`;
    - `count_hour(24, 30)` neither panics nor changes the sum (still 30).
  - `the_hours_reset_with_the_day`: a tally for day D with `hour_secs[5] = 60`, then
    `accrue(D + 1, 30, ..)` and `count_hour(0, 30)`, gives `hour_secs[5] == 0` and
    `hour_secs[0] == 30`.
  - `a_tally_written_before_hours_existed_still_parses`:
    `{"day":"2026-12-01","total_secs":120,"per_app_secs":{}}` parses with
    `hour_secs == [0; 24]` and `total_secs == 120`.
  - `rollup_row_writes_minutes_per_hour_rounded_to_the_nearest`: from `hour_secs[9] = 89`,
    `[10] = 90`, `[11] = 29`, `[12] = 30`, the row's `hours` has length 24 with `[9] == 1`,
    `[10] == 2`, `[11] == 0`, `[12] == 1`.
  - `decide_counts_an_active_tick_into_its_hour`:
    - an active 30 s tick with `hour: 14` gives `usage.hour_secs[14] == 30`, and the sum of hours
      equals `total_secs`;
    - an inactive tick adds nothing.
  - `a_rollover_row_carries_the_ended_days_hours`: the row written at rollover has the previous
    day's `hours`.

- [ ] **Step 2: Run them and see them fail**
  Run: `cargo test --lib rules::tests::` (compile errors expected).

- [ ] **Step 3: Implement**
  - Add the fields and `count_hour`, and call `self.usage.count_hour(t.hour, delta)` right after
    the `accrue` call in `decide`.
  - `snapshot` clones `hour_secs`.
  - `rollup_row` inserts `"hours"`.
  - In `run_rules_enforcer`, take one reading `let at = crate::clock::now();` before
    `accounting_day`. Pass `at.date_naive()` to it, set `hour: at.hour()`, and reuse that `at` for
    `rules_in_force`/`budgets_ahead`, removing the second `clock::now()` in the guard block.
  - The test `Tick` helpers set `hour: 12`.
  - Move the misplaced doc block ("This tally as it reads on `today` …", now above
    `count_running`) to above `fn read_on`.

- [ ] **Step 4: Run them and see them pass**
  Run: `cargo test --lib rules::` (all pass).

### Task 2: Today's row from the live tally

**Files:**
- Modify: `src/rules.rs`
- Test: `src/rules.rs` tests module

**Interfaces:**
- Consumes: `rollup_row`, `PreRollover` (Task 1).
- Produces:
  - `fn pre_rollover(&self) -> PreRollover` on `Usage`. `RulesEnforcer::snapshot` becomes
    `self.usage.pre_rollover()`.
  - `pub fn live_row(usage: &Usage, today: NaiveDate, budget: Option<u32>) -> Option<Value>`.
    `None` when `usage.day != Some(today)` or `usage.unmeasured`. Otherwise
    `Some(rollup_row(&usage.pre_rollover(), today, budget))`.
  - `pub fn load_live_row(today: NaiveDate, budget: Option<u32>) -> Option<Value>` reads
    `usage_state_path()` through `load_or_default`. It does **not** use `load_for_today`, which
    stamps an older tally as today's.

- [ ] **Step 1: Write the failing tests**
  - `live_row_is_todays_tally_in_the_rollup_shape`:
    - input: `day = today`, `total_secs = 3600`, `foreground_secs {"roblox.exe": 1200}`,
      `hour_secs[15] = 3600`, budget `Some(90)`;
    - expected: `date == today`, `minutes_used == 60`, `focused["roblox.exe"] == 20`,
      `hours[15] == 60`, `budget == 90`.
  - `live_row_is_none_for_a_tally_from_another_day`: `day = today - 1` gives `None`, and the same
    tally with `day = today` gives `Some`.
  - `live_row_is_none_for_a_day_paused_from_the_start`: `unmeasured = true` gives `None`.

- [ ] **Step 2: Run them and see them fail.** `cargo test --lib rules::tests::live_row`
- [ ] **Step 3: Implement the three functions and switch `snapshot` to `pre_rollover`.**
- [ ] **Step 4: Run `cargo test --lib rules::` and see it pass.**

### Task 3: Calendar periods

**Files:**
- Modify: `src/screentime.rs`
- Test: `src/screentime.rs` tests module

**Interfaces:**
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeriodKind { Day, Week, Month }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    pub kind: PeriodKind,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub prev_from: NaiveDate,
    pub prev_to: NaiveDate,
}

impl Period {
    /// The calendar period of `kind` holding `date`, a date after `today` read as today.
    /// `None` only where chrono cannot represent the period or the one before it.
    pub fn containing(kind: PeriodKind, date: NaiveDate, today: NaiveDate) -> Option<Self>;
}
```

- [ ] **Step 1: Write the failing tests** (today `2026-12-08` unless stated)
  - `a_week_runs_monday_to_sunday`: Week, `2026-12-02` gives from `2026-11-30`, to `2026-12-06`,
    prev `2026-11-23..=2026-11-29`.
  - `a_monday_and_a_sunday_belong_to_their_own_week`: `2026-11-30` and `2026-12-06` both give
    from `2026-11-30`.
  - `a_week_crosses_the_new_year`: `2027-01-01` with today `2027-01-05` gives
    `2026-12-28..=2027-01-03`.
  - `a_month_is_the_calendar_month_with_the_one_before_it`:
    - `2026-12-15` gives `12-01..=12-31`, prev `11-01..=11-30`;
    - `2027-01-10` (today `2027-01-20`) gives prev `2026-12-01..=2026-12-31`.
  - `february_has_its_own_length`:
    - `2028-02-10` gives to `2028-02-29`;
    - `2027-02-10` gives to `2027-02-28`;
    - March 2028's prev is `2028-02-01..=2028-02-29`.

    Use a `today` after each date.
  - `a_day_is_itself_with_the_day_before`.
  - `a_date_after_today_is_read_as_today`: Week, `2027-03-01` gives the week holding
    `2026-12-08`.
  - `the_ends_of_the_calendar_answer_none_rather_than_panic`:
    - Month at `NaiveDate::MAX` (today MAX) gives `None`;
    - Day at `NaiveDate::MIN` (today MIN) gives `None`.

- [ ] **Step 2: Run `cargo test --lib screentime::tests::` and see it fail.**
- [ ] **Step 3: Implement `Period::containing`.** Use checked chrono arithmetic only:
  `checked_sub_days` and `checked_add_days`, `with_day(1)`, and the next month's first day minus
  one.
- [ ] **Step 4: Run it again and see it pass.**

### Task 4: The report for a period, today included

**Files:**
- Modify: `src/screentime.rs` (`DayRow`, `Report`, `ParsedRow`, `parse_row`, `totals_across`,
  `build_report`)
- Modify: `src/rules.rs` tests that call `build_report` (~L4255, ~L4384, ~L4407)
- Test: `src/screentime.rs` tests module

**Interfaces:**
- Consumes: `Period` (Task 3). The live row's shape is `rollup_row`'s (Tasks 1–2).
- Produces:
  - `pub fn build_report(rows: &[Value], live: Option<&Value>, today: NaiveDate, period: &Period) -> Report`
  - `Report`:
    - adds `period: PeriodKind`, `from`, `to`, `prev_from`, `prev_to` (`String`, `YYYY-MM-DD`),
      `includes_today: bool` and `prev_daily_avg_mins: Option<u64>`;
    - removes `prev_total_mins`;
    - `daily_avg_mins` is now the mean over measured days **before today** in the period;
    - `change_pct` compares the two averages, with the same `None`/`Some(0)` rules as today's
      code.
  - `DayRow` adds `hours: Option<Vec<u64>>` and `today: bool`.
  - `ParsedRow` adds `hours: Option<Vec<u64>>`. It is `Some` only for an array of exactly 24
    numbers.
  - `ParsedRow::detail` ranks `knows_hours` first.
  - `totals_across` takes `cap: usize`. `focus_totals` passes `crate::foreground::MAX_APPS`; the
    others pass `TOP_OVER_WINDOW`.
  - Which days are listed:
    - one `DayRow` per date in `from..=min(to, today)`;
    - when `from <= today <= to`, the live row (if it parses and its date is `today`) is today's
      row, with `today: true`;
    - a stored row dated today or later is still ignored.

- [ ] **Step 1: Move the existing tests onto the new signature.**
  - Add a test helper `fn last_days(today: NaiveDate, n: i64) -> Period`: kind `Day`, from
    `today - n`, to `today - 1`, and the previous period the same length immediately before.
    Every old window test then keeps its meaning, calling
    `build_report(&rows, None, today, &last_days(today, n))`.
  - Rewrite the `change_pct` tests for averages.
  - Delete the 365-day clamp test (there is no `days` any more).
- [ ] **Step 2: Write the failing new tests**
  - `todays_live_row_ends_a_period_that_includes_today`:
    - input: a stored `2026-12-07` (120), a live `2026-12-08` (10), Week, today `2026-12-08`;
    - expected: `days.len() == 2`, the last row has `today == true` and `minutes_used == 10`,
      and `total_mins == 130`.
  - `a_period_before_today_ignores_the_live_row`: last week plus a live row gives no row dated
    today and `includes_today == false`.
  - `the_average_counts_completed_days_only`: the first case gives `daily_avg_mins == Some(120)`.
  - `the_change_compares_daily_averages_not_totals`:
    - input: the previous week has 7 measured days of 60; this week has 2 completed days of 90 and
      today;
    - expected: `prev_daily_avg_mins == Some(60)`, `change_pct == Some(50)`.
  - `days_after_today_are_not_listed`: Week with today Wednesday `2026-12-09` gives 3 rows.
  - `a_paused_today_is_unmeasured_not_zero`: `live = None` and the period holds today, so today's
    row has `measured == false` and `minutes_used == None`.
  - `hours_are_read_only_when_there_are_exactly_24`:
    - 24 numbers give `Some`;
    - 23, 25, absent, or one string entry give `None`.
  - `a_row_that_knows_hours_wins_over_one_that_does_not`: on the same date, a row with groups and
    focus but no hours loses to a sparser row with hours.
  - `every_app_is_listed_up_to_the_cap`:
    - 30 distinct focused apps give `focus_totals.len() == 30`;
    - 201 give 200;
    - 30 page titles give `page_totals.len() == 25`.
- [ ] **Step 3: Run `cargo test --lib screentime::` and see the new tests fail.**
- [ ] **Step 4: Implement.** `window_ending_yesterday` stays for `recent_totals`.
  `build_report`'s window comes from `period`.
- [ ] **Step 5: Run `cargo test --lib` and see it pass.** The `rules.rs` callers use
  `last_days`-style periods or `Period::containing(PeriodKind::Day, ..)`.

### Task 5: The new-app notice follows the period

**Files:**
- Modify: `src/screentime.rs` (`FirstSeen`, `first_seen_in`)
- Test: `src/screentime.rs` tests module

**Interfaces:**
- Produces:
  - `fn first_seen_in(history: &BTreeMap<NaiveDate, ParsedRow>, from: NaiveDate, to: NaiveDate) -> Option<FirstSeen>`
  - `FirstSeen` drops `date`. `apps[].minutes` is the app's on-screen minutes inside the period.
  - `baseline_days` counts the days with evidence before `from`.
  - `build_report` passes the history with today's live row merged in, when the period holds
    today.
- Rules:
  - `None` when no day before `from` has evidence, or no day in `from..=to` has evidence.
  - Overflow is reported as now: more than 2,000 baseline names gives `baseline_overflow: true`,
    with `apps` empty.

- [ ] **Step 1: Move the existing `first_seen` tests onto the new signature.**
- [ ] **Step 2: Write the failing tests**
  - `an_app_first_used_inside_the_period_is_new`:
    - input: baseline days `11-20..=11-29` with `chrome.exe`; `fortnite.exe` on `12-02` (40) and
      `12-03` (20);
    - expected: Week `11-30..=12-06` gives `apps == [fortnite.exe 60]`, `count == 1` and
      `baseline_days == 10`.
  - `an_app_used_before_the_period_is_not_new`: `chrome.exe` in the period is not listed.
  - `today_counts_toward_what_is_new`: a live row with `newgame.exe` lists it for this week.
  - `stepping_back_moves_the_baseline`: the same history for the week `11-23..=11-29` does not
    list `fortnite.exe`.
  - `no_evidence_before_or_inside_the_period_answers_none`: two cases, each giving `None`.
  - `two_thousand_names_are_compared_and_one_more_stops_the_check`: 2,000 baseline names gives
    `baseline_overflow == false`; 2,001 gives `true`.
- [ ] **Step 3: Run them and see them fail. Step 4: implement. Step 5: run `cargo test --lib` and
  see it pass.**

### Task 6: The API answers for a period

**Files:**
- Modify: `src/api.rs` (`ScreentimeQuery`, `screentime`, `usage_today`)
- Modify: `tests/api.rs`, replacing `screentime_requires_auth_and_defaults_to_thirty_days` and
  `screentime_days_is_clamped`
- Create: `tests/screentime_period.rs`, its own binary so it owns its data folder
- Modify: `docs/SECURITY.md` (the endpoint row ~L34, and ~L466 and ~L823 where they describe the
  window)

**Interfaces:**
- Consumes: `Period::containing`, `build_report` (Tasks 3–5), and `rules::load_live_row`
  (Task 2).
- Produces:
  - `GET /api/screentime?period=day|week|month&date=YYYY-MM-DD`. Both are optional; the default is
    `week` and today.
  - An unparseable value gives 400 (the `Query` extractor). `Period::containing` returning `None`
    gives 400.
  - `ScreentimeQuery { period: Option<PeriodKind>, date: Option<NaiveDate> }`.
  - A private `fn rules_for_today(cfg: &Config, probe_status: &<state.probe_status's type>, at, today) -> (Rules, Adjustments)`,
    used by both `usage_today` and `screentime`, so they read the same rules, extra time and gate
    ceiling.
  - Today's budget for the live row: `Some(rules.effective_budget_mins(today, adj))`, as the
    enforcer records it.

- [ ] **Step 1: Write the failing tests**
  - `tests/api.rs::screentime_requires_auth_and_defaults_to_this_week`:
    - unauthenticated gives 401;
    - authenticated gives `period == "week"`, `from` is a Monday, `to == from + 6` and
      `includes_today == true`.
  - `tests/api.rs::screentime_answers_for_the_month_holding_a_date`: `?period=month&date=2026-02-10`
    gives `from == "2026-02-01"`, `to == "2026-02-28"`, `includes_today == false` and 28 days.
  - `tests/api.rs::screentime_refuses_what_it_cannot_answer`: `?period=year`,
    `?date=2026-13-01` and `?period=month&date={NaiveDate::MAX}` each give 400.
  - `tests/screentime_period.rs::todays_live_tally_ends_this_week`:
    - setup: write today's tally to `data_paths().dir.join("usage_state.json")`, with
      `total_secs 1800`, `foreground_secs {"roblox.exe":1200}` and `hour_secs[10] 1800`;
    - expected: `days.last()` has `today == true`, `minutes_used == 30`,
      `focused[0] == {roblox.exe, 20}` and `hours[10] == 30`.
- [ ] **Step 2: Run `cargo test --test api screentime` and
  `cargo test --test screentime_period` and see them fail.**
- [ ] **Step 3: Implement the handler and `rules_for_today`, and update `docs/SECURITY.md`'s
  rows.** The row says "any day, week or month still held".
- [ ] **Step 4: Run them again and see them pass.**

### Task 7: The Activity logic in the dashboard script

**Files:**
- Modify: `assets/app.js` (state ~L1290–1300, `emptyScreentime` ~L1094, `loadScreentime`
  ~L3531, the poll ~L1360, the `st*` / timeline / first-seen methods ~L3240–3900 and
  ~L4110–4260, and the `UI.en`/`UI.nl`/`UI.tr` tables)
- Modify: `web/src/app.css` (the classes the methods return)
- Test: `web/test/app.test.js`

**Interfaces:**
- Consumes: the Report JSON (Tasks 4–6).
- Produces the component members the page binds:
  - **State.**
    - `actPeriod`: `"day"|"week"|"month"`, read from `localStorage` key `nw-activity` the guarded
      way `readLang` does, default `"day"`.
    - `actDate`: `null` means today.
    - `actApp`: `null` or a name.
    - `actShowAll`: `false`.
  - **Navigation.**
    - `loadScreentime()` requests `/api/screentime?period=<p>`, with `&date=<d>` only when
      `actDate` is set.
    - `setActPeriod(p)`.
    - `actStep(dir)`: `-1` goes to `prev_from`; `+1` goes to the day after `to`, and does nothing
      while `includes_today`.
    - `actGoToday()`.
    - `actOpenDay(date)`.
    - `toggleActApp(name)`.
  - **Chart.**
    - `get actTopApps()`: up to 4 names from `focus_totals`.
    - `actSegments(d)`: `[{name, pct, cls}]`, top apps then `Other`. If the top apps' minutes
      exceed `minutes_used`, they are scaled to it. With `actApp` set, only that app.
    - `actBarPct(d)`.
    - `actBudgetPct(d)`: `null` without a budget above 0.
    - `actBarClass(d)`: `st-nodata` when unmeasured; `act-nofocus` when measured, at least 5
      minutes, and `focused` is empty.
    - `actBarLabel(d)`.
    - `get actLegend()`: built from `actSegments`' classes.
    - `get actHours()`: 24 `{h, minutes, pct}`, or `null` when the day has no `hours`.
  - **Lists and labels.**
    - `get actApps()`: `focus_totals`, the first 10 unless `actShowAll`, each with `pct` of the
      heaviest.
    - `actAppDays()`: `[{date, minutes}]` for `actApp`; `0` on a measured day with focus data,
      `null` otherwise.
    - `actOpenTime(name)`: from `app_totals`, or `null`.
    - `actSeeAppWeek()`: in Day, switches to Week for the same date and keeps `actApp`.
    - `actEmptyNote()`: "Nothing was recorded in this period" when no day is measured (a period
      before the history starts). Otherwise `""`.
    - `actTitle()`, using `Intl.DateTimeFormat` in the chosen language.
    - `actTotalLabel()`, `actAvgLabel()`, `actChangeLabel()`.
  - **First-seen.** The heading and its quiet and stopped notes say "this day", "this week" or
    "this month".
  - **Poll.** The existing 60 s poll also calls `loadScreentime()` while
    `screentime.includes_today`.
  - **Retire, with their tests.**
    - The old card's methods: `stDays`, `stPinned`, `setStDays`, `toggleStDay`, `stDayFor`,
      `stRows`, `stHeading`, `stDayHas`, `stRecentDayWith`, `stTotalsHeading`, `stBarPct`,
      `stBarStyle`, `stBarKey`, `stChangeLabel`.
    - Today's timeline: `dayTimeline`, `todayTimeline`, `spanStyle`, `spanClass`, `spanLabel`,
      `dayTicks`, `timelineKey`, `tickStyle`.
    - The Today card's lists: `hasFocused`, `hasPages`, `focusMissing`.

    Keep `stEnforcementStale`, `stHistoryLabel`, `stDayLabel`, `fmtDuration` and `appLabel`.

- [ ] **Step 1: Write the failing tests** (`node:test`, `loadApp`/`withState`)
  - `the activity request names the period and the date`: with a fetch stub, the URLs are
    `/api/screentime?period=day`, then `?period=week` after `setActPeriod("week")`, then
    `?period=week&date=2026-11-23` after `actStep(-1)` with `prev_from` `2026-11-23`.
  - `stepping forward stops at the period that holds today`.
  - `the chosen tab is remembered, and an unknown stored value falls back to day`.
  - `a bar is split into the top apps and the rest`:
    - input: the day `minutes_used` 100, focused roblox 50, chrome 30, discord 5, minecraft 5,
      notepad 5, with those four on top for the period;
    - expected: segments roblox, chrome, discord, minecraft and Other 10, in that order.
  - `on-screen time above the day's total is scaled to fit`: total 60 with top apps 80 and 40
    gives top segments in a 2:1 ratio summing to the bar, and Other 0.
  - `a day with no on-screen figures is one neutral bar, labelled so`: `minutes_used` 30 and
    `focused` `[]` give `act-nofocus`; the label says the apps were not recorded.
  - `an unmeasured day is hatched, never a zero`.
  - `the limit line sits at the budget's height, and only when there is one`:
    - budget 60 with the period's peak 120 gives 50;
    - budget 0 or `null` gives `null`.
  - `choosing an app shows that app alone, day by day`:
    - a measured day without it gives 0;
    - an unmeasured day gives `null`;
    - an app absent from the whole period gives all 0 or `null`, and the label says not used in
      this period.
  - `hours are null for a day recorded before hours existed`.
  - `the app list shows ten until asked for all`.
  - `the change line says less, more or the same, and nothing without a baseline`.
  - `a limited app shows the time that counted toward its limit`.
  - `from one day, an app's week is one step away`: `actSeeAppWeek()` sets `actPeriod` to week
    and keeps `actDate` and `actApp`.
  - `a period with nothing measured says so, and a measured one says nothing`.
- [ ] **Step 2: Run `cd web && npm test` and see the new tests fail.**
- [ ] **Step 3: Implement. Add every new string to `UI.en`, `UI.nl` and `UI.tr`.**
  - Pick the four segment colours with the `dataviz` skill.
  - Define `.act-c1`…`.act-c4`, `.act-other`, `.act-nofocus` and `.act-limit` in
    `web/src/app.css`.
  - Extend `contrast.test.js`'s surfaces if the colours sit on text or need contrast against the
    base in both themes.
- [ ] **Step 4: Run `cd web && npm test` and see every test pass,** the i18n shape guard included.

### Task 8: The Activity card in the page

**Files:**
- Modify: `assets/index.html`
  - Insert the Activity card directly after the Today card's closing `</section>` (~L765,
    before the Limits card).
  - Delete the Screen-time card (~L1380–1752).
  - Delete from the Today card the focus-missing note and the "In front today" and "In the
    browser today" blocks (~L680–725).
- Modify: `src/web.rs`. Retarget
  `the_chart_key_is_rendered_from_the_bar_classes_not_written_into_the_markup` (~L1524) to
  `actLegend`/`actBarClass`. Any test naming the removed bindings moves to the new ones.
- Generated: `assets/app.css` (`cd web && npm run build`)

**Interfaces:**
- Consumes: Task 7's members only. The page computes nothing itself.

**What the markup contains:**
- **Controls.** Three tab buttons with `aria-pressed`. Previous and next arrows, the title, and a
  "Today" button shown when `actDate` is set.
- **Kept from the old card.** The download link and the enforcement alert.
- **Headline.** Total, average and change.
- **First-seen panels.** As today, with the new wording.
- **Week and Month chart.** One `<button>` per day holding the segment `div`s, the dashed limit
  line, and an over-limit marker. Choosing one calls `actOpenDay`.
- **Day chart.** 24 hour bars with `role="img"`, plus a visually hidden list of the hours.
- **Legend.** Rendered from `actLegend`.
- **App list.** Bars, "Show all", and a selected-app panel with `actAppDays` and `actOpenTime`.
- **Below the list.** "In the browser" (with the game-portal badge, which
  `every_page_title_list_carries_the_game_portal_label` keeps), the newest-first day list whose
  dates call `actOpenDay`, and "History from".

- [ ] **Step 1: Edit `src/web.rs`'s key test so it fails against the old page.**
- [ ] **Step 2: Write the markup and run `cd web && npm run build`.**
- [ ] **Step 3: Run `cargo test --lib web::` and `cd web && npm test`.**
  Expected: all pass, including:
  - `no_alpine_template_inside_svg`;
  - `every_served_page_nests_its_tags`;
  - `every_form_control_can_be_named_by_a_screen_reader`;
  - `every_class_in_the_markup_has_a_rule_in_the_shipped_css`.

### Task 9: See it working in a browser

- [ ] **Step 1: Start a scratch server.**
  - Use an optimised build with debug assertions on, so `NESTWATCH_DATA_DIR` is honoured, and
    point it at a scratch data folder.
  - Seed `screentime.jsonl` with about 70 days:
    - varied `focused` apps (more than 10 in some weeks);
    - some days over budget;
    - a gap of unmeasured days;
    - `hours` on the last 10 days only.
  - Seed `usage_state.json` for today with `hour_secs`.
- [ ] **Step 2: Drive it with Playwright** at 1280 px and 390 px wide, in the light and dark
  themes. Check:
  - Day, Week and Month, the arrows, and the Today button;
  - choosing a bar opens that day;
  - choosing an app redraws the chart;
  - "Show all";
  - the over-limit marker and the limit line;
  - the "hours not recorded" line;
  - Dutch and Turkish.
- [ ] **Step 3: Confirm the console is clean and screenshot each state.** Fix what the browser
  shows, then rerun Task 7's and Task 8's checks.

### Task 10: Docs and the Windows checklist

**Files:** `CHANGELOG.md`, `README.md`, `docs/FOREGROUND-TRACKING.md` (~L30, ~L135),
`docs/WINDOWS-TESTING.md`, `tests/doc_claims.rs` (only if a citation's wording moves), and the spec
(status: built).

- [ ] **Step 1: `CHANGELOG.md` `[Unreleased]`.** Under Added: the Activity view, and hours
  recorded per day. Under Changed: the report's place, the Today card's lists, and
  `/api/screentime` taking `period`/`date` in place of `days`.
- [ ] **Step 2: Update the README's description of the report and FOREGROUND-TRACKING's
  pointers.** Then grep the repo for `7 / 30 / 90`, `?days=` and "Most time in front", and fix
  every hit.
- [ ] **Step 3: Add `docs/WINDOWS-TESTING.md` §H15, "What he does on the PC, by day, week and
  month (new in the next release)", before `## Troubleshooting`.** It has five items:
  1. Today's hours appear after the update.
  2. An app without a limit is listed.
  3. A day the PC was off is hatched.
  4. Stepping back a week and a month works.
  5. A limited app's +15 still works on the Today card.

  Update every size citation ("83 items across §H1–§H14", "261 boxes", and the release-list
  wording) to the new counts.
- [ ] **Step 4: Run `cargo test --test doc_claims` and see it pass.**

### Task 11: Gates, mutants, review

- [ ] **Step 1: Run each gate on its own, with no pipe:**
  - `cargo fmt --check`;
  - `cargo clippy --all-targets --locked -- -D warnings`, and the same with
    `--target x86_64-pc-windows-gnu`;
  - `cargo test --all-targets --locked`;
  - `cd web && npm test`;
  - the doc build with `--target x86_64-pc-windows-gnu`, expecting 38 warnings and 0 errors;
  - `cargo deny check`.
- [ ] **Step 2: Mutants on the new code.**
  - Run `cargo mutants --in-diff` against the working-tree diff, in a scratch copy with its own
    target dir.
  - Run Stryker on the changed `app.js` ranges.
  - Kill each survivor with a test, or delete the dead code it reveals.
- [ ] **Step 3: Run simplify, then code review, on the whole diff** (every requested feature is
  built by now). Fix what holds up, and rerun Step 1.
- [ ] **Step 4: Ask the owner to approve the commit and push, then watch CI to green.**
