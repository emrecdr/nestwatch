// Both enforcers stamp a heartbeat every 30s; past this many seconds since the last one,
// "enforcement is alive" can no longer be assumed. One shared constant so the "Today" panel
// banner and the screen-time card's staleness warning can never disagree about what counts
// as stale — they used to (150 vs 300), so a gap between them could show "no check-in" in
// one place and "all fine" in the other for the same age.
const ENFORCER_STALE_SECS = 150;

// The provider-probe scheduler stamps its own heartbeat every 60s. Three missed ticks, where the
// enforcers' 150 above is five — the tolerance is the same, the period is not. It must equal
// `probe::SCHEDULER_STALE_SECS`, which `doctor.rs` also reads: past it the server lifts every gate
// this PC checks, and this line says so, so a mismatch would report a lift that has not happened
// or hide one that has. `web.rs` pins the two together.
const PROBE_STALE_SECS = 180;

// The longest message a parent may put on the child's screen. Named here rather than written into
// `messageLeft` because the same number is also a `maxlength` in the markup and `MAX_MESSAGE_CHARS`
// on the server, and three copies of a bound is two too many to keep in step by hand — `web.rs`
// ties all three together, which is the only reason this one is allowed to be a literal at all.
const MAX_MESSAGE_CHARS = 500;

// Below this many minutes left, the remaining-time indicators turn amber. Matches the first
// warning the child gets on their own desktop, so the parent's dashboard and the child's screen
// change colour at the same moment rather than at two numbers nobody chose together.
const BUDGET_LOW_MINS = 15;

// --- Theme -------------------------------------------------------------------------------------
//
// Three states, not two, and "auto" is the default: the stylesheet ships `light` on `:root` and
// `dim` under `prefers-color-scheme: dark`, so with no attribute set the page already follows the
// device. This adds the override for the case the device setting gets wrong — a parent checking at
// eleven at night on a phone that is still in light mode, or the reverse.
//
// Applied at the top of this file rather than from an inline `<script>` in the head, which is the
// usual anti-flash trick: `script-src` does not admit `'unsafe-inline'` and
// `no_inline_script_on_any_served_page` keeps it that way. This file is deferred, so it runs before
// Alpine reveals the body, which is early enough.
const THEME_KEY = "nw-theme";

function readTheme() {
  // `try` because storage can be absent (the test harness) or blocked (private modes, some
  // enterprise policies), and a dashboard that fails to load over a theme preference would be a
  // poor trade.
  try {
    const t = localStorage.getItem(THEME_KEY);
    return t === "light" || t === "dark" ? t : "auto";
  } catch {
    return "auto";
  }
}

function applyTheme(theme) {
  if (typeof document === "undefined") return; // evaluated by the tests, where there is no document
  const root = document.documentElement;
  // Removing the attribute is what hands control back to `prefers-color-scheme`. Setting it to
  // anything — including "auto" — would pin a theme, which is the bug this replaces.
  if (theme === "auto") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", theme === "dark" ? "dim" : "light");
}

applyTheme(readTheme());

// --- The dashboard's own language -------------------------------------------------------------
//
// **Client-side, unlike the child's language, and the split is the design rather than an
// inconsistency.** `config.language` is a property of the INSTALL: one child, one machine, and its
// doc explains why the parent sets it rather than the browser. A console language is a property of
// the READER — two parents on two phones can reasonably want different ones, and neither choice
// should change a word of what the child is told. Storing this server-side would have coupled them.
//
// So it lives beside the theme, in localStorage, read the same guarded way and for the same
// reasons: storage can be absent (the test harness) or blocked (private modes, enterprise policy),
// and a dashboard that fails to load over a language preference would be a poor trade.
const LANG_KEY = "nw-lang";

/// The tags this build has strings for. English is the fallback and lives in `UI.en`.
const LANGS = ["en", "nl", "tr"];

function readLang() {
  try {
    const l = localStorage.getItem(LANG_KEY);
    return LANGS.indexOf(l) >= 0 ? l : "en";
  } catch {
    return "en";
  }
}

function applyLangAttr(tag) {
  if (typeof document === "undefined") return; // evaluated by the tests, where there is no document
  // Screen readers pick pronunciation from this, so it has to move with the strings.
  document.documentElement.lang = tag;
}

applyLangAttr(readLang());

// --- The Activity card's tab, and its calendar -----------------------------------------------
//
// The last tab chosen — Day, Week or Month — is remembered on this device, read the same guarded
// way as the language and for the same reasons. The first visit opens on Day, which is today.
const ACT_KEY = "nw-activity";
const ACT_PERIODS = ["day", "week", "month"];

function readActPeriod() {
  try {
    const p = localStorage.getItem(ACT_KEY);
    return ACT_PERIODS.includes(p) ? p : "day";
  } catch {
    return "day";
  }
}

// How many apps get a colour of their own in the chart; the rest are "Other". Four, because the
// palette's next steps stop being told apart reliably by a colour-blind reader.
const ACT_TOP_APPS = 4;
// Apps listed before "Show all".
const ACT_LIST_ROWS = 10;
// The server's `FOCUS_EVIDENCE_SECS`, in minutes: below this a day without app figures may simply
// not have been reported on yet.
const ACT_FOCUS_EVIDENCE_MINS = 5;

// A `YYYY-MM-DD` date as midnight UTC. UTC on purpose: these are calendar days the server named,
// and reading them in this device's zone moves some of them to the day before.
function actUtcDate(iso) {
  const [y, m, d] = String(iso).split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d));
}

// The calendar day after `iso`, across month and year ends and leap days.
function actNextDay(iso) {
  const d = actUtcDate(iso);
  d.setUTCDate(d.getUTCDate() + 1);
  return d.toISOString().slice(0, 10);
}

// --- Dashboard strings ------------------------------------------------------------------------
//
// English is the table rather than the markup, which is the opposite of `ask.js` and deliberate.
// That page swaps `data-i18n` text once on load; this one is an Alpine component whose `x-for`
// blocks re-render, so a one-shot DOM swap would be wiped the next time a list changed. Reading
// through `t()` makes every string reactive: setting `lang` re-renders the page, lists included.
//
// `t()` falls back to English per key, so a table that is missing one shows English there rather
// than a blank element or the raw key. `web/test/app.test.js` holds every table to `en`'s shape,
// so that fallback is a safety net and never the plan.
//
// # Two translation decisions that look like mistakes
//
// **`curfew` is "Bedtijd" / "Yatma vakti" — the same word the CHILD is told, where English keeps
// two.** In English this card says "Curfew" while the child hears "Bedtime", and that split is
// deliberate: `curfew::bedtime_shutdown_message` argues at length that "curfew" is the parent's
// word for the setting and the wrong one to put in front of a child. The split does not survive
// translation, and forcing it would make both languages worse — Dutch `avondklok` and Turkish
// `sokağa çıkma yasağı` both mean a *civil* curfew, which is the wrong register for a family and,
// in Dutch, freighted besides. One clear word for the parent beats a distinction the language does
// not draw. Verified against the Rust strings: the dashboard and the child's notices use the same
// term in both languages, so nothing a parent reads here contradicts what their child was told.
//
// **Eight Dutch entries are identical to their English source** (`live`, `app`, `routines`, `min`,
// `code`, `detail`, `releases`, and `nestwatchDoctor`). Seven are ordinary Dutch words or accepted
// borrowings; the eighth is a shell command and must never be translated. They are not untranslated
// leftovers, and the guard that would catch real ones — every table answering every key — cannot
// tell the two apart, so this note is the only thing that does.
//
// Stryker disable all: this table is data, and the guards that check it read this file as text —
// which a mutation run rewrites, so it skips them (`READS_SOURCE` in `web/test/harness.js`). Left
// mutated, every string here would survive and fail any change that touches one.
const UI = {
  en: {
    signInToContinue: "Sign in to continue",
    password: "Password",
    skipToDashboard: "Skip to dashboard",
    noLimitSetToday: "No limit set today",
    todaySUsageUnavailable: "Today's usage unavailable",
    enforcementMayBeStopped: "enforcement may be stopped",
    saySomething: "Say something to him",
    saySomethingHint: "Appears on his screen straight away, in your words. It sits over whatever he is doing and clears itself after about half a minute, so it is a nudge rather than a note he will find later.",
    saySomethingPlaceholder: "Dinner in ten minutes.",
    send: "Send",
    tMessageShown: "Shown on his screen",
    tMessageNotShown: "Not shown — nobody is signed in at that PC right now",
    tCouldNotSendMessage: "Could not send that message",
    tCharactersLeft: "{} characters left",
    lock: "🔒 Lock",
    shutDown: "⏻ Shut down",
    logOut: "Log out",
    refusedToday: "Refused today",
    thingsThisPcTriedThat: "Things this PC tried that Nestwatch declined. The limits held; nothing here needs fixing. Counted since midnight.",
    // The rows of that card. They were built as English literals inside `refusedRows()` while the
    // heading above them went through `t()`, so a Dutch or Turkish parent read a translated title
    // over four English sentences. Two forms per row because the count sits in its own badge and
    // the sentence has to agree with it; see the Turkish table for why that is not universal.
    refusedClockOne: "clock change ignored — screen time and bedtime kept using the trusted time",
    refusedClockMany: "clock changes ignored — screen time and bedtime kept using the trusted time",
    refusedResetOne: "attempt to start the day over refused — today's total stood",
    refusedResetMany: "attempts to start the day over refused — today's total stood",
    refusedShutdownOne: "shutdown cancelled on the PC — re-issued straight away, without a fresh countdown",
    refusedShutdownMany: "shutdowns cancelled on the PC — re-issued straight away, without a fresh countdown",
    refusedCodeOne: "time code refused — it was not an active code, so no time was added",
    refusedCodeMany: "time codes refused — they were not active codes, so no time was added",
    refusedPasswordOne: "wrong password refused on the sign-in page — nobody was let in",
    refusedPasswordMany: "wrong passwords refused on the sign-in page — nobody was let in",
    screen: "Screen",
    live: "Live",
    expand: "⤢ Expand",
    noScreenshotYet: "No screenshot yet",
    runningApps: "Running apps",
    app: "App",
    memory: "Memory",
    actions: "Actions",
    kill: "Kill",
    noProcesses: "No processes",
    curfew: "Curfew",
    whenThePcIsOn: "When the PC is on during a closed window, it shuts down (with a warning countdown).",
    from: "From",
    until: "Until",
    tickingNoDaysMeansThe: "Ticking no days means the window applies every day — clearing them all does not switch it off. Use ✕ to remove a window you no longer want.",
    laterBedtimeTonight: "Later bedtime tonight:",
    addDaySchedule: "+ Add day schedule",
    warningSec: "Warning (sec)",
    paused: "Paused",
    enforcementMayNotBeRunning: "Enforcement may not be running.",
    nestwatchDoctor: "nestwatch doctor",
    todaySFiguresHavenT: "Today's figures haven't loaded yet.",
    limitsAmpRules: "Limits & rules",
    enforcingIsPausedSoNothing: "Enforcing is paused, so nothing is being counted either — this figure stops here until you turn it back on.",
    addBonusTimeToday: "Add bonus time today:",
    moreToday: "More today:",
    extraTodayUntilMidnight: "+{} min today, until midnight",
    takeBackTodaysExtra: "Take back today's extra time for {}",
    perAppUsageToday: "Per-app usage today",
    noFocusFiguresTodayTime: "No focus figures today. Time in front of each app is measured by a helper running in your child's own session — if it is not running, this stays empty even on a busy day. It restarts itself within about half a minute, so if this is still empty later, the helper cannot start at all.",
    noFocusFiguresTodayLimits: "No focus figures today. Group and * limits count web pages using a helper that runs in your child's own session — if it is not running, the pages he visited are missing from them.",
    theTitleEachPageGave: "The title each page gave itself, never its address and never a browsing history. A game portal is labelled when the title names one; a renamed tab or a site not on the list is simply not labelled, so no badge means nothing was recognised — not that nothing was played.",
    appGroupsToday: "App groups today",
    pausedScreenTimeBlockedApps: "Paused — screen-time, blocked apps, and per-app limits are not enforced, and nothing is being recorded while it stays off (curfew still applies).",
    noLimitsAreSetSo: "No limits are set, so nothing is being enforced yet. Set a daily limit below (or turn on Curfew) to start.",
    differentLimitEachDay: "Different limit each day",
    dailyLimitMin0Off: "Daily limit (min, 0 = off)",
    whenTimeSUp: "When time's up",
    lockScreen: "Lock screen",
    shutDown2: "Shut down",
    warnOnly: "Warn only",
    n0NoLimitThatDay: "0 = no limit that day. To block a day entirely, use a full-day curfew window.",
    blockedAppsKilledOnSight: "Blocked apps (killed on sight)",
    addApp: "+ Add app",
    perAppDailyLimits: "Per-app daily limits",
    addLimit: "+ Add limit",
    appGroupsSharedDailyPool: "App groups (shared daily pool)",
    addGroup: "+ Add group",
    alsoCountContaining: "Also count programs and pages containing",
    groupWordsHint: "Separate words with commas. A program whose name contains one of these words, or a page in Chrome, Edge, Firefox or Brave whose title does, shares the group's time. Only the page in front counts. Only programs running under the signed-in Windows account are counted or closed, and a built-in list keeps words away from common Windows programs, but not from all of them: check what the line below lists.",
    runningNowWithWords: "Running now with these words in the name: {}",
    nothingRunningMatches: "Nothing running now has these words in its name.",
    appNamesHint: "A name without a * is one program, capitals aside: Roblox is roblox.exe and nothing else. A * at either end reaches every program under the signed-in Windows account, and every page in Chrome, Edge, Firefox or Brave, whose name, title or address starts with the word (roblox*), ends with it (*roblox) or contains it (*roblox*). The line under each name shows what it reaches now.",
    appNameLabel: "Program file name, or a word with *",
    reachesNow: "Reaches now: {}",
    reachesNothingNow: "Reaches nothing running now.",
    minOnTheWeb: "min on the web",
    routines: "Routines",
    saveTheCurrentScreenTime: "Save the current screen-time settings above as a named preset, then switch with one click (e.g. Homework, Weekend). Applying a routine replaces the live settings.",
    byItself: "by itself",
    runsFrom: "Runs from",
    runningNow: "Running now",
    apply: "Apply",
    delete: "Delete",
    noSavedRoutines: "No saved routines.",
    signedInDevices: "Signed-in devices",
    everyPhoneTabletAndComputer: "Every phone, tablet and computer currently signed in here, plus any app you have paired. Signing one out affects only that device — the others stay signed in. Use this if a device is lost or you no longer want an app connected.",
    thisDevice: "This device",
    signOut: "Sign out",
    noSignedInDevicesTo: "No signed-in devices to show.",
    integrations: "Integrations",
    rewardRules: "Reward rules",
    mostPerDay: "Most per day",
    blankMeansNoMaximum: "blank means no daily maximum",
    rewardTiers: "Reward tiers",
    questionsShort: "Questions",
    questionsOrShort: "questions, or",
    minutesPractisedShort: "Minutes practised",
    minutesPractisedEarns: "minutes practised, earns",
    rewardMinutesShort: "Reward in minutes",
    removeTier: "Remove tier",
    addTier: "Add tier",
    eitherConditionMeetsATier: "Either condition is enough. The highest tier reached decides the reward.",
    remindEveryCheck: "Tell him at every check while he is short of the lowest tier (otherwise once a day)",
    gateWhileShort: "While he is short he has {} min",
    gateAfterRungs: "part-way through, {} min",
    gateOnceMet: "once he has practised, his normal {} min",
    gateOnceMetNoLimit: "once he has practised, his normal day",
    gateOffDay: "Gate off — his day is his normal {} min",
    gateOffDayNoLimit: "Gate off — his day is his normal day",
    gateCapHisDay: "Cap his day until he has practised",
    gateAllowance: "Until then he has",
    gateBarPrefix: "Lift it at",
    gateNoBar: "Set a bar, or this caps his day with nothing that can lift it",
    gateUnchecked: "Only the app on your device can lift this gate — this PC checks nothing. If it stops reporting, he stays at {} min until you switch the app off or add bonus time.",
    appsThatCanAddBonus: "Apps that can add bonus screen time when your child has done something — StudyGo adds minutes after enough practice. The app on your phone or computer does the checking and sends the result here. You choose whether each is on and how many minutes it grants — and, under Check from this PC, whether this PC asks on its own instead.",
    checkFromThisPc: "Check from this PC",
    probeExplained: "Name a program in the Nestwatch folder and this PC runs it as your child on a schedule, with the session your device forwarded, and judges what it reports by the rules above. Leave it blank to keep the checking on your device.",
    probeProgram: "Program in the Nestwatch folder",
    probeEvery: "Check interval in minutes",
    everyPrefix: "every",
    probeFirstCheckAfter: "first check after",
    probeFirstCheckAfterHint: "minutes of screen time used today — 0 asks straight away. Screen time, not the clock: signing out and back in does not restart it.",
    probeNotRunYet: "Not checked yet",
    probeChecksStopped: "This PC has stopped checking — last look {} min ago. Limits still apply; only earning has stopped.",
    probeChecksNotRunning: "This PC is not checking. Limits still apply; only earning has stopped.",
    probeChecksStoppedGated: "This PC has stopped checking — last look {} min ago.",
    probeGateLifted: "Until a check works again the gate is lifted — his normal limits apply, not the {} min.",
    probeCheckedAt: "Checked at {}",
    probeQuestions: "{} questions",
    probeMinutesPractised: "{} min practised",
    probeGranted: "+{} min",
    probeRefused: "Nothing added: {}",
    probeError: "Check failed: {}",
    refusedAlreadyGranted: "already earned today",
    refusedDailyCap: "today's maximum reached",
    refusedBelowBar: "below the bar",
    noSessionYet: "No session from your device yet",
    sessionToday: "Session from your device: today",
    sessionDaysAgo: "Session from your device: {} days ago",
    tProbeEveryBetween5And240: "Check interval must be between 5 and 240 minutes",
    tProbeSettleBetween0And240: "The wait before the first check must be between 0 and 240 minutes",
    tGateAllowanceBetween1And1440: "The allowance before he has practised must be between 1 and 1440 minutes",
    tGateNeedsABar: "Set a bar that lifts the gate — questions, practised minutes, or both",
    tProbeNameInvalid: "The program is a file name in the Nestwatch folder, not a path",
    min: "min",
    pair: "Pair",
    remove: "Remove",
    cancel: "Cancel",
    orTypeThisAddressInto: "Or type this address into the phone’s browser:",
    done: "Done",
    noIntegrationsInstalledYet: "No integrations installed yet.",
    refresh: "Refresh",
    couldnTReachTheService: "Couldn't reach the service, so whether anything is waiting is unknown. This is not the same as no requests — try Refresh, or check that Nestwatch is running.",
    time: "Time",
    minutes: "Minutes",
    approve: "Approve",
    deny: "Deny",
    minutesToGive: "Minutes to give",
    approveAddsPcTime: "Approving adds the minutes to the whole PC, not to one app. To give one app or group more time, use “More today” under it in today's screen time.",
    timeCodes: "Time codes",
    generateAOneTimeCode: "Generate a one-time code worth N minutes and hand it over — it's redeemed on the child's page, even while you're away.",
    childSPage: "Child's page:",
    copyLink: "Copy link",
    code: "Code",
    created: "Created",
    copy: "Copy",
    noActiveCodes: "No active codes.",
    recentAccess: "Recent access",
    loginsAndActionsOnThis: "Logins and actions on this PC, newest first. Watch for a sign-in you don't recognise.",
    event: "Event",
    source: "Source",
    noEventsYet: "No events yet",
    download: "Download",
    enforcementMayNotHaveBeen: "⚠ Enforcement may not have been running — days below can be missing rather than quiet.",
    historyFrom: "History from",
    dayByDayNewestFirst: "Day by day (newest first)",
    date: "Date",
    inTheBrowser: "In the browser",
    usageHistory: "Usage history",
    screenTimeAndEnforcementEvents: "Screen-time and enforcement events, newest first.",
    detail: "Detail",
    trustedClock: "Trusted clock",
    reAnchorTheClock: "Re-anchor the clock",
    theChildSLanguage: "The child's language",
    whichLanguageYourChildS: "Which language your child's own page and their on-screen countdown warnings use. Separate from the dashboard language above, which is yours and is kept on this device.",
    couldnTReadTheCurrent: "Couldn't read the current setting.",
    settingsBackup: "Settings backup",
    yourCurfewLimitsAppRules: "Your curfew, limits, app rules, routines and your child's language, as a file you can keep. It holds no password and nothing about this machine, so restoring it onto a different PC is safe.",
    downloadSettings: "Download settings",
    restoringReplacesYourCurfewLimits: "Restoring replaces your curfew, limits, rules and routines. It never changes your password, the port, or the trusted clock.",
    changePassword: "Change password",
    updateTheControlPasswordWithout: "Update the control password without reinstalling.",
    current: "Current",
    new: "New",
    releases: "releases",
    thisIsTheLatestRelease: "✓ This is the latest release.",
    whatChanged: "what changed",
    this: "this",
    closeApp: "Close app?",
    shutDownThisPc: "Shut down this PC?",
    theMachineWillPowerOff: "The machine will power off in a few seconds.",
    fullscreen: "⛶ Fullscreen",
    close: "✕ Close",
    escOrClickTheBackdrop: "Esc or click the backdrop to close",
  
    tSchedNeedsBothTimes: "A schedule needs both a start and an end time",
    tClockReAnchoredTo: "Clock re-anchored to {}.",
    tCodeCopied: "Code copied",
    tCopyFailedSelectManually: "Copy failed — select it manually",
    tCouldNotApplyRoutine: "Could not apply routine",
    tCouldNotChangePassword: "Could not change password",
    tCouldNotCreatePairingLink: "Could not create a pairing link",
    tCouldNotDeleteRoutine: "Could not delete routine",
    tCouldNotExtendBedtime: "Could not extend bedtime",
    tCouldNotGenerateACode: "Could not generate a code",
    tCouldNotGrantTime: "Could not grant time",
    tCouldNotRemoveIntegration: "Could not remove integration",
    tCouldNotSaveCurfew: "Could not save curfew",
    tCouldNotSaveIntegration: "Could not save integration",
    tCouldNotSaveRoutine: "Could not save routine",
    tCouldNotSaveRules: "Could not save rules",
    tCouldNotSignDeviceOut: "Could not sign that device out",
    tCouldNotUpdateRequest: "Could not update the request",
    tCouldntChangeLanguage: "Couldn't change the language.",
    tCouldntCopySelectLink: "Couldn't copy — select the link instead",
    tCouldntReAnchorClock: "Couldn't re-anchor the clock.",
    tCouldntReachServer: "Couldn't reach the server.",
    tCurfewSaved: "Curfew saved",
    tCurrentPasswordWrong: "Current password is wrong",
    tEnterARoutineName: "Enter a routine name",
    tFailedLoadAccessLog: "Failed to load access log",
    tFailedLoadIntegrations: "Failed to load integrations",
    tFailedLoadCodes: "Failed to load one-time codes",
    tFailedLoadProcesses: "Failed to load processes",
    tFailedLoadRoutines: "Failed to load routines",
    tFailedLoadTimeRequests: "Failed to load time requests",
    tFailedLoadUsageHistory: "Failed to load usage history",
    tKillRequestFailed: "Kill request failed",
    tLinkCopied: "Link copied",
    tLockRequestFailed: "Lock request failed",
    tMinutesBetween1And240: "Minutes must be between 1 and 240",
    tPasswordChanged: "Password changed",
    tPasswordRequestFailed: "Password request failed",
    tRequestFailed: "Request failed",
    tRequestNoLongerWaiting: "That request is no longer waiting",
    tRulesSaved: "Rules saved",
    tSaveRequestFailed: "Save request failed",
    tScreenshotFailed: "Screenshot failed",
    tSettingsRestored: "Settings restored",
    tSettingsNotRestored: "Settings were not restored",
    tShutdownRequestFailed: "Shutdown request failed",
    tSignedOut: "Signed out {}",
    tConfirmSignOut: "Sign out {}?",
    tSignOutCurrentDevice: "This is the device you are using now. You will be signed out and sent back to the login page.",
    tSignOutOtherDevice: "That device will need to sign in again, or be re-paired if it is an app.",
    tConfirmReAnchor: "Re-anchor screen time and curfew to this PC's current time zone?\n\nDo this only if the computer genuinely moved to another time zone. If the zone changed for any other reason, this accepts that change as correct.",
    tConfirmRemoveIntegration: "Remove \"{}\"?\n\nIt stops being able to add time and disappears from this list. You can install it again whenever you like — but if it has already granted today, reinstalling does not give today's bonus a second time.",
    tRemovedIntegration: "Removed \"{}\"",
    tConfirmRulesLock: "Today {} minutes have been used and the new limit is {}, so saving puts today over it: it locks the PC after a {}-second warning, and no 15, 5 or 1-minute warning comes first.\n\nSave anyway?",
    tConfirmRulesShutdown: "Today {} minutes have been used and the new limit is {}, so saving puts today over it: it shuts the PC down after a {}-second warning, and no 15, 5 or 1-minute warning comes first.\n\nSave anyway?",
    tConfirmClosesNow: "Saving closes {} now: each has already been used longer today than its new limit, and it is closed with no warning first.",
    tClosesNowItem: "{} ({} of {} min)",
    tSaveAnyway: "Save anyway?",
    tConfirmRestoreSettings: "Restore settings from {}?\n\nThis replaces your curfew, daily limits, app rules and routines. Your password, the port and the trusted clock are not touched.",
    tSavedRoutine: "Saved routine \"{}\"",
    tAppliedRoutine: "Applied \"{}\"",
    tDeletedRoutine: "Deleted \"{}\"",
    tClosedApp: "Closed {}",
    tCouldNotCloseApp: "Could not close {}",
    tBedtimePushedBack: "Bedtime pushed back {} min",
    backToNormalBedtime: "Back to normal",
    tBedtimeBackToNormal: "Bedtime is back to normal — he still gets the fifteen-minute warning.",
    tCouldNotUndoBedtime: "Could not take the later bedtime back",
    tGrantedMinutes: "Granted +{} min",
    tAppExtraGranted: "{}: +{} min today",
    stillCloses: "{} still closes within {} min. It has its own limit.",
    staysClosed: "{} stays closed today. Its own limit is used up.",
    tSavedButRoutineRuns: "The routine “{}” is running now, so these limits start when it ends. To give more time now, use “{}”.",
    tMinLeft: "{} min left",
    tLimitMinLeft: "{}: {} min left",
    tTodaysExtraTakenBack: "{}: back to the usual limit",
    tCouldNotTakeBack: "Could not take back the extra time",
    tConfirmTakeBackCloses: "Taking back today's extra time closes {} now: {} min used today, against its usual {} min. Take it back?",
    tCodeWorth: "Code {} = {} min",
    tChildPageIsNow: "The child's page is now {}.",
    // The Activity card (Day / Week / Month).
    tFailedLoadScreenTime: "Failed to load the activity report",
    actOther: "Other",
    actAppsNotRecorded: "Apps not recorded",
    actNotMeasured: "Not measured",
    actLimitLine: "Daily limit",
    actOverLimit: "Over the limit",
    actBarNotMeasured: "{}: not measured — the PC was off or nestwatch was not running",
    actBarAppsNotRecorded: "{}: which apps he used wasn't recorded",
    actBarApp: "{}, {}",
    actBarDay: "{}: {}",
    actBarOfLimit: "{} of the {} limit",
    actBarOverLimit: "{} of the {} limit — over the limit",
    actWithNoApps: "{} — which apps he used wasn't recorded",
    actLessDay: "{}% less than the day before",
    actLessWeek: "{}% less a day than the week before",
    actLessMonth: "{}% less a day than the month before",
    actMoreDay: "{}% more than the day before",
    actMoreWeek: "{}% more a day than the week before",
    actMoreMonth: "{}% more a day than the month before",
    actSameDay: "The same as the day before",
    actSameWeek: "The same daily average as the week before",
    actSameMonth: "The same daily average as the month before",
    actTotal: "Total {}",
    actDailyAvg: "Daily average {}",
    actShowAllApps: "Show all {}",
    actAppNotUsed: "Not used in this period",
    actAppNoUseRecorded: "No use recorded in this period",
    actAppTotal: "{} in total",
    actAppTotalAvg: "{} in total, {} a day on average",
    actOpenTime: "Counted toward its limit: {}",
    actNothingDay: "Nothing was recorded on this day — the PC was off, or it is from before nestwatch's history starts.",
    actNothingWeek: "Nothing was recorded this week — the PC was off, or it is from before nestwatch's history starts.",
    actNothingMonth: "Nothing was recorded this month — the PC was off, or it is from before nestwatch's history starts.",
    actNoFocusPastDay: "Which apps he used on this day wasn't recorded.",
    actNoFocusWeek: "Which apps he used this week wasn't recorded.",
    actNoFocusMonth: "Which apps he used this month wasn't recorded.",
    actNewDay: "New on this day: {}",
    actNewWeek: "New this week: {}",
    actNewMonth: "New this month: {}",
    actOneApp: "1 app",
    actNApps: "{} apps",
    actNAppsShowing: "{} apps, showing the {} most used",
    actQuietDay: "Checked — nothing new on this day, against {} of history",
    actQuietWeek: "Checked — nothing new this week, against {} of history",
    actQuietMonth: "Checked — nothing new this month, against {} of history",
    actOneEarlierDay: "1 earlier day",
    actNEarlierDays: "{} earlier days",
    actFirstSeenAgainst: "Compared against {} of history",
    actFirstSeenStopped: "New-app detection has stopped working: too many different program names to compare against. Ordinary use does not reach that, so it is worth looking at what has been running on this PC.",
    // The Activity card's page text.
    activity: "Activity",
    actPeriodChoice: "Show a day, a week or a month",
    actDay: "Day",
    actWeek: "Week",
    actMonth: "Month",
    actPrevious: "Previous period",
    actNext: "Next period",
    actToday: "Today",
    actDownloadTitle: "Download every day this install still holds, as a JSON file",
    actHoursChart: "Minutes of screen time in each hour of this day",
    actNoHours: "This day was recorded before nestwatch kept hours, so there is no hour-by-hour chart.",
    actDaysChart: "Screen time per day; choose a day to open it",
    actSeeItsWeek: "See its week",
    actShowEveryApp: "Show all apps",
    actAppsHeading: "Apps ({})",
    actHowToRead: "Each bar is the time that counted toward the daily limit. Its colours show which app was in front while someone was at the keyboard; the other apps, and time with no app in front, are Other. Choose a bar to open that day, or an app to see it on its own.",
    // Recent access: rows the PC itself writes, which carry no address. See LOCAL_EVENT_KEYS.
    evMaintenanceRefused: "Wrong password at the PC ({})",
    evRecoveryCodeUsed: "Recovery code used at the PC ({})",
    evPasswordReset: "Password reset at the PC; every device signed out",
    evProtectionUnlocked: "Service unlocked at the PC",
    evLockRestored: "Service lock was off; put back when it started",
    thisPc: "This PC",
  },
  nl: {
    signInToContinue: "Meld je aan om verder te gaan",
    password: "Wachtwoord",
    skipToDashboard: "Ga direct naar het dashboard",
    noLimitSetToday: "Vandaag geen limiet ingesteld",
    todaySUsageUnavailable: "Gebruik van vandaag niet beschikbaar",
    enforcementMayBeStopped: "handhaving is mogelijk gestopt",
    saySomething: "Zeg iets tegen hem",
    saySomethingHint: "Verschijnt meteen op zijn scherm, in jouw woorden. Het komt over waar hij mee bezig is en verdwijnt na ongeveer een halve minuut vanzelf, dus het is een seintje en geen briefje dat hij later terugvindt.",
    saySomethingPlaceholder: "Over tien minuten eten.",
    send: "Versturen",
    tMessageShown: "Op zijn scherm getoond",
    tMessageNotShown: "Niet getoond — er is nu niemand aangemeld op die pc",
    tCouldNotSendMessage: "Kon dat bericht niet versturen",
    tCharactersLeft: "Nog {} tekens",
    lock: "🔒 Vergrendel",
    shutDown: "⏻ Afsluiten",
    logOut: "Afmelden",
    refusedToday: "Vandaag geweigerd",
    thingsThisPcTriedThat: "Dingen die deze pc probeerde en die Nestwatch heeft geweigerd. De limieten hielden stand; hier hoeft niets opgelost te worden. Geteld sinds middernacht.",
    refusedClockOne: "klokwijziging genegeerd — schermtijd en bedtijd bleven de vertrouwde tijd gebruiken",
    refusedClockMany: "klokwijzigingen genegeerd — schermtijd en bedtijd bleven de vertrouwde tijd gebruiken",
    refusedResetOne: "poging om de dag opnieuw te beginnen geweigerd — het totaal van vandaag bleef staan",
    refusedResetMany: "pogingen om de dag opnieuw te beginnen geweigerd — het totaal van vandaag bleef staan",
    refusedShutdownOne: "afsluiting op de pc geannuleerd — meteen opnieuw gegeven, zonder nieuwe aftelling",
    refusedShutdownMany: "afsluitingen op de pc geannuleerd — meteen opnieuw gegeven, zonder nieuwe aftelling",
    refusedCodeOne: "tijdcode geweigerd — het was geen actieve code, dus er is geen tijd bijgekomen",
    refusedCodeMany: "tijdcodes geweigerd — het waren geen actieve codes, dus er is geen tijd bijgekomen",
    refusedPasswordOne: "verkeerd wachtwoord geweigerd op de aanmeldpagina — er is niemand binnengelaten",
    refusedPasswordMany: "verkeerde wachtwoorden geweigerd op de aanmeldpagina — er is niemand binnengelaten",
    screen: "Scherm",
    live: "Live",
    expand: "⤢ Vergroten",
    noScreenshotYet: "Nog geen schermafbeelding",
    runningApps: "Actieve apps",
    app: "App",
    memory: "Geheugen",
    actions: "Acties",
    kill: "Sluiten",
    noProcesses: "Geen processen",
    curfew: "Bedtijd",
    whenThePcIsOn: "Als de pc aanstaat tijdens een gesloten venster, wordt hij afgesloten (met een waarschuwing vooraf).",
    from: "Van",
    until: "Tot",
    tickingNoDaysMeansThe: "Geen dagen aanvinken betekent dat het venster elke dag geldt — ze allemaal uitzetten schakelt het niet uit. Gebruik ✕ om een venster te verwijderen.",
    laterBedtimeTonight: "Vanavond later naar bed:",
    addDaySchedule: "+ Dagschema toevoegen",
    warningSec: "Waarschuwing (sec)",
    paused: "Gepauzeerd",
    enforcementMayNotBeRunning: "Handhaving draait mogelijk niet.",
    nestwatchDoctor: "nestwatch doctor",
    todaySFiguresHavenT: "De cijfers van vandaag zijn nog niet geladen.",
    limitsAmpRules: "Limieten & regels",
    enforcingIsPausedSoNothing: "Handhaving is gepauzeerd, dus er wordt ook niets geteld — dit cijfer stopt hier tot je het weer aanzet.",
    addBonusTimeToday: "Extra tijd toevoegen vandaag:",
    moreToday: "Meer vandaag:",
    extraTodayUntilMidnight: "+{} min vandaag, tot middernacht",
    takeBackTodaysExtra: "Extra tijd van vandaag voor {} terugnemen",
    perAppUsageToday: "Gebruik per app vandaag",
    noFocusFiguresTodayTime: "Vandaag geen focuscijfers. De tijd voor elke app wordt gemeten door een helper in de sessie van je kind — draait die niet, dan blijft dit leeg, ook op een drukke dag. Hij herstart zichzelf binnen ongeveer een halve minuut; blijft dit later leeg, dan kan de helper helemaal niet starten.",
    noFocusFiguresTodayLimits: "Vandaag geen focuscijfers. Groeps- en *-limieten tellen webpagina's via een helper in de sessie van je kind — draait die niet, dan ontbreken de pagina's die hij bezocht.",
    theTitleEachPageGave: "De titel die elke pagina zichzelf gaf, nooit het adres en nooit een browsegeschiedenis. Een spelletjessite krijgt een label als de titel er een noemt; een hernoemd tabblad of een site die niet op de lijst staat krijgt er simpelweg geen — geen label betekent dus niet dat er niets gespeeld is.",
    appGroupsToday: "Appgroepen vandaag",
    pausedScreenTimeBlockedApps: "Gepauzeerd — schermtijd, geblokkeerde apps en limieten per app worden niet gehandhaafd, en er wordt niets vastgelegd zolang dit uitstaat (bedtijd geldt nog wel).",
    noLimitsAreSetSo: "Er zijn geen limieten ingesteld, dus er wordt nog niets gehandhaafd. Stel hieronder een daglimiet in (of zet Bedtijd aan) om te beginnen.",
    differentLimitEachDay: "Elke dag een andere limiet",
    dailyLimitMin0Off: "Daglimiet (min, 0 = uit)",
    whenTimeSUp: "Als de tijd op is",
    lockScreen: "Scherm vergrendelen",
    shutDown2: "Afsluiten",
    warnOnly: "Alleen waarschuwen",
    n0NoLimitThatDay: "0 = die dag geen limiet. Gebruik een bedtijdvenster van een hele dag om een dag helemaal te blokkeren.",
    blockedAppsKilledOnSight: "Geblokkeerde apps (direct gesloten)",
    addApp: "+ App toevoegen",
    perAppDailyLimits: "Daglimieten per app",
    addLimit: "+ Limiet toevoegen",
    appGroupsSharedDailyPool: "Appgroepen (gedeelde dagpot)",
    addGroup: "+ Groep toevoegen",
    alsoCountContaining: "Tel ook programma's en pagina's mee met",
    groupWordsHint: "Scheid woorden met komma's. Een programma waarvan de naam een van deze woorden bevat, of een pagina in Chrome, Edge, Firefox of Brave waarvan de titel dat doet, deelt de tijd van de groep. Alleen de pagina die voorop staat telt. Alleen programma's onder het aangemelde Windows-account worden meegeteld of gesloten, en een ingebouwde lijst houdt woorden weg van veelgebruikte Windows-programma's, maar niet van allemaal: kijk wat de regel hieronder noemt.",
    runningNowWithWords: "Nu actief met deze woorden in de naam: {}",
    nothingRunningMatches: "Er draait nu niets met deze woorden in de naam.",
    appNamesHint: "Een naam zonder * is één programma, hoofdletters maken niet uit: Roblox is roblox.exe en verder niets. Een * aan het begin of eind bereikt elk programma onder het aangemelde Windows-account, en elke pagina in Chrome, Edge, Firefox of Brave, waarvan de naam, de titel of het adres met het woord begint (roblox*), ermee eindigt (*roblox) of het bevat (*roblox*). De regel onder elke naam laat zien wat die nu bereikt.",
    appNameLabel: "Bestandsnaam van een programma, of een woord met *",
    reachesNow: "Bereikt nu: {}",
    reachesNothingNow: "Bereikt nu niets dat draait.",
    minOnTheWeb: "min op het web",
    routines: "Routines",
    saveTheCurrentScreenTime: "Bewaar de huidige schermtijdinstellingen hierboven als een preset met een naam en wissel met één klik (bijv. Huiswerk, Weekend). Een routine toepassen vervangt de actieve instellingen.",
    byItself: "vanzelf",
    runsFrom: "Loopt van",
    runningNow: "Nu actief",
    apply: "Toepassen",
    delete: "Verwijderen",
    noSavedRoutines: "Geen opgeslagen routines.",
    signedInDevices: "Aangemelde apparaten",
    everyPhoneTabletAndComputer: "Elke telefoon, tablet en computer die hier op dit moment is aangemeld, plus elke app die je hebt gekoppeld. Er één afmelden raakt alleen dat apparaat — de rest blijft aangemeld. Gebruik dit als een apparaat kwijt is of als je een app niet langer verbonden wilt hebben.",
    thisDevice: "Dit apparaat",
    signOut: "Afmelden",
    noSignedInDevicesTo: "Geen aangemelde apparaten om te tonen.",
    integrations: "Integraties",
    rewardRules: "Beloningsregels",
    mostPerDay: "Maximaal per dag",
    blankMeansNoMaximum: "leeg betekent geen dagmaximum",
    rewardTiers: "Beloningsniveaus",
    questionsShort: "Vragen",
    questionsOrShort: "vragen, of",
    minutesPractisedShort: "Geoefende minuten",
    minutesPractisedEarns: "minuten geoefend, levert",
    rewardMinutesShort: "Beloning in minuten",
    removeTier: "Niveau verwijderen",
    addTier: "Niveau toevoegen",
    eitherConditionMeetsATier: "Eén van beide voorwaarden is genoeg. Het hoogst behaalde niveau bepaalt de beloning.",
    remindEveryCheck: "Zeg het bij elke controle zolang hij onder het laagste niveau blijft (anders één keer per dag)",
    gateWhileShort: "Zolang hij achterloopt heeft hij {} min",
    gateAfterRungs: "halverwege {} min",
    gateOnceMet: "als hij geoefend heeft, zijn gewone {} min",
    gateOnceMetNoLimit: "als hij geoefend heeft, zijn gewone dag",
    gateOffDay: "Poort uit — zijn dag is zijn gewone {} min",
    gateOffDayNoLimit: "Poort uit — zijn dag is zijn gewone dag",
    gateCapHisDay: "Beperk zijn dag tot hij geoefend heeft",
    gateAllowance: "Tot dan heeft hij",
    gateBarPrefix: "Open bij",
    gateNoBar: "Stel een grens in, anders beperkt dit zijn dag zonder dat iets het opheft",
    gateUnchecked: "Alleen de app op je apparaat kan deze poort openen — deze pc controleert niets. Geeft die niets meer door, dan blijft hij op {} min tot je de app uitzet of extra tijd toevoegt.",
    appsThatCanAddBonus: "Apps die extra schermtijd kunnen toevoegen als je kind iets gedaan heeft — StudyGo geeft minuten na genoeg oefenen. De app op je telefoon of computer doet de controle en stuurt het resultaat hierheen. Jij bepaalt of elke app aanstaat en hoeveel minuten hij geeft — en onder Controleren vanaf deze pc of deze pc het in plaats daarvan zelf vraagt.",
    checkFromThisPc: "Controleren vanaf deze pc",
    probeExplained: "Noem een programma in de Nestwatch-map en deze pc voert het volgens schema uit als je kind, met de sessie die je apparaat doorgaf, en beoordeelt wat het meldt volgens de regels hierboven. Laat het leeg om de controle op je apparaat te houden.",
    probeProgram: "Programma in de Nestwatch-map",
    probeEvery: "Controle-interval in minuten",
    everyPrefix: "elke",
    probeFirstCheckAfter: "eerste controle na",
    probeFirstCheckAfterHint: "minuten schermtijd van vandaag — 0 vraagt meteen. Schermtijd, niet de klok: uitloggen en weer inloggen begint niet opnieuw.",
    probeNotRunYet: "Nog niet gecontroleerd",
    probeChecksStopped: "Deze pc controleert niet meer — laatste keer {} min geleden. De limieten gelden nog; alleen verdienen is gestopt.",
    probeChecksNotRunning: "Deze pc controleert niet. De limieten gelden nog; alleen verdienen is gestopt.",
    probeChecksStoppedGated: "Deze pc controleert niet meer — laatste keer {} min geleden.",
    probeGateLifted: "Tot een controle weer lukt, staat de poort open — zijn gewone limieten gelden, niet de {} min.",
    probeCheckedAt: "Gecontroleerd om {}",
    probeQuestions: "{} vragen",
    probeMinutesPractised: "{} min geoefend",
    probeGranted: "+{} min",
    probeRefused: "Niets toegevoegd: {}",
    probeError: "Controle mislukt: {}",
    refusedAlreadyGranted: "vandaag al verdiend",
    refusedDailyCap: "dagmaximum bereikt",
    refusedBelowBar: "onder de lat",
    noSessionYet: "Nog geen sessie van je apparaat",
    sessionToday: "Sessie van je apparaat: vandaag",
    sessionDaysAgo: "Sessie van je apparaat: {} dagen geleden",
    tProbeEveryBetween5And240: "Het controle-interval moet tussen 5 en 240 minuten liggen",
    tProbeSettleBetween0And240: "De wachttijd voor de eerste controle moet tussen 0 en 240 minuten liggen",
    tGateAllowanceBetween1And1440: "De tijd voordat hij geoefend heeft moet tussen 1 en 1440 minuten liggen",
    tGateNeedsABar: "Stel een grens in die de poort opent — vragen, geoefende minuten of allebei",
    tProbeNameInvalid: "Het programma is een bestandsnaam in de Nestwatch-map, geen pad",
    min: "min",
    pair: "Koppelen",
    remove: "Verwijderen",
    cancel: "Annuleren",
    orTypeThisAddressInto: "Of typ dit adres in de browser van de telefoon:",
    done: "Klaar",
    noIntegrationsInstalledYet: "Nog geen integraties geïnstalleerd.",
    refresh: "Vernieuwen",
    couldnTReachTheService: "Kon de service niet bereiken, dus of er iets wacht is onbekend. Dat is niet hetzelfde als geen verzoeken — probeer Vernieuwen, of controleer of Nestwatch draait.",
    time: "Tijd",
    minutes: "Minuten",
    approve: "Goedkeuren",
    deny: "Weigeren",
    minutesToGive: "Aantal minuten dat je geeft",
    approveAddsPcTime: "Goedkeuren telt de minuten op bij de hele pc, niet bij één app. Wil je één app of groep meer tijd geven, gebruik dan “Meer vandaag” eronder bij de schermtijd van vandaag.",
    timeCodes: "Tijdcodes",
    generateAOneTimeCode: "Maak een eenmalige code ter waarde van N minuten en geef die door — hij wordt ingewisseld op de pagina van je kind, ook als jij weg bent.",
    childSPage: "Pagina van je kind:",
    copyLink: "Link kopiëren",
    code: "Code",
    created: "Gemaakt",
    copy: "Kopiëren",
    noActiveCodes: "Geen actieve codes.",
    recentAccess: "Recente toegang",
    loginsAndActionsOnThis: "Aanmeldingen en acties op deze pc, nieuwste eerst. Let op een aanmelding die je niet herkent.",
    event: "Gebeurtenis",
    source: "Bron",
    noEventsYet: "Nog geen gebeurtenissen",
    download: "Downloaden",
    enforcementMayNotHaveBeen: "⚠ Handhaving draaide mogelijk niet — dagen hieronder kunnen ontbreken in plaats van rustig zijn.",
    historyFrom: "Geschiedenis vanaf",
    dayByDayNewestFirst: "Dag voor dag (nieuwste eerst)",
    date: "Datum",
    inTheBrowser: "In de browser",
    usageHistory: "Gebruiksgeschiedenis",
    screenTimeAndEnforcementEvents: "Schermtijd- en handhavingsgebeurtenissen, nieuwste eerst.",
    detail: "Detail",
    trustedClock: "Vertrouwde klok",
    reAnchorTheClock: "De klok opnieuw verankeren",
    theChildSLanguage: "De taal van je kind",
    whichLanguageYourChildS: "Welke taal de eigen pagina van je kind en de aftelwaarschuwingen op hun scherm gebruiken. Los van de dashboardtaal hierboven; die is van jou en wordt op dit apparaat bewaard.",
    couldnTReadTheCurrent: "Kon de huidige instelling niet lezen.",
    settingsBackup: "Back-up van instellingen",
    yourCurfewLimitsAppRules: "Je bedtijd, limieten, appregels, routines en de taal van je kind, als een bestand dat je kunt bewaren. Het bevat geen wachtwoord en niets over deze machine, dus terugzetten op een andere pc is veilig.",
    downloadSettings: "Instellingen downloaden",
    restoringReplacesYourCurfewLimits: "Terugzetten vervangt je bedtijd, limieten, regels en routines. Het verandert nooit je wachtwoord, de poort of de vertrouwde klok.",
    changePassword: "Wachtwoord wijzigen",
    updateTheControlPasswordWithout: "Werk het beheerwachtwoord bij zonder opnieuw te installeren.",
    current: "Huidig",
    new: "Nieuw",
    releases: "releases",
    thisIsTheLatestRelease: "✓ Dit is de nieuwste release.",
    whatChanged: "wat er veranderd is",
    this: "deze",
    closeApp: "App sluiten?",
    shutDownThisPc: "Deze pc afsluiten?",
    theMachineWillPowerOff: "De machine gaat over enkele seconden uit.",
    fullscreen: "⛶ Volledig scherm",
    close: "✕ Sluiten",
    escOrClickTheBackdrop: "Esc of klik naast het venster om te sluiten",
  
    tSchedNeedsBothTimes: "Een schema heeft zowel een begin- als een eindtijd nodig",
    tClockReAnchoredTo: "Klok opnieuw verankerd op {}.",
    tCodeCopied: "Code gekopieerd",
    tCopyFailedSelectManually: "Kopiëren mislukt — selecteer het handmatig",
    tCouldNotApplyRoutine: "Kon routine niet toepassen",
    tCouldNotChangePassword: "Kon wachtwoord niet wijzigen",
    tCouldNotCreatePairingLink: "Kon geen koppellink maken",
    tCouldNotDeleteRoutine: "Kon routine niet verwijderen",
    tCouldNotExtendBedtime: "Kon bedtijd niet verlengen",
    tCouldNotGenerateACode: "Kon geen code maken",
    tCouldNotGrantTime: "Kon geen tijd toekennen",
    tCouldNotRemoveIntegration: "Kon integratie niet verwijderen",
    tCouldNotSaveCurfew: "Kon bedtijd niet opslaan",
    tCouldNotSaveIntegration: "Kon integratie niet opslaan",
    tCouldNotSaveRoutine: "Kon routine niet opslaan",
    tCouldNotSaveRules: "Kon regels niet opslaan",
    tCouldNotSignDeviceOut: "Kon dat apparaat niet afmelden",
    tCouldNotUpdateRequest: "Kon het verzoek niet bijwerken",
    tCouldntChangeLanguage: "Kon de taal niet wijzigen.",
    tCouldntCopySelectLink: "Kopiëren mislukt — selecteer de link zelf",
    tCouldntReAnchorClock: "Kon de klok niet opnieuw verankeren.",
    tCouldntReachServer: "Kon de server niet bereiken.",
    tCurfewSaved: "Bedtijd opgeslagen",
    tCurrentPasswordWrong: "Huidig wachtwoord is onjuist",
    tEnterARoutineName: "Voer een naam voor de routine in",
    tFailedLoadAccessLog: "Kon het toegangslogboek niet laden",
    tFailedLoadIntegrations: "Kon integraties niet laden",
    tFailedLoadCodes: "Kon eenmalige codes niet laden",
    tFailedLoadProcesses: "Kon processen niet laden",
    tFailedLoadRoutines: "Kon routines niet laden",
    tFailedLoadTimeRequests: "Kon tijdverzoeken niet laden",
    tFailedLoadUsageHistory: "Kon gebruiksgeschiedenis niet laden",
    tKillRequestFailed: "Sluiten mislukt",
    tLinkCopied: "Link gekopieerd",
    tLockRequestFailed: "Vergrendelen mislukt",
    tMinutesBetween1And240: "Minuten moeten tussen 1 en 240 liggen",
    tPasswordChanged: "Wachtwoord gewijzigd",
    tPasswordRequestFailed: "Wachtwoordverzoek mislukt",
    tRequestFailed: "Verzoek mislukt",
    tRequestNoLongerWaiting: "Dit verzoek wacht niet meer op antwoord",
    tRulesSaved: "Regels opgeslagen",
    tSaveRequestFailed: "Opslaan mislukt",
    tScreenshotFailed: "Schermafbeelding mislukt",
    tSettingsRestored: "Instellingen teruggezet",
    tSettingsNotRestored: "Instellingen zijn niet teruggezet",
    tShutdownRequestFailed: "Afsluiten mislukt",
    tSignedOut: "{} afgemeld",
    tConfirmSignOut: "{} afmelden?",
    tSignOutCurrentDevice: "Dit is het apparaat dat je nu gebruikt. Je wordt afgemeld en teruggestuurd naar de inlogpagina.",
    tSignOutOtherDevice: "Dat apparaat moet opnieuw inloggen, of opnieuw gekoppeld worden als het een app is.",
    tConfirmReAnchor: "Schermtijd en bedtijd opnieuw verankeren aan de huidige tijdzone van deze pc?\n\nDoe dit alleen als de computer echt naar een andere tijdzone is verhuisd. Is de tijdzone om een andere reden veranderd, dan wordt die verandering hiermee als juist aanvaard.",
    tConfirmRemoveIntegration: "\"{}\" verwijderen?\n\nHet kan dan geen tijd meer toevoegen en verdwijnt uit deze lijst. Je kunt het altijd opnieuw installeren — maar als het vandaag al tijd heeft toegekend, geeft opnieuw installeren de bonus van vandaag niet nog een keer.",
    tRemovedIntegration: "\"{}\" verwijderd",
    tConfirmRulesLock: "Vandaag zijn er al {} minuten gebruikt en de nieuwe limiet is {}, dus opslaan zet vandaag over de limiet: de pc wordt vergrendeld na een waarschuwing van {} seconden, zonder eerst te waarschuwen bij 15, 5 of 1 minuut.\n\nToch opslaan?",
    tConfirmRulesShutdown: "Vandaag zijn er al {} minuten gebruikt en de nieuwe limiet is {}, dus opslaan zet vandaag over de limiet: de pc wordt uitgezet na een waarschuwing van {} seconden, zonder eerst te waarschuwen bij 15, 5 of 1 minuut.\n\nToch opslaan?",
    tConfirmClosesNow: "Opslaan sluit {} nu: elk daarvan is vandaag al langer gebruikt dan de nieuwe limiet, en wordt zonder waarschuwing gesloten.",
    tClosesNowItem: "{} ({} van {} min)",
    tSaveAnyway: "Toch opslaan?",
    tConfirmRestoreSettings: "Instellingen herstellen uit {}?\n\nDit vervangt je bedtijd, daglimieten, app-regels en routines. Je wachtwoord, de poort en de vertrouwde klok blijven ongewijzigd.",
    tSavedRoutine: "Routine \"{}\" opgeslagen",
    tAppliedRoutine: "\"{}\" toegepast",
    tDeletedRoutine: "Routine \"{}\" verwijderd",
    tClosedApp: "{} gesloten",
    tCouldNotCloseApp: "Kon {} niet sluiten",
    tBedtimePushedBack: "Bedtijd {} min later",
    backToNormalBedtime: "Terug naar normaal",
    tBedtimeBackToNormal: "Bedtijd is weer normaal — hij krijgt nog steeds de waarschuwing van vijftien minuten.",
    tCouldNotUndoBedtime: "Kon de latere bedtijd niet terugdraaien",
    tGrantedMinutes: "+{} min toegekend",
    tAppExtraGranted: "{}: +{} min vandaag",
    stillCloses: "{} sluit toch binnen {} min. Er geldt een eigen limiet.",
    staysClosed: "{} blijft vandaag dicht. De eigen limiet is op.",
    tSavedButRoutineRuns: "De routine “{}” loopt nu, dus deze limieten gaan in als die afloopt. Wil je nu meer tijd geven, gebruik dan “{}”.",
    tMinLeft: "nog {} min",
    tLimitMinLeft: "{}: nog {} min",
    tTodaysExtraTakenBack: "{}: terug naar de gewone limiet",
    tCouldNotTakeBack: "Kon de extra tijd niet terugnemen",
    tConfirmTakeBackCloses: "Extra tijd van vandaag terugnemen sluit {} nu: vandaag {} min gebruikt, tegen de gewone {} min. Toch terugnemen?",
    tCodeWorth: "Code {} = {} min",
    tChildPageIsNow: "De pagina van je kind is nu {}.",
    // The Activity card (Day / Week / Month).
    tFailedLoadScreenTime: "Kon het activiteitenoverzicht niet laden",
    actOther: "Overig",
    actAppsNotRecorded: "Apps niet vastgelegd",
    actNotMeasured: "Niet gemeten",
    actLimitLine: "Daglimiet",
    actOverLimit: "Over de limiet",
    actBarNotMeasured: "{}: niet gemeten — de pc stond uit of nestwatch draaide niet",
    actBarAppsNotRecorded: "{}: welke apps hij gebruikte, is niet vastgelegd",
    actBarApp: "{}, {}",
    actBarDay: "{}: {}",
    actBarOfLimit: "{} van de limiet van {}",
    actBarOverLimit: "{} van de limiet van {} — over de limiet",
    actWithNoApps: "{} — welke apps hij gebruikte, is niet vastgelegd",
    actLessDay: "{}% minder dan de dag ervoor",
    actLessWeek: "{}% minder per dag dan de week ervoor",
    actLessMonth: "{}% minder per dag dan de maand ervoor",
    actMoreDay: "{}% meer dan de dag ervoor",
    actMoreWeek: "{}% meer per dag dan de week ervoor",
    actMoreMonth: "{}% meer per dag dan de maand ervoor",
    actSameDay: "Evenveel als de dag ervoor",
    actSameWeek: "Hetzelfde daggemiddelde als de week ervoor",
    actSameMonth: "Hetzelfde daggemiddelde als de maand ervoor",
    actTotal: "Totaal {}",
    actDailyAvg: "Daggemiddelde {}",
    actShowAllApps: "Alle {} tonen",
    actAppNotUsed: "Niet gebruikt in deze periode",
    actAppNoUseRecorded: "Geen gebruik vastgelegd in deze periode",
    actAppTotal: "{} in totaal",
    actAppTotalAvg: "{} in totaal, gemiddeld {} per dag",
    actOpenTime: "Telde mee voor de limiet: {}",
    actNothingDay: "Op deze dag is niets vastgelegd — de pc stond uit, of de dag ligt vóór het begin van de geschiedenis van nestwatch.",
    actNothingWeek: "Deze week is niets vastgelegd — de pc stond uit, of de week ligt vóór het begin van de geschiedenis van nestwatch.",
    actNothingMonth: "Deze maand is niets vastgelegd — de pc stond uit, of de maand ligt vóór het begin van de geschiedenis van nestwatch.",
    actNoFocusPastDay: "Welke apps hij op deze dag gebruikte, is niet vastgelegd.",
    actNoFocusWeek: "Welke apps hij deze week gebruikte, is niet vastgelegd.",
    actNoFocusMonth: "Welke apps hij deze maand gebruikte, is niet vastgelegd.",
    actNewDay: "Nieuw op deze dag: {}",
    actNewWeek: "Nieuw deze week: {}",
    actNewMonth: "Nieuw deze maand: {}",
    actOneApp: "1 app",
    actNApps: "{} apps",
    actNAppsShowing: "{} apps, de {} meest gebruikte staan hier",
    actQuietDay: "Gecontroleerd — niets nieuws op deze dag, vergeleken met {}",
    actQuietWeek: "Gecontroleerd — niets nieuws deze week, vergeleken met {}",
    actQuietMonth: "Gecontroleerd — niets nieuws deze maand, vergeleken met {}",
    actOneEarlierDay: "1 eerdere dag",
    actNEarlierDays: "{} eerdere dagen",
    actFirstSeenAgainst: "Vergeleken met {}",
    actFirstSeenStopped: "Het herkennen van nieuwe apps werkt niet meer: er zijn te veel verschillende programmanamen om mee te vergelijken. Gewoon gebruik komt daar niet aan, dus kijk even wat er op deze pc heeft gedraaid.",
    // The Activity card's page text.
    activity: "Activiteit",
    actPeriodChoice: "Toon een dag, een week of een maand",
    actDay: "Dag",
    actWeek: "Week",
    actMonth: "Maand",
    actPrevious: "Vorige periode",
    actNext: "Volgende periode",
    actToday: "Vandaag",
    actDownloadTitle: "Download elke dag die deze installatie nog bewaart, als JSON-bestand",
    actHoursChart: "Minuten schermtijd per uur van deze dag",
    actNoHours: "Deze dag is vastgelegd voordat nestwatch uren bijhield, dus er is geen grafiek per uur.",
    actDaysChart: "Schermtijd per dag; kies een dag om die te openen",
    actSeeItsWeek: "Bekijk de week",
    actShowEveryApp: "Alle apps tonen",
    actAppsHeading: "Apps ({})",
    actHowToRead: "Elke balk is de tijd die meetelde voor de daglimiet. De kleuren tonen welke app op de voorgrond stond terwijl er iemand achter het toetsenbord zat; de overige apps, en tijd zonder app op de voorgrond, vallen onder Overig. Kies een balk om die dag te openen, of een app om alleen die te zien.",
    evMaintenanceRefused: "Verkeerd wachtwoord op de pc ({})",
    evRecoveryCodeUsed: "Herstelcode gebruikt op de pc ({})",
    evPasswordReset: "Wachtwoord opnieuw ingesteld op de pc; elk apparaat afgemeld",
    evProtectionUnlocked: "Service ontgrendeld op de pc",
    evLockRestored: "Vergrendeling van de service stond uit; teruggezet bij het starten",
    thisPc: "Deze pc",
  },
  tr: {
    signInToContinue: "Devam etmek için giriş yapın",
    password: "Parola",
    skipToDashboard: "Doğrudan panoya git",
    noLimitSetToday: "Bugün için sınır yok",
    todaySUsageUnavailable: "Bugünkü kullanım alınamadı",
    enforcementMayBeStopped: "uygulama durmuş olabilir",
    saySomething: "Ona bir şey söyle",
    saySomethingHint: "Kendi sözlerinizle hemen ekranında belirir. Yaptığı işin üzerine gelir ve yaklaşık yarım dakika sonra kendiliğinden kaybolur; yani sonradan bulacağı bir not değil, anlık bir uyarıdır.",
    saySomethingPlaceholder: "On dakikaya yemek var.",
    send: "Gönder",
    tMessageShown: "Ekranında gösterildi",
    tMessageNotShown: "Gösterilemedi — şu anda o bilgisayarda oturum açan yok",
    tCouldNotSendMessage: "Bu mesaj gönderilemedi",
    tCharactersLeft: "{} karakter kaldı",
    lock: "🔒 Kilitle",
    shutDown: "⏻ Kapat",
    logOut: "Çıkış yap",
    refusedToday: "Bugün reddedilenler",
    thingsThisPcTriedThat: "Bu bilgisayarın denediği ve Nestwatch'ın reddettiği şeyler. Sınırlar tuttu; burada düzeltilecek bir şey yok. Gece yarısından beri sayılıyor.",
    // The `One` and `Many` forms below are deliberately IDENTICAL, and this is not a copy-paste
    // slip. Turkish does not pluralise a noun that follows a numeral — "1 saat değişikliği" and
    // "20 saat değişikliği" both take the singular — and the count sits in the badge beside these
    // strings. Making the `Many` form plural here would be the error.
    refusedClockOne: "saat değişikliği yok sayıldı — ekran süresi ve yatma vakti güvenilen saati kullanmayı sürdürdü",
    refusedClockMany: "saat değişikliği yok sayıldı — ekran süresi ve yatma vakti güvenilen saati kullanmayı sürdürdü",
    refusedResetOne: "günü yeniden başlatma girişimi reddedildi — bugünün toplamı olduğu gibi kaldı",
    refusedResetMany: "günü yeniden başlatma girişimi reddedildi — bugünün toplamı olduğu gibi kaldı",
    refusedShutdownOne: "bilgisayarda kapatma iptal edildi — yeni bir geri sayım olmadan hemen yeniden verildi",
    refusedShutdownMany: "bilgisayarda kapatma iptal edildi — yeni bir geri sayım olmadan hemen yeniden verildi",
    refusedCodeOne: "zaman kodu reddedildi — etkin bir kod değildi, bu yüzden süre eklenmedi",
    refusedCodeMany: "zaman kodu reddedildi — etkin bir kod değildi, bu yüzden süre eklenmedi",
    refusedPasswordOne: "giriş sayfasında yanlış parola reddedildi — kimse içeri alınmadı",
    refusedPasswordMany: "giriş sayfasında yanlış parola reddedildi — kimse içeri alınmadı",
    screen: "Ekran",
    live: "Canlı",
    expand: "⤢ Büyüt",
    noScreenshotYet: "Henüz ekran görüntüsü yok",
    runningApps: "Çalışan uygulamalar",
    app: "Uygulama",
    memory: "Bellek",
    actions: "İşlemler",
    kill: "Kapat",
    noProcesses: "Süreç yok",
    curfew: "Yatma vakti",
    whenThePcIsOn: "Kapalı bir aralıkta bilgisayar açıksa, uyarı sayacıyla birlikte kapatılır.",
    from: "Başlangıç",
    until: "Bitiş",
    tickingNoDaysMeansThe: "Hiçbir gün seçilmemesi, aralığın her gün geçerli olduğu anlamına gelir — hepsini kaldırmak onu kapatmaz. Artık istemediğiniz bir aralığı kaldırmak için ✕ kullanın.",
    laterBedtimeTonight: "Bu geceye özel daha geç yatma:",
    addDaySchedule: "+ Gün programı ekle",
    warningSec: "Uyarı (sn)",
    paused: "Duraklatıldı",
    enforcementMayNotBeRunning: "Uygulama çalışmıyor olabilir.",
    nestwatchDoctor: "nestwatch doctor",
    todaySFiguresHavenT: "Bugünün rakamları henüz yüklenmedi.",
    limitsAmpRules: "Sınırlar ve kurallar",
    enforcingIsPausedSoNothing: "Uygulama duraklatıldı, bu yüzden hiçbir şey de sayılmıyor — siz tekrar açana kadar bu rakam burada duruyor.",
    addBonusTimeToday: "Bugüne ek süre ekle:",
    moreToday: "Bugün daha fazla:",
    extraTodayUntilMidnight: "Bugün +{} dk, gece yarısına kadar",
    takeBackTodaysExtra: "{} için bugünkü ek süreyi geri al",
    perAppUsageToday: "Bugün uygulama başına kullanım",
    noFocusFiguresTodayTime: "Bugün odak verisi yok. Her uygulamanın önde geçirdiği süre, çocuğunuzun kendi oturumunda çalışan bir yardımcı tarafından ölçülür — o çalışmıyorsa yoğun bir günde bile burası boş kalır. Yaklaşık yarım dakika içinde kendini yeniden başlatır; daha sonra da boşsa yardımcı hiç başlayamıyor demektir.",
    noFocusFiguresTodayLimits: "Bugün odak verisi yok. Grup ve * sınırları web sayfalarını çocuğunuzun kendi oturumunda çalışan bir yardımcıyla sayar — o çalışmıyorsa ziyaret ettiği sayfalar bu sınırlarda eksik kalır.",
    theTitleEachPageGave: "Her sayfanın kendine verdiği başlık; adresi değil ve hiçbir zaman gezinme geçmişi değil. Başlığında geçiyorsa bir oyun sitesi etiketlenir; adı değiştirilmiş bir sekme ya da listede olmayan bir site etiketlenmez — yani etiket olmaması hiçbir şey oynanmadığı anlamına gelmez.",
    appGroupsToday: "Bugün uygulama grupları",
    pausedScreenTimeBlockedApps: "Duraklatıldı — ekran süresi, engellenen uygulamalar ve uygulama başına sınırlar uygulanmıyor ve kapalı kaldığı sürece hiçbir şey kaydedilmiyor (yatma vakti yine de geçerli).",
    noLimitsAreSetSo: "Hiç sınır ayarlanmadı, bu yüzden henüz bir şey uygulanmıyor. Başlamak için aşağıdan günlük bir sınır belirleyin (ya da Yatma vaktini açın).",
    differentLimitEachDay: "Her gün farklı sınır",
    dailyLimitMin0Off: "Günlük sınır (dk, 0 = kapalı)",
    whenTimeSUp: "Süre dolduğunda",
    lockScreen: "Ekranı kilitle",
    shutDown2: "Kapat",
    warnOnly: "Sadece uyar",
    n0NoLimitThatDay: "0 = o gün sınır yok. Bir günü tamamen engellemek için tam günlük bir yatma vakti aralığı kullanın.",
    blockedAppsKilledOnSight: "Engellenen uygulamalar (görüldüğü anda kapatılır)",
    addApp: "+ Uygulama ekle",
    perAppDailyLimits: "Uygulama başına günlük sınırlar",
    addLimit: "+ Sınır ekle",
    appGroupsSharedDailyPool: "Uygulama grupları (ortak günlük havuz)",
    addGroup: "+ Grup ekle",
    alsoCountContaining: "Şunları içeren programları ve sayfaları da say",
    groupWordsHint: "Kelimeleri virgülle ayırın. Adında bu kelimelerden biri geçen bir program ya da Chrome, Edge, Firefox veya Brave'de başlığında geçen bir sayfa grubun süresini paylaşır. Yalnızca öndeki sayfa sayılır. Yalnızca oturum açmış Windows hesabıyla çalışan programlar sayılır veya kapatılır; yerleşik bir liste kelimeleri yaygın Windows programlarından uzak tutar, ama hepsinden değil: aşağıdaki satırın ne listelediğine bakın.",
    runningNowWithWords: "Şu anda adında bu kelimeler geçenler: {}",
    nothingRunningMatches: "Şu anda adında bu kelimeler geçen bir program çalışmıyor.",
    appNamesHint: "* içermeyen bir ad, büyük-küçük harf fark etmeksizin tek bir programdır: Roblox yalnızca roblox.exe'dir. Başta ya da sonda bir *, oturum açmış Windows hesabıyla çalışan ve adı bu kelimeyle başlayan (roblox*), biten (*roblox) ya da onu içeren (*roblox*) her programa, ve Chrome, Edge, Firefox veya Brave'de başlığı ya da adresi öyle olan her sayfaya ulaşır. Her adın altındaki satır şu anda neye ulaştığını gösterir.",
    appNameLabel: "Program dosya adı ya da * içeren bir kelime",
    reachesNow: "Şu anda ulaştıkları: {}",
    reachesNothingNow: "Şu anda çalışan hiçbir şeye ulaşmıyor.",
    minOnTheWeb: "dk web'de",
    routines: "Rutinler",
    saveTheCurrentScreenTime: "Yukarıdaki mevcut ekran süresi ayarlarını adlandırılmış bir hazır ayar olarak kaydedin, sonra tek tıkla geçin (örn. Ödev, Hafta sonu). Bir rutini uygulamak canlı ayarların yerine geçer.",
    byItself: "kendiliğinden",
    runsFrom: "Şu saatler arası",
    runningNow: "Şu anda çalışıyor",
    apply: "Uygula",
    delete: "Sil",
    noSavedRoutines: "Kayıtlı rutin yok.",
    signedInDevices: "Giriş yapmış cihazlar",
    everyPhoneTabletAndComputer: "Şu anda burada giriş yapmış her telefon, tablet ve bilgisayar ile eşleştirdiğiniz her uygulama. Birinin oturumunu kapatmak yalnızca o cihazı etkiler — diğerleri açık kalır. Bir cihaz kaybolduysa ya da bir uygulamanın artık bağlı olmasını istemiyorsanız bunu kullanın.",
    thisDevice: "Bu cihaz",
    signOut: "Oturumu kapat",
    noSignedInDevicesTo: "Gösterilecek giriş yapmış cihaz yok.",
    integrations: "Entegrasyonlar",
    rewardRules: "Ödül kuralları",
    mostPerDay: "Günde en fazla",
    blankMeansNoMaximum: "boş bırakılırsa günlük üst sınır yok",
    rewardTiers: "Ödül kademeleri",
    questionsShort: "Soru",
    questionsOrShort: "soru veya",
    minutesPractisedShort: "Çalışılan dakika",
    minutesPractisedEarns: "dakika çalışma şunu kazandırır:",
    rewardMinutesShort: "Dakika cinsinden ödül",
    removeTier: "Kademeyi kaldır",
    addTier: "Kademe ekle",
    eitherConditionMeetsATier: "İki koşuldan biri yeterlidir. Ulaşılan en yüksek kademe ödülü belirler.",
    remindEveryCheck: "En düşük kademenin altındayken her kontrolde ona söyle (aksi hâlde günde bir kez)",
    gateWhileShort: "Geride kaldığı sürece {} dk",
    gateAfterRungs: "yarı yolda {} dk",
    gateOnceMet: "alıştırmasını yapınca normal {} dk",
    gateOnceMetNoLimit: "alıştırmasını yapınca normal günü",
    gateOffDay: "Kapı kapalı — günü normal {} dk",
    gateOffDayNoLimit: "Kapı kapalı — günü normal günü",
    gateCapHisDay: "Alıştırmasını yapana kadar gününü sınırla",
    gateAllowance: "O zamana kadar",
    gateBarPrefix: "Şununla aç:",
    gateNoBar: "Bir eşik belirleyin; yoksa bu, gününü hiçbir şeyin açamayacağı şekilde sınırlar",
    gateUnchecked: "Bu kapıyı yalnızca cihazınızdaki uygulama açabilir — bu bilgisayar hiçbir şeyi kontrol etmez. Uygulama bildirmeyi bırakırsa, siz uygulamayı kapatana ya da ek süre ekleyene kadar süresi {} dk ile sınırlı kalır.",
    appsThatCanAddBonus: "Çocuğunuz bir şey yaptığında ek ekran süresi verebilen uygulamalar — StudyGo yeterli alıştırmadan sonra dakika ekler. Kontrolü telefonunuzdaki ya da bilgisayarınızdaki uygulama yapar ve sonucu buraya gönderir. Her birinin açık olup olmadığına ve kaç dakika vereceğine siz karar verirsiniz — ve Bu bilgisayardan kontrol et altında, bunun yerine bu bilgisayarın kendisinin sormasına.",
    checkFromThisPc: "Bu bilgisayardan kontrol et",
    probeExplained: "Nestwatch klasöründe bir program adı verin; bu bilgisayar onu çocuğunuz adına, cihazınızın ilettiği oturumla düzenli aralıklarla çalıştırır ve bildirdiklerini yukarıdaki kurallara göre değerlendirir. Kontrolü cihazınızda tutmak için boş bırakın.",
    probeProgram: "Nestwatch klasöründeki program",
    probeEvery: "Kontrol aralığı (dakika)",
    everyPrefix: "her",
    probeFirstCheckAfter: "ilk kontrol şundan sonra:",
    probeFirstCheckAfterHint: "bugün kullanılan ekran süresi (dakika) — 0 hemen sorar. Saat değil ekran süresi: çıkıp yeniden girmek baştan başlatmaz.",
    probeNotRunYet: "Henüz kontrol edilmedi",
    probeChecksStopped: "Bu bilgisayar artık kontrol etmiyor — son bakış {} dk önce. Sınırlar hâlâ geçerli; yalnızca süre kazanma durdu.",
    probeChecksNotRunning: "Bu bilgisayar kontrol etmiyor. Sınırlar hâlâ geçerli; yalnızca süre kazanma durdu.",
    probeChecksStoppedGated: "Bu bilgisayar artık kontrol etmiyor — son bakış {} dk önce.",
    probeGateLifted: "Bir kontrol yeniden başarılı olana kadar kapı açık — {} dk değil, normal sınırları geçerli.",
    probeCheckedAt: "Kontrol saati: {}",
    probeQuestions: "{} soru",
    probeMinutesPractised: "{} dk çalışıldı",
    probeGranted: "+{} dk",
    probeRefused: "Eklenmedi: {}",
    probeError: "Kontrol başarısız: {}",
    refusedAlreadyGranted: "bugün zaten kazanıldı",
    refusedDailyCap: "günlük üst sınıra ulaşıldı",
    refusedBelowBar: "çıtanın altında",
    noSessionYet: "Cihazınızdan henüz oturum yok",
    sessionToday: "Cihazınızdan oturum: bugün",
    sessionDaysAgo: "Cihazınızdan oturum: {} gün önce",
    tProbeEveryBetween5And240: "Kontrol aralığı 5 ile 240 dakika arasında olmalı",
    tProbeSettleBetween0And240: "İlk kontrolden önceki bekleme 0 ile 240 dakika arasında olmalı",
    tGateAllowanceBetween1And1440: "Alıştırma yapmadan önceki süre 1 ile 1440 dakika arasında olmalı",
    tGateNeedsABar: "Kapıyı açacak bir eşik belirleyin — soru, alıştırma dakikası veya ikisi",
    tProbeNameInvalid: "Program, Nestwatch klasöründeki bir dosya adıdır, yol değil",
    min: "dk",
    pair: "Eşleştir",
    remove: "Kaldır",
    cancel: "İptal",
    orTypeThisAddressInto: "Ya da bu adresi telefonun tarayıcısına yazın:",
    done: "Bitti",
    noIntegrationsInstalledYet: "Henüz entegrasyon kurulmadı.",
    refresh: "Yenile",
    couldnTReachTheService: "Servise ulaşılamadı, bu yüzden bekleyen bir şey olup olmadığı bilinmiyor. Bu, istek yok demek değildir — Yenile'yi deneyin ya da Nestwatch'ın çalıştığını kontrol edin.",
    time: "Saat",
    minutes: "Dakika",
    approve: "Onayla",
    deny: "Reddet",
    minutesToGive: "Verilecek süre",
    approveAddsPcTime: "Onaylamak dakikaları tek bir uygulamaya değil, bütün bilgisayara ekler. Tek bir uygulamaya ya da gruba daha fazla süre vermek için, bugünkü ekran süresinde onun altındaki “Bugün daha fazla” düğmelerini kullanın.",
    timeCodes: "Süre kodları",
    generateAOneTimeCode: "N dakika değerinde tek kullanımlık bir kod oluşturup verin — siz yokken bile çocuğunuzun sayfasında kullanılabilir.",
    childSPage: "Çocuğun sayfası:",
    copyLink: "Bağlantıyı kopyala",
    code: "Kod",
    created: "Oluşturuldu",
    copy: "Kopyala",
    noActiveCodes: "Etkin kod yok.",
    recentAccess: "Son erişimler",
    loginsAndActionsOnThis: "Bu bilgisayardaki girişler ve işlemler, en yenisi önce. Tanımadığınız bir girişe dikkat edin.",
    event: "Olay",
    source: "Kaynak",
    noEventsYet: "Henüz olay yok",
    download: "İndir",
    enforcementMayNotHaveBeen: "⚠ Uygulama çalışmıyor olabilir — aşağıdaki günler sakin değil, eksik olabilir.",
    historyFrom: "Şu tarihten itibaren geçmiş",
    dayByDayNewestFirst: "Gün gün (en yeni önce)",
    date: "Tarih",
    inTheBrowser: "Tarayıcıda",
    usageHistory: "Kullanım geçmişi",
    screenTimeAndEnforcementEvents: "Ekran süresi ve uygulama olayları, en yenisi önce.",
    detail: "Ayrıntı",
    trustedClock: "Güvenilir saat",
    reAnchorTheClock: "Saati yeniden sabitle",
    theChildSLanguage: "Çocuğunuzun dili",
    whichLanguageYourChildS: "Çocuğunuzun kendi sayfasının ve ekranındaki geri sayım uyarılarının hangi dili kullanacağı. Yukarıdaki pano dilinden ayrıdır; o sizindir ve bu cihazda saklanır.",
    couldnTReadTheCurrent: "Mevcut ayar okunamadı.",
    settingsBackup: "Ayar yedeği",
    yourCurfewLimitsAppRules: "Yatma vaktiniz, sınırlarınız, uygulama kurallarınız, rutinleriniz ve çocuğunuzun dili — saklayabileceğiniz tek bir dosya olarak. İçinde parola ya da bu makineye dair bir şey yoktur, bu yüzden başka bir bilgisayara geri yüklemek güvenlidir.",
    downloadSettings: "Ayarları indir",
    restoringReplacesYourCurfewLimits: "Geri yükleme; yatma vaktinizi, sınırlarınızı, kurallarınızı ve rutinlerinizi değiştirir. Parolanızı, bağlantı noktasını ya da güvenilir saati asla değiştirmez.",
    changePassword: "Parolayı değiştir",
    updateTheControlPasswordWithout: "Yeniden kurmadan denetim parolasını güncelleyin.",
    current: "Mevcut",
    new: "Yeni",
    releases: "sürüm",
    thisIsTheLatestRelease: "✓ Bu en son sürüm.",
    whatChanged: "neler değişti",
    this: "bu",
    closeApp: "Uygulama kapatılsın mı?",
    shutDownThisPc: "Bu bilgisayar kapatılsın mı?",
    theMachineWillPowerOff: "Makine birkaç saniye içinde kapanacak.",
    fullscreen: "⛶ Tam ekran",
    close: "✕ Kapat",
    escOrClickTheBackdrop: "Kapatmak için Esc'e basın ya da dışına tıklayın",
  
    tSchedNeedsBothTimes: "Bir program hem başlangıç hem bitiş saati ister",
    tClockReAnchoredTo: "Saat {} olarak yeniden sabitlendi.",
    tCodeCopied: "Kod kopyalandı",
    tCopyFailedSelectManually: "Kopyalanamadı — elle seçin",
    tCouldNotApplyRoutine: "Rutin uygulanamadı",
    tCouldNotChangePassword: "Parola değiştirilemedi",
    tCouldNotCreatePairingLink: "Eşleştirme bağlantısı oluşturulamadı",
    tCouldNotDeleteRoutine: "Rutin silinemedi",
    tCouldNotExtendBedtime: "Yatma vakti uzatılamadı",
    tCouldNotGenerateACode: "Kod oluşturulamadı",
    tCouldNotGrantTime: "Süre verilemedi",
    tCouldNotRemoveIntegration: "Entegrasyon kaldırılamadı",
    tCouldNotSaveCurfew: "Yatma vakti kaydedilemedi",
    tCouldNotSaveIntegration: "Entegrasyon kaydedilemedi",
    tCouldNotSaveRoutine: "Rutin kaydedilemedi",
    tCouldNotSaveRules: "Kurallar kaydedilemedi",
    tCouldNotSignDeviceOut: "O cihazın oturumu kapatılamadı",
    tCouldNotUpdateRequest: "İstek güncellenemedi",
    tCouldntChangeLanguage: "Dil değiştirilemedi.",
    tCouldntCopySelectLink: "Kopyalanamadı — bağlantıyı elle seçin",
    tCouldntReAnchorClock: "Saat yeniden sabitlenemedi.",
    tCouldntReachServer: "Sunucuya ulaşılamadı.",
    tCurfewSaved: "Yatma vakti kaydedildi",
    tCurrentPasswordWrong: "Mevcut parola yanlış",
    tEnterARoutineName: "Bir rutin adı girin",
    tFailedLoadAccessLog: "Erişim günlüğü yüklenemedi",
    tFailedLoadIntegrations: "Entegrasyonlar yüklenemedi",
    tFailedLoadCodes: "Tek kullanımlık kodlar yüklenemedi",
    tFailedLoadProcesses: "Süreçler yüklenemedi",
    tFailedLoadRoutines: "Rutinler yüklenemedi",
    tFailedLoadTimeRequests: "Süre istekleri yüklenemedi",
    tFailedLoadUsageHistory: "Kullanım geçmişi yüklenemedi",
    tKillRequestFailed: "Kapatma isteği başarısız",
    tLinkCopied: "Bağlantı kopyalandı",
    tLockRequestFailed: "Kilitleme isteği başarısız",
    tMinutesBetween1And240: "Dakika 1 ile 240 arasında olmalı",
    tPasswordChanged: "Parola değiştirildi",
    tPasswordRequestFailed: "Parola isteği başarısız",
    tRequestFailed: "İstek başarısız",
    tRequestNoLongerWaiting: "Bu istek artık yanıt beklemiyor",
    tRulesSaved: "Kurallar kaydedildi",
    tSaveRequestFailed: "Kaydetme isteği başarısız",
    tScreenshotFailed: "Ekran görüntüsü alınamadı",
    tSettingsRestored: "Ayarlar geri yüklendi",
    tSettingsNotRestored: "Ayarlar geri yüklenmedi",
    tShutdownRequestFailed: "Kapatma isteği başarısız",
    tSignedOut: "{} oturumu kapatıldı",
    tConfirmSignOut: "{} oturumu kapatılsın mı?",
    tSignOutCurrentDevice: "Bu, şu anda kullandığınız cihaz. Oturumunuz kapatılacak ve giriş sayfasına yönlendirileceksiniz.",
    tSignOutOtherDevice: "O cihazın yeniden giriş yapması, bir uygulamaysa yeniden eşleştirilmesi gerekecek.",
    tConfirmReAnchor: "Ekran süresi ve yatma vakti bu bilgisayarın geçerli saat dilimine yeniden sabitlensin mi?\n\nBunu yalnızca bilgisayar gerçekten başka bir saat dilimine taşındıysa yapın. Saat dilimi başka bir nedenle değiştiyse, bu işlem o değişikliği doğru kabul eder.",
    tConfirmRemoveIntegration: "\"{}\" kaldırılsın mı?\n\nArtık süre ekleyemez ve bu listeden kaybolur. İstediğiniz zaman yeniden kurabilirsiniz — ancak bugün zaten süre vermişse, yeniden kurmak bugünün bonusunu ikinci kez vermez.",
    tRemovedIntegration: "\"{}\" kaldırıldı",
    tConfirmRulesLock: "Bugün {} dakika kullanıldı ve yeni sınır {} dakika; kaydetmek bugünü sınırın üstüne çıkarır: bilgisayar {} saniyelik bir uyarının ardından kilitlenir ve önce 15, 5 ya da 1 dakika uyarısı gelmez.\n\nYine de kaydedilsin mi?",
    tConfirmRulesShutdown: "Bugün {} dakika kullanıldı ve yeni sınır {} dakika; kaydetmek bugünü sınırın üstüne çıkarır: bilgisayar {} saniyelik bir uyarının ardından kapanır ve önce 15, 5 ya da 1 dakika uyarısı gelmez.\n\nYine de kaydedilsin mi?",
    tConfirmClosesNow: "Kaydetmek {} şimdi kapatır: bugün her biri yeni sınırından daha uzun süre kullanıldı ve önceden uyarı yapılmadan kapatılır.",
    tClosesNowItem: "{} ({} / {} dk)",
    tSaveAnyway: "Yine de kaydedilsin mi?",
    tConfirmRestoreSettings: "Ayarlar {} dosyasından geri yüklensin mi?\n\nBu, yatma vaktinizi, günlük sınırları, uygulama kurallarını ve rutinleri değiştirir. Parolanız, bağlantı noktası ve güvenilir saat olduğu gibi kalır.",
    tSavedRoutine: "\"{}\" rutini kaydedildi",
    tAppliedRoutine: "\"{}\" uygulandı",
    tDeletedRoutine: "\"{}\" rutini silindi",
    tClosedApp: "{} kapatıldı",
    tCouldNotCloseApp: "{} kapatılamadı",
    tBedtimePushedBack: "Yatma vakti {} dk ertelendi",
    backToNormalBedtime: "Normale dön",
    tBedtimeBackToNormal: "Yatma vakti yeniden normal — on beş dakikalık uyarıyı yine alacak.",
    tCouldNotUndoBedtime: "Daha geç yatma geri alınamadı",
    tGrantedMinutes: "+{} dk verildi",
    tAppExtraGranted: "{}: bugün +{} dk",
    stillCloses: "{} yine de {} dk içinde kapanacak. Kendi sınırı var.",
    staysClosed: "{} bugün kapalı kalacak. Kendi sınırı doldu.",
    tSavedButRoutineRuns: "“{}” rutini şu anda çalışıyor; bu sınırlar rutin bitince başlar. Şimdi daha fazla süre vermek için “{}” düğmelerini kullanın.",
    tMinLeft: "{} dk kaldı",
    tLimitMinLeft: "{}: {} dk kaldı",
    tTodaysExtraTakenBack: "{}: normal sınıra döndü",
    tCouldNotTakeBack: "Ek süre geri alınamadı",
    tConfirmTakeBackCloses: "Bugünkü ek süreyi geri almak {} uygulamasını şimdi kapatır: bugün {} dk kullanıldı, normal sınır {} dk. Yine de geri alınsın mı?",
    tCodeWorth: "Kod {} = {} dk",
    tChildPageIsNow: "Çocuğun sayfası artık {}.",
    // The Activity card (Day / Week / Month).
    tFailedLoadScreenTime: "Etkinlik raporu yüklenemedi",
    actOther: "Diğer",
    actAppsNotRecorded: "Uygulamalar kaydedilmedi",
    actNotMeasured: "Ölçülmedi",
    actLimitLine: "Günlük sınır",
    actOverLimit: "Sınır aşıldı",
    actBarNotMeasured: "{}: ölçülmedi — bilgisayar kapalıydı ya da nestwatch çalışmıyordu",
    actBarAppsNotRecorded: "{}: hangi uygulamaları kullandığı kaydedilmedi",
    actBarApp: "{}, {}",
    actBarDay: "{}: {}",
    actBarOfLimit: "{} (sınır {})",
    actBarOverLimit: "{} (sınır {}) — sınır aşıldı",
    actWithNoApps: "{} — hangi uygulamaları kullandığı kaydedilmedi",
    actLessDay: "Önceki güne göre %{} daha az",
    actLessWeek: "Önceki haftaya göre günde %{} daha az",
    actLessMonth: "Önceki aya göre günde %{} daha az",
    actMoreDay: "Önceki güne göre %{} daha fazla",
    actMoreWeek: "Önceki haftaya göre günde %{} daha fazla",
    actMoreMonth: "Önceki aya göre günde %{} daha fazla",
    actSameDay: "Önceki günle aynı",
    actSameWeek: "Önceki haftayla aynı günlük ortalama",
    actSameMonth: "Önceki ayla aynı günlük ortalama",
    actTotal: "Toplam {}",
    actDailyAvg: "Günlük ortalama {}",
    actShowAllApps: "{} uygulamanın tümünü göster",
    actAppNotUsed: "Bu dönemde kullanılmadı",
    actAppNoUseRecorded: "Bu dönemde kayıtlı kullanım yok",
    actAppTotal: "Toplam {}",
    actAppTotalAvg: "Toplam {}, günde ortalama {}",
    actOpenTime: "Sınırına sayılan süre: {}",
    actNothingDay: "Bu gün hiçbir şey kaydedilmedi — bilgisayar kapalıydı ya da bu gün nestwatch geçmişinin başlangıcından önce.",
    actNothingWeek: "Bu hafta hiçbir şey kaydedilmedi — bilgisayar kapalıydı ya da bu hafta nestwatch geçmişinin başlangıcından önce.",
    actNothingMonth: "Bu ay hiçbir şey kaydedilmedi — bilgisayar kapalıydı ya da bu ay nestwatch geçmişinin başlangıcından önce.",
    actNoFocusPastDay: "Bu gün hangi uygulamaları kullandığı kaydedilmedi.",
    actNoFocusWeek: "Bu hafta hangi uygulamaları kullandığı kaydedilmedi.",
    actNoFocusMonth: "Bu ay hangi uygulamaları kullandığı kaydedilmedi.",
    actNewDay: "Bu gün yeni: {}",
    actNewWeek: "Bu hafta yeni: {}",
    actNewMonth: "Bu ay yeni: {}",
    actOneApp: "1 uygulama",
    actNApps: "{} uygulama",
    actNAppsShowing: "{} uygulama, en çok kullanılan {} tanesi gösteriliyor",
    actQuietDay: "Kontrol edildi — bu gün yeni bir şey yok, {} ile karşılaştırıldı",
    actQuietWeek: "Kontrol edildi — bu hafta yeni bir şey yok, {} ile karşılaştırıldı",
    actQuietMonth: "Kontrol edildi — bu ay yeni bir şey yok, {} ile karşılaştırıldı",
    actOneEarlierDay: "önceki 1 gün",
    actNEarlierDays: "önceki {} gün",
    actFirstSeenAgainst: "{} ile karşılaştırıldı",
    actFirstSeenStopped: "Yeni uygulama algılama çalışmayı durdurdu: karşılaştırılacak çok fazla farklı program adı var. Normal kullanımda bu sayıya ulaşılmaz, bu yüzden bu bilgisayarda nelerin çalıştığına bakmaya değer.",
    // The Activity card's page text.
    activity: "Etkinlik",
    actPeriodChoice: "Bir gün, bir hafta ya da bir ay göster",
    actDay: "Gün",
    actWeek: "Hafta",
    actMonth: "Ay",
    actPrevious: "Önceki dönem",
    actNext: "Sonraki dönem",
    actToday: "Bugün",
    actDownloadTitle: "Bu kurulumun hâlâ sakladığı her günü JSON dosyası olarak indir",
    actHoursChart: "Bu günün her saatindeki ekran süresi (dakika)",
    actNoHours: "Bu gün, nestwatch saatleri tutmaya başlamadan önce kaydedildi; bu yüzden saat saat grafik yok.",
    actDaysChart: "Günlük ekran süresi; açmak için bir gün seçin",
    actSeeItsWeek: "Haftasını gör",
    actShowEveryApp: "Tüm uygulamaları göster",
    actAppsHeading: "Uygulamalar ({})",
    actHowToRead: "Her çubuk, günlük sınıra sayılan süredir. Renkler, biri klavyenin başındayken hangi uygulamanın önde olduğunu gösterir; diğer uygulamalar ve önde hiçbir uygulamanın olmadığı süre Diğer'e girer. O günü açmak için bir çubuk, yalnızca onu görmek için bir uygulama seçin.",
    evMaintenanceRefused: "Bilgisayarda yanlış parola ({})",
    evRecoveryCodeUsed: "Bilgisayarda kurtarma kodu kullanıldı ({})",
    evPasswordReset: "Bilgisayarda parola sıfırlandı; tüm cihazların oturumu kapatıldı",
    evProtectionUnlocked: "Bilgisayarda hizmetin kilidi açıldı",
    evLockRestored: "Hizmet kilidi kaldırılmıştı; hizmet başlarken yeniden kilitlendi",
    thisPc: "Bu bilgisayar",
  },
};

// Recent access rows the PC itself writes — the password gate on `install`, `uninstall` and
// `unlock`, the recovery code, a password reset, `unlock` itself, and the lock the service put back
// at start-up — and the string that names each. They carry no address, because nobody reached
// them over the network: the source column says "This PC" for them, and "—" stays for a row that
// should have had an address and did not. Every other event keeps its tag, as before.
const LOCAL_EVENT_KEYS = {
  maintenance_refused: "evMaintenanceRefused",
  recovery_code_used: "evRecoveryCodeUsed",
  password_reset: "evPasswordReset",
  protection_unlocked: "evProtectionUnlocked",
  lock_restored: "evLockRestored",
};
// Stryker restore all
// Register the component under a name Alpine can look up.
//
// `x-data="app()"` worked with the standard build because that build evaluates the attribute as
// JavaScript, where `app` is a global. The CSP build reaches no globals at all -- that is the point
// of it -- so the component is handed over by name instead, and the markup says `x-data="app"`.
// Guarded like `applyTheme` above, and for the same reason: this file is also evaluated by the
// tests, in a `vm` context with no `document`. An unguarded call here throws while the file is
// being read, so *every* test fails at once with a ReferenceError that names none of them.
if (typeof document !== "undefined") {
  document.addEventListener("alpine:init", () => {
    Alpine.data("app", app);
  });
}

// Game portals, recognised from a page title alone.
//
// Module scope, built once: `gamePortal` is called twice per row by the template (once to decide
// whether to show the badge, once to fill it) across up to `MAX_PAGES` rows, and regex literals in
// a function body are re-created on every call.
//
// Word boundaries, not substrings, and brand tokens, never the word "games". A false positive is
// worse than a miss because the parent acts on it -- \b keeps "poki" from matching "Pokimane", and
// nothing here matches a news headline about games.
//
// Most-specific first: "Roblox - now.gg" is now.gg, because the interesting fact is that Roblox is
// being played *through a browser*, which is how a blocked native app gets dodged.
const GAME_PORTALS = [
  [/\bnow\.gg\b/, "now.gg"],
  [/\bcrazygames\b/, "CrazyGames"],
  [/\bcoolmath\b/, "Coolmath Games"],
  [/\bpoki\b/, "Poki"],
  [/\bminiclip\b/, "Miniclip"],
  [/\bkongregate\b/, "Kongregate"],
  [/\bitch\.io\b/, "itch.io"],
  [/\barmor games\b/, "Armor Games"],
  [/\baddicting ?games\b/, "Addicting Games"],
  [/\bgame ?jolt\b/, "Game Jolt"],
  [/\bsilvergames\b/, "Silvergames"],
  [/\by8\.com\b/, "Y8"],
  [/\bfriv\b/, "Friv"],
  [/\blagged\.com\b/, "Lagged"],
  [/\broblox\b/, "Roblox"],
];

// The screen-time report before anything has been fetched.
//
// One definition, called from both the initial state and `resetSessionData`. It was written out
// twice, and a field added to the report reached one copy and not the other — so a sign-out left
// the new arrays holding the previous session's values while everything beside them reset. Shape
// duplicated in two places is the same defect `resetSessionData` exists to prevent, one level down.
function emptyScreentime() {
  return {
    // `null` until a report has loaded: the card names no period, and the arrows have nothing to
    // step from.
    period: null,
    from: null,
    to: null,
    prev_from: null,
    prev_to: null,
    includes_today: false,
    days: [],
    total_mins: 0,
    measured_days: 0,
    daily_avg_mins: null,
    prev_daily_avg_mins: null,
    change_pct: null,
    app_totals: [],
    focus_totals: [],
    page_totals: [],
    group_totals: [],
    // `null` rather than an empty object: the server returns null when it cannot answer honestly,
    // and that is a different state from "checked, nothing new". Collapsing them would make a
    // working check look like a broken one on the first day the watcher ran.
    first_seen: null,
    // `null` until a report has loaded, which is what `stHistoryLabel` reads to stay silent
    // rather than render the word "undefined" where a date belongs.
    history_from: null,
  };
}

function app() {
  return {
    theme: readTheme(),
    // This device's dashboard language. Reactive: `t()` reads it, so setting it re-renders every
    // string on the page — including the ones inside `x-for` lists, which a one-shot DOM swap
    // would have missed.
    lang: readLang(),
    languages: [
      { key: "en", label: "English" },
      { key: "nl", label: "Nederlands" },
      { key: "tr", label: "Türkçe" },
    ],
    // Sun and moon carry light and dark without a word. "Follow device" has no icon anyone reads
    // reliably, so it keeps a word — the alternative is a monitor glyph that says "computer", not
    // "match whatever this one is set to".
    //
    // Every one of them carries `aria-label` *and* `title`: a bare glyph names itself to nobody,
    // which is the same gap the unlabelled curfew switch had. The title is the sighted half.
    themeOptions: [
      { key: "auto", glyph: "Auto", label: "Follow this device's setting" },
      { key: "light", glyph: "\u2600\uFE0F", label: "Light" },
      { key: "dark", glyph: "\u{1F319}", label: "Dark" },
    ],
    // What language the CHILD's surfaces speak. Not the parent's dashboard, which stays English.
    //
    // Deliberately absent from `resetSessionData`, for the reason recorded there about `rules` and
    // `curfew`: it describes the machine rather than the session, it is the same for whoever signs
    // in next, and it drives a control — blanking it would flash an unselected row and then a
    // saved-looking one.
    childLanguage: null,
    languageOptions: [
      { key: "en", label: "English" },
      { key: "nl", label: "Nederlands" },
      { key: "tr", label: "Türkçe" },
    ],
    authed: null,
    busy: false,
    password: "",
    loginError: "",
    processes: [],
    loadingProcs: false,
    shotUrl: null,
    loadingShot: false,
    autoRefresh: false,
    // When the frame on screen was captured (epoch ms), and whether the last live attempt failed.
    // Together these are what make a stalled live view distinguishable from a child sitting still:
    // without them a stopped service, a signed-out child or a wedged helper all leave the last good
    // picture up with the toggle still on, and nothing on the page ever says so.
    shotAt: null,
    shotStale: false,
    // Which tier produced the frame currently on screen, so `openShotFull` can tell whether it
    // already has a sharp one. `null` before the first capture.
    shotTier: null,
    // Re-read once a second so "updated 4s ago" counts up on its own rather than only when a new
    // frame lands — the case that matters is precisely the one where no new frame is landing.
    now: Date.now(),
    _shotTimer: null,
    _shotBusy: false,
    // Which capture is the current one. Incremented on every start; a reply whose generation
    // is no longer the newest has been superseded and must not touch shared state.
    _shotGen: 0,
    _clockTimer: null,
    // Aborts the in-flight capture when Live is switched off or the session ends. Without it a
    // capture started at second 0 still assigns `shotUrl` when it returns, up to 15s after the
    // parent turned the live view off — a picture arriving after the switch says stop.
    _shotAbort: null,
    _pollTimer: null,
    _pollMs: 60000,
    _events: null,
    // How often the live view asks for a frame. Chosen by the parent from `refreshOptions`; 5s is
    // the default rather than the 3s this shipped with, because every tick spawns a helper in the
    // child's session and 3s was both the most expensive setting available and the only one.
    _refreshMs: 5000,
    // Offered cadences. Slower is cheaper on the child's machine, and nothing here needs to be
    // fast: the point is noticing what someone is doing, not watching them type.
    refreshOptions: [
      { ms: 2000, label: "2s" },
      { ms: 5000, label: "5s" },
      { ms: 15000, label: "15s" },
    ],
    // Live view stops itself after this long. `document.hidden` already covers a backgrounded tab,
    // but a tab left *visible* on a second monitor casts all day, and the parent who opened it to
    // glance at one thing has long since walked away.
    _liveMaxMs: 15 * 60 * 1000,
    _liveUntil: 0,
    killTarget: null,
    confirmShutdown: false,
    shotFull: false,
    curfew: { enabled: false, start: "22:00", end: "07:00", warn_secs: 60, windows: [] },
    savingCurfew: false,
    // The seven weekday boxes, defined once here rather than built in the markup.
    //
    // `short` is two characters, not one. `d[0]` rendered M T W T F S S — Tuesday and Thursday both
    // "T", Saturday and Sunday both "S", four of seven ambiguous, at the smallest size the design
    // has, on the phone this product is meant to be used from. Order was the only thing telling
    // them apart. `full` is the accessible name: that single letter was also the whole of what a
    // screen reader announced, so "T, checkbox, checked" named no day at all.
    dayOptions: [
      { key: "mon", short: "Mo", full: "Monday" },
      { key: "tue", short: "Tu", full: "Tuesday" },
      { key: "wed", short: "We", full: "Wednesday" },
      { key: "thu", short: "Th", full: "Thursday" },
      { key: "fri", short: "Fr", full: "Friday" },
      { key: "sat", short: "Sa", full: "Saturday" },
      { key: "sun", short: "Su", full: "Sunday" },
    ],
    rules: { enabled: true, daily_budget_mins: 0, budget_by_weekday: null, blocklist: [], app_limits: {}, app_groups: [], warn_secs: 60, budget_action: "lock" },
    // The schedule attached to the routine currently being saved.
    //
    // One window, deliberately, where the server accepts several: a homework hour is one window,
    // and the shape a parent can hold in their head on a phone is one row of controls rather than
    // an add/remove list they also have to reason about. A hand-edited config with more still
    // works — `Config::rules_at` reads them all — so this is a narrower editor, not a narrower
    // feature.
    //
    // Empty `start`/`end` means "no schedule", which is what makes Save behave exactly as it
    // always has unless the parent fills these in.
    newRoutineWindow: { start: "", end: "", days: {} },
    appLimitRows: [],
    // What each blocklist entry or per-app limit reaches now, by the text typed; see `previewName`.
    nameMatches: {},
    groupRows: [],
    savingRules: false,
    routines: [],
    loadingRoutines: false,
    newRoutineName: "",
    savingRoutine: false,
    // Installed integrations, as { name: { enabled, minutes } }. An integration is a provider
    // that may push earned bonus time — StudyGo is the first. See docs/PLUGIN-SYSTEM.md for why
    // this is data the parent toggles rather than code the service loads.
    providers: {},
    providerRows: [],
    // The parent's own words, on their way to his screen. `messageDelivered` is tri-state: null
    // until something has been sent, then true or false. One field rather than two, and no
    // translated sentence held in state — a stored sentence would still be in the old language
    // after `setLang`, which re-renders everything else.
    messageText: "",
    sendingMessage: false,
    messageDelivered: null,
    loadingProviders: false,
    savingProvider: false,
    // Signed-in devices (O77). An array straight from the server, already sorted newest-first, so
    // unlike `providers` there is no second `*Rows` projection to keep in step — nothing in this
    // card is bound two ways.
    sessions: [],
    loadingSessions: false,
    // Whether `sessions` is an answer or just an initial value. An empty list means "nothing is
    // signed in"; an empty list that was never fetched means nothing at all, and the Integrations
    // card below states one of those out loud. Kept separate from `sessions.length` because that
    // is the one thing the two states have in common.
    sessionsLoaded: false,
    // `null` until figures actually arrive — the card is gated on that, so there is no second flag
    // to keep in sync with this one. A zeroed literal here would be a lie the markup reads out as
    // measurement: "0 min used today" on a dashboard that may never have reached the service.
    // Same shape, and the same reason, as `foreground::Feed`'s `Option<Sample>` on the Rust side,
    // and the same rule the six other panels already follow (their own emptiness is the signal).
    today: null,
    loadingToday: false,
    // Whether the first /api/usage/today attempt has finished, succeeded or not. A *separate*
    // question from whether it arrived, and not derivable from `today`: this one is what makes the
    // staleness warning reachable after a failure, where `today` is still null. See
    // isEnforcerStale, which treats a missing age as stale.
    todayAsked: false,
    grantingExtra: false,
    grantingAppExtra: false,
    // Tonight's bedtime extension: `null` when none is running, else "HH:MM" from the server.
    // Held separately from `curfew` because the curfew form is a draft the parent edits and saves,
    // and this is not a setting they edit — it is state the server owns.
    curfewUntil: null,
    extendingCurfew: false,
    _lastPerDay: null, // remembers the per-day array while single-limit mode is active
    audit: [],
    loadingAudit: false,
    usage: [],
    loadingUsage: false,
    screentime: emptyScreentime(),
    loadingScreentime: false,
    // The card's newest request, so an answer knows whether another has been made since.
    _actAsk: null,
    // The Activity card: which tab, which date in it (`null` is the period holding today), which
    // app is shown alone (`null` for all of them), and whether the app list is opened past ten.
    actPeriod: readActPeriod(),
    actDate: null,
    actApp: null,
    actShowAll: false,
    // `null` until an answer arrives, never `[]`. An empty array is a *fact* — the child has asked
    // for nothing — and the card is hidden on it. A failed fetch is not that fact, and the two used
    // to be the same value: on any error the card and its badge both vanished, leaving a dashboard
    // that looked exactly like a quiet evening. See `showRequests`.
    timeRequests: null,
    // Whether the first attempt has finished, succeeded or not. Without it the "unknown" state
    // renders for the few hundred milliseconds before the first response and the card flashes a
    // failure notice on every page load — the same trade `todayAsked` exists to make.
    requestsAsked: false,
    // The amount a parent picked for a waiting request, by its id. Not on the row itself, because the
    // list is read again every minute and brings new rows, and the choice would go back with them.
    chosenMinutes: {},
    codes: [],
    loadingCodes: false,
    newCodeMins: 30,
    issuingCode: false,
    policyFile: null,
    policyMsg: "",
    restoringPolicy: false,
    pwCurrent: "",
    pwNew: "",
    savingPw: false,
    toasts: [],
    // What still closes after more time was given: the minutes given and the limits that would end
    // before they are used, or null. See `checkStillCloses`.
    closing: null,
    version: "",
    latestVersion: "",
    latestUrl: "",
    updateState: "",
    updateError: "",
    checkingUpdate: false,

    async init() {
      try {
        const r = await fetch("/session");
        const j = await r.json();
        this.authed = !!j.authenticated;
        // The build running on the monitored PC. Displayed only -- nothing here goes
        // looking for a newer one, because that would mean this machine reaching out.
        this.version = j.version || "";
      } catch {
        this.authed = false;
      }
      if (this.authed) this.loadAll();
    },

    // Load every dashboard panel — used by both init() and a fresh login() so the two
    // entry points can't drift.
    loadAll() {
      this.loadProcesses();
      this.loadCurfew();
      this.loadLanguage();
      this.loadRules();
      this.loadRoutines();
      this.loadProviders();
      this.loadToday();
      this.loadAudit();
      this.loadUsage();
      this.loadScreentime();
      this.loadTimeRequests();
      this.loadCodes();
      this.startPolling();
    },

    // Keep the live-changing panels (today's usage, pending requests, and the Activity card while
    // its period holds today) fresh without a manual refresh. Two small JSON GETs a minute, and the
    // activity report — which reads the history, about 35 ms on the server — only while it can
    // still change. Stops itself once logged out.
    startPolling() {
      this.stopPolling();
      this._pollTimer = setInterval(() => {
        if (!this.authed) { this.stopPolling(); return; }
        if (document.hidden) return; // skip fetches while the tab is backgrounded
        this.loadToday();
        this.loadTimeRequests();
        if (this.screentime.includes_today) this.loadScreentime();
      }, this._pollMs);
      this.startEvents();
    },

    // Listen for "something changed" and refetch immediately.
    //
    // The poll above stays exactly as it was. This is a hint, not a channel: the server sends a tag
    // naming which endpoint went stale and nothing else, and these handlers call the same loaders
    // the timer calls. So a dropped connection, a sleeping phone, or a browser that never opened
    // one costs a slower refresh and never a wrong number — which is what makes it safe to add a
    // second path to the same data at all.
    //
    // `EventSource` reconnects by itself, with its own backoff, and `connect-src 'self'` already
    // permits it. Closed on sign-out with everything else, or a signed-out tab would hold an
    // authenticated stream open.
    startEvents() {
      this.stopEvents();
      if (typeof EventSource === "undefined") return; // no stream, just the poll
      try {
        const es = new EventSource("/api/events");
        this._events = es;
        es.addEventListener("requests", () => this.loadTimeRequests());
        es.addEventListener("usage", () => this.loadToday());
        // Sent when this client fell behind and tags were dropped. Refetch both rather than guess
        // which one was missed.
        es.addEventListener("all", () => { this.loadToday(); this.loadTimeRequests(); });
      } catch {
        this._events = null;
      }
    },

    stopEvents() {
      if (this._events) { this._events.close(); this._events = null; }
    },

    stopPolling() {
      if (this._pollTimer) { clearInterval(this._pollTimer); this._pollTimer = null; }
      this.stopEvents();
    },

    // Re-record the trusted clock against this machine's current time zone.
    //
    // Confirmed first, and the wording matters: doing this while the child has *just* changed the
    // zone would launder their tamper into the trusted state. The parent is the only one who knows
    // which of the two happened, so this asks them rather than guessing.
    async reAnchorClock() {
      if (!confirm(this.t("tConfirmReAnchor"))) return;
      try {
        const r = await fetch("/api/re-anchor", { method: "POST" });
        if (r.ok) {
          const j = await r.json();
          this.toast(this.tf("tClockReAnchoredTo", j.zone || j.offset_mins + " min"), "success");
        } else {
          this.toast(this.t("tCouldntReAnchorClock"), "error");
        }
      } catch {
        this.toast(this.t("tCouldntReachServer"), "error");
      }
    },

    // Which language the child's page and their desktop warnings use.
    async loadLanguage() {
      try {
        const r = await fetch("/api/language");
        if (r.ok) this.childLanguage = (await r.json()).language;
      } catch {}
    },

    // Change it. Optimistic only after the server agrees: a selector that moves and then silently
    // reverts on the next load is worse than one that pauses, because the parent walks away
    // believing the child's page changed.
    async setChildLanguage(tag) {
      if (tag === this.childLanguage) return;
      try {
        const r = await this.postJSON("/api/language", { language: tag });
        if (r.ok) {
          this.childLanguage = (await r.json()).language;
          this.toast(this.tf("tChildPageIsNow", this.languageLabel(tag)), "success");
        } else {
          this.toast(this.t("tCouldntChangeLanguage"), "error");
        }
      } catch {
        this.toast(this.t("tCouldntReachServer"), "error");
      }
    },

    // The human name for a tag, for the confirmation. Falls back to the tag so an option added to
    // the server before this list still reads as something rather than "undefined".
    // One dashboard string, in this device's language.
    //
    // Falls back to English per KEY rather than per table, so a table missing one entry shows
    // English there instead of a blank element — an empty label reads as a broken page, and the
    // failure this most needs to survive is a translation landing one string short. The final
    // fallback is the key itself, which is deliberately ugly: it is a bug, and it should look
    // like one rather than like an empty card.
    t(key) {
      const table = UI[this.lang];
      if (table && typeof table[key] === "string") return table[key];
      if (typeof UI.en[key] === "string") return UI.en[key];
      return key;
    },

    // One dashboard string with a value dropped into it.
    //
    // A `{}` placeholder rather than concatenation at the call site, because word order is not a
    // constant across languages: "Signed out <device>" puts the subject last in English and Dutch
    // and FIRST in Turkish ("<device> oturumu kapatıldı"). A prefix-plus-variable call site can
    // only ever produce the English order, so the sentence would have been subtly wrong in one
    // language with nothing to catch it.
    //
    // Several values fill several `{}` in order, so a sentence with two numbers in it ("Code {} =
    // {} min") is one table entry each language can reorder, rather than three fragments glued
    // together at the call site.
    tf(key, ...values) {
      return values.reduce((text, value) => text.replace("{}", value), this.t(key));
    },

    // An audit row's event, named. The PC's own rows get a sentence in this device's language,
    // with the command they came from where there is one; every other row keeps its tag.
    auditLabel(e) {
      const key = LOCAL_EVENT_KEYS[e.event];
      return key ? this.tf(key, e.command || "?") : e.event;
    },

    // Where an audit row came from: its address, "This PC" for the rows the PC writes itself, and
    // "—" for a row that should have had an address and did not.
    auditSource(e) {
      return e.src_ip || (LOCAL_EVENT_KEYS[e.event] ? this.t("thisPc") : "—");
    },

    // Switch the dashboard's language and remember it on this device only.
    //
    // Never sent to the server: `config.language` is the CHILD's, a property of the install, and
    // writing this one there would let a parent changing their own console language silently
    // change what their child is told. Guarded like the theme setter — storage can be blocked,
    // and the page must still switch for this session.
    setLang(tag) {
      if (this.languages.findIndex((l) => l.key === tag) < 0) return;
      this.lang = tag;
      try {
        if (tag === "en") localStorage.removeItem(LANG_KEY);
        else localStorage.setItem(LANG_KEY, tag);
      } catch {
        // Preference not persisted; the page is still in the language they asked for.
      }
      applyLangAttr(tag);
    },

    languageLabel(tag) {
      const o = this.languageOptions.find((x) => x.key === tag);
      return o ? o.label : tag;
    },

    async loadCurfew() {
      try {
        const r = await fetch("/api/curfew");
        if (r.ok) {
          this.curfew = await r.json();
          if (!this.curfew.windows) this.curfew.windows = [];
          // Lift the extension out of the draft the form binds to, and render it only while it
          // is still in the future — a stale instant means the extension has already run out and
          // bedtime is back on, which the label must not keep claiming otherwise.
          const until = this.curfew.extra_until;
          this.curfewUntil =
            until && new Date(until) > new Date()
              // 24-hour, matching the `<input type="time">` fields directly above it. Locale
              // default would render "11:29 PM" under a form showing "22:00", which reads as two
              // different clocks on one card.
              ? new Date(until).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false })
              : null;
        }
      } catch {}
    },

    // Which days a window actually applies on, as words.
    //
    // The rule this surfaces is a real inversion. `Days::includes` treats an all-false selector as
    // *every* day — correct for the data model, since an omitted `days` field has to mean "daily" —
    // but the markup offers seven live checkboxes, so a parent can clear them all. The natural
    // reading of that gesture is "no days"; the effect is the opposite. Clearing the last box while
    // exempting a weekend gives a machine that shuts down on exactly the two evenings you meant to
    // spare.
    //
    // It was disclosed in the faintest text on the card, below the whole set of windows, and it
    // never changed when a box was cleared. This says what the window will do, beside the window,
    // as it changes — state the parent can see instead of a rule they must recall.
    // Whether this window runs past midnight, from the two times as typed.
    //
    // `HH:MM` strings compare lexicographically in the same order as the times they name, so this
    // needs no parsing — the server's `is_within` makes the identical comparison on `NaiveTime`.
    // An equal pair is an EMPTY window, never a 24-hour one, which is the server's rule too.
    windowCrossesMidnight(w) {
      return !!w && typeof w.start === "string" && typeof w.end === "string" && w.start > w.end;
    },

    // What this window will actually do, in words, updating as the boxes change.
    //
    // The "into the next morning" half is not decoration. A window of Friday 22:00–07:00 reads as
    // "Friday night", and until it was fixed the enforcer applied the day selector to whatever day
    // it happened to be evaluating — so it shut the machine down on Friday MORNING and left the
    // small hours of Saturday alone. The fix attributes the window to the night it opens on; this
    // line is what tells the parent that is what they are getting, at the moment they choose it,
    // rather than leaving them to discover it from a shutdown.
    windowDayLabel(w) {
      const on = this.dayOptions.filter((d) => w.days && w.days[d.key]);
      const crosses = this.windowCrossesMidnight(w);
      if (on.length === 0 || on.length === this.dayOptions.length) {
        return crosses ? "Applies: every day, ending the next morning" : "Applies: every day";
      }
      const names = on.map((d) => d.full.slice(0, 3)).join(", ");
      if (!crosses) return "Applies: " + names;
      // Name the morning it ends on, but only when one day is selected — with several, "ending the
      // next morning" is the honest summary and listing every pair would be a wall of text.
      if (on.length === 1) {
        const i = this.dayOptions.findIndex((d) => d.key === on[0].key);
        const next = this.dayOptions[(i + 1) % this.dayOptions.length];
        return "Applies: " + names + " night, ending " + next.full.slice(0, 3) + " morning";
      }
      return "Applies: " + names + ", each ending the next morning";
    },

    // True when the window applies daily *because nothing is ticked*, rather than because all seven
    // are. Same outcome, very different intent, and only the first is worth drawing attention to.
    windowDaysImplicit(w) {
      return !this.dayOptions.some((d) => w.days && w.days[d.key]);
    },

    addWindow() {
      this.curfew.windows.push({
        start: "22:00",
        end: "07:00",
        days: { mon: false, tue: false, wed: false, thu: false, fri: false, sat: false, sun: false },
      });
    },

    removeWindow(i) {
      this.curfew.windows.splice(i, 1);
    },

    async saveCurfew() {
      this.savingCurfew = true;
      try {
        const r = await this.postJSON("/api/curfew", this.curfew);
        if (r.ok) {
          this.toast(this.t("tCurfewSaved"), "success");
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotSaveCurfew")), "error");
        } else {
          this.toast(this.t("tCouldNotSaveCurfew"), "error");
        }
      } catch {
        this.toast(this.t("tSaveRequestFailed"), "error");
      } finally {
        this.savingCurfew = false;
      }
    },

    async loadRules() {
      try {
        const r = await fetch("/api/rules");
        if (r.ok) {
          this.rules = await r.json();
          if (!this.rules.blocklist) this.rules.blocklist = [];
          if (!this.rules.app_limits) this.rules.app_limits = {};
          if (!this.rules.app_groups) this.rules.app_groups = [];
          // Expand the app_limits map into editable rows.
          this.appLimitRows = Object.entries(this.rules.app_limits)
            .map(([name, mins]) => ({ name, mins }));
          // Expand groups into editable rows (apps shown as a comma-separated string).
          this.groupRows = this.rules.app_groups.map((g) => ({
            name: g.name,
            appsText: (g.apps || []).join(", "),
            wordsText: (g.words || []).join(", "),
            limit_mins: g.limit_mins,
            // The server's last answer for this row's words; see `previewWords`.
            preview: null,
          }));
          // Drop any stashed per-day array so a later per-day toggle reflects THESE rules,
          // not a stale array from before (e.g. after applying a routine).
          this._lastPerDay = null;
        }
      } catch {}
    },

    // Switch between one everyday limit and a per-weekday array. Toggling on restores the
    // last per-day array if there is one (so an accidental off→on round-trip doesn't wipe a
    // weekend config), otherwise seeds all 7 days from the current everyday value.
    togglePerDay(on) {
      if (on) {
        const base = this.rules.daily_budget_mins || 0;
        this.rules.budget_by_weekday = this._lastPerDay || [base, base, base, base, base, base, base];
      } else {
        this._lastPerDay = this.rules.budget_by_weekday ? [...this.rules.budget_by_weekday] : null;
        this.rules.budget_by_weekday = null;
      }
    },

    // Is anything actually configured to enforce? Mirrors `Rules::has_targets()` on the
    // server — deliberately just that half, not the pause toggle, which the caller composes
    // separately to get the three-state badge. Those three states are `Rules::tick_mode` on
    // the server: StandDown / Measure / Enforce, matching Paused / Nothing set up yet /
    // Enforcing here.
    //
    // Reads the live form rows (not the last-saved `rules`) so the badge reacts as soon as
    // the parent types a limit, not only after Save. That's why this can't just be a field
    // on `GET /api/rules`.
    anyRulesSet() {
      const budget =
        Number(this.rules.daily_budget_mins) > 0 ||
        (Array.isArray(this.rules.budget_by_weekday) &&
          this.rules.budget_by_weekday.some((d) => Number(d) > 0));
      const blocked = (this.rules.blocklist || []).some((b) => (b || "").trim());
      const limits = (this.appLimitRows || []).some(
        (r) => (r.name || "").trim() && Number(r.mins) > 0,
      );
      const groups = (this.groupRows || []).some(
        (g) =>
          ((g.appsText || "").trim() || this.groupWordList(g.wordsText).length) &&
          Number(g.limit_mins) > 0,
      );
      return budget || blocked || limits || groups;
    },

    // A group's words as typed, one per comma. Commas only — unlike the apps field, a space does not
    // split, so `Roblox Studio` stays one entry the server refuses rather than becoming `roblox` and
    // a much broader `studio`. Normalising and refusing are the server's: this keeps no copy of them.
    groupWordList(text) {
      return String(text || "").split(",").map((w) => w.trim()).filter(Boolean);
    },

    // Ask the server which of the child's running programs a group's words would match, for the
    // line under the field. It answers with the enforcer's own rule on the real owner snapshot,
    // sparing the same Windows, Nestwatch and check programs, so the line cannot promise more or
    // less than the rule does. The answer is kept with the words it was for, so a line never
    // describes words that have since changed — and a field focused again with the same words is
    // not asked again, since each answer is a walk of every process on the child's PC.
    async previewWords(group) {
      const words = this.groupWordList(group.wordsText);
      if (!words.length) {
        group.preview = null;
        return;
      }
      const known = group.preview;
      if (known && known.for === group.wordsText && Array.isArray(known.programs)) return;
      const asked = group.wordsText;
      try {
        const r = await this.postJSON("/api/rules/words-preview", { words });
        const body = r.ok ? await r.json() : null;
        group.preview = { for: asked, programs: body ? body.programs : null };
      } catch {
        group.preview = { for: asked, programs: null };
      }
    },

    // The line under a group's words. Empty unless the server answered for exactly these words:
    // no answer, a failed one, or `null` — the server could not tell whose programs are whose —
    // must not read as "nothing matches", which is the answer a parent would act on.
    wordPreviewText(group) {
      const p = group.preview;
      if (!p || p.for !== group.wordsText || !Array.isArray(p.programs)) return "";
      return p.programs.length
        ? this.tf("runningNowWithWords", p.programs.join(", "))
        : this.t("nothingRunningMatches");
    },

    // Ask the server what a blocklist entry or per-app limit reaches now, for the line under it. The
    // enforcer's own reading of the name (`words::app_name`: no `*` is one program, a `*` opens an
    // end) on the real owner snapshot, so the line cannot promise more or less than the rule does.
    // That line is what shows a parent that "Roblox" is not `RobloxPlayerBeta.exe`. Kept by the text
    // typed, so a name focused again is not asked again; a failed answer is asked again.
    async previewName(text) {
      const name = this.nameKey(text);
      if (!name || Array.isArray(this.nameMatches[name])) return;
      let programs = null;
      try {
        const r = await this.postJSON("/api/rules/words-preview", { names: [name] });
        if (r.ok) programs = (await r.json()).programs;
      } catch {}
      this.nameMatches = Object.assign({}, this.nameMatches, {
        [name]: Array.isArray(programs) ? programs : null,
      });
    },

    // A name as the cache keeps it: as typed, without the spaces around it. A row not yet typed into
    // is the empty name, which nothing is asked about.
    nameKey(text) {
      return typeof text === "string" ? text.trim() : "";
    },

    // The line under a blocklist entry or per-app limit. Empty without an answer for exactly this
    // text: no answer, or `null` — the server could not tell whose programs are whose — must not
    // read as "reaches nothing", which is the answer a parent would act on.
    nameMatchText(text) {
      const programs = this.nameMatches[this.nameKey(text)];
      if (!Array.isArray(programs)) return "";
      return programs.length ? this.tf("reachesNow", programs.join(", ")) : this.t("reachesNothingNow");
    },

    // Absolute URL of the child's page, so it can be copied and sent verbatim.
    askUrl() {
      return `${location.origin}/ask`;
    },

    async copyAskUrl() {
      try {
        await navigator.clipboard.writeText(this.askUrl());
        this.toast(this.t("tLinkCopied"));
      } catch {
        this.toast(this.t("tCouldntCopySelectLink"), "error");
      }
    },

    // Fold the editable rows (per-app limits, blocklist, groups) back into `this.rules`.
    // Shared by Save and Save-as-routine so both capture exactly the on-screen settings.
    collapseRules() {
      this.rules.app_limits = {};
      for (const row of this.appLimitRows) {
        const name = (row.name || "").trim();
        if (name) this.rules.app_limits[name] = row.mins || 0;
      }
      this.rules.blocklist = this.rules.blocklist.map((b) => b.trim()).filter(Boolean);
      // Split each group's apps on commas/whitespace and its words on commas only (see
      // `groupWordList`); drop groups with neither. Words are sent as typed: the server refuses an
      // unusable one with a message naming it, which tells the parent more than dropping it here.
      this.rules.app_groups = this.groupRows
        .map((g) => ({
          name: (g.name || "").trim(),
          apps: (g.appsText || "").split(/[,\s]+/).map((a) => a.trim()).filter(Boolean),
          words: this.groupWordList(g.wordsText),
          limit_mins: g.limit_mins || 0,
        }))
        .filter((g) => g.name && (g.apps.length || g.words.length));
    },

    async saveRules() {
      // Asked before anything moves, so declining leaves the form exactly as the parent left it.
      if (!(await this.rulesSaveConfirmed())) return;
      this.savingRules = true;
      this.collapseRules();
      try {
        const r = await this.postJSON("/api/rules", this.rules);
        if (r.ok) {
          this.toast(this.t("tRulesSaved"), "success");
          this.loadToday(); // keep the Today card (budget/paused badge) in sync
          const j = await r.json().catch(() => ({}));
          if (j.routine) {
            const button = this.t("addBonusTimeToday").replace(":", "");
            this.toast(this.tf("tSavedButRoutineRuns", j.routine, button), "warning", this._limitNoteMs);
          } else if (j.gained_mins > 0) {
            // A limit switched off gains the whole day; an hour is as far ahead as is worth a word.
            this.checkStillCloses(Math.min(j.gained_mins, 60));
          }
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotSaveRules")), "error");
        } else {
          this.toast(this.t("tCouldNotSaveRules"), "error");
        }
      } catch {
        this.toast(this.t("tSaveRequestFailed"), "error");
      } finally {
        this.savingRules = false;
      }
    },

    // Whether to go ahead with a save, having asked the server what it would do to today.
    //
    // Fails open on purpose: a preview that errors or cannot be reached answers "go ahead", because
    // the save is the authority and a broken question must never be the reason a parent's change
    // does not land. A 400 is left for the save itself to report, with the server's reason.
    async rulesSaveConfirmed() {
      let preview;
      try {
        const r = await this.postJSON("/api/rules/preview", this.rules);
        if (!r.ok) return true;
        preview = await r.json();
      } catch {
        return true;
      }
      const consequence = this.rulesConsequence(preview);
      return !consequence || confirm(consequence);
    },

    // The sentence to confirm before saving rules, or "" when the save changes nothing the child
    // would notice right now. Pure, so the decision is testable without a server.
    //
    // Two things are worth interrupting the parent for, and only when the save is what does them.
    // A lock or a shutdown — warn-only shows a notice and takes nothing away — when today was not
    // over before the change. And a per-app limit or group that the save leaves already used up
    // (`closes_now`): a limit set after the play counts the day's play, so its programs are closed
    // at the next check with no warning, which is right and should still not be a surprise.
    rulesConsequence(p) {
      if (!p) return "";
      let lock = "";
      if (p.over && !p.was_over) {
        if (p.action === "lock") lock = this.tf("tConfirmRulesLock", p.used_mins, p.budget_mins, p.warn_secs);
        if (p.action === "shutdown") lock = this.tf("tConfirmRulesShutdown", p.used_mins, p.budget_mins, p.warn_secs);
      }
      const closes = (p.closes_now || []).map((c) => this.tf("tClosesNowItem", c.name, c.used_mins, c.limit_mins));
      if (!closes.length) return lock;
      // The lock sentence already ends by asking; without one, the question is asked once here.
      return this.tf("tConfirmClosesNow", closes.join(", ")) + "\n\n" + (lock || this.t("tSaveAnyway"));
    },

    loadRoutines() {
      return this.loadList("/api/routines", "routines", "loadingRoutines", this.t("tFailedLoadRoutines"));
    },

    // The schedule to send with a save: one window, or none.
    //
    // Both times or neither. A half-filled row is the parent mid-typing, and sending it would
    // either be rejected by `validate_windows` as an invalid time or — worse, if the blank one
    // parsed — save a window that means something nobody asked for.
    routineScheduleToSave() {
      const w = this.newRoutineWindow;
      if (!w.start || !w.end) return [];
      return [{ start: w.start, end: w.end, days: w.days }];
    },

    // What a saved routine's schedule does, in words. Reuses `windowDayLabel` rather than
    // restating the day rules: that function already knows a window belongs to the night it opens
    // on, which took a measured bug to get right and must not be described twice.
    routineScheduleLabel(r) {
      if (!r.schedule || r.schedule.length === 0) return "";
      const w = r.schedule[0];
      const more = r.schedule.length > 1 ? " +" + (r.schedule.length - 1) + " more" : "";
      return w.start + "–" + w.end + " · " + this.windowDayLabel(w).replace("Applies: ", "") + more;
    },

    async saveRoutine() {
      const name = (this.newRoutineName || "").trim();
      if (!name) { this.toast(this.t("tEnterARoutineName"), "error"); return; }
      const w = this.newRoutineWindow;
      // Caught here rather than at the server so the message names the box that is empty. The
      // server still rejects a malformed window — this is the friendly half, not the only half.
      if ((w.start && !w.end) || (!w.start && w.end)) {
        this.toast(this.t("tSchedNeedsBothTimes"), "error");
        return;
      }
      this.savingRoutine = true;
      this.collapseRules();
      try {
        const r = await this.postJSON("/api/routines", { name, rules: this.rules, schedule: this.routineScheduleToSave() });
        if (r.ok) {
          this.toast(this.tf("tSavedRoutine", name), "success");
          this.newRoutineName = "";
          this.newRoutineWindow = { start: "", end: "", days: {} };
          this.loadRoutines();
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotSaveRoutine")), "error");
        } else {
          this.toast(this.t("tCouldNotSaveRoutine"), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.savingRoutine = false;
      }
    },

    async applyRoutine(name) {
      try {
        const r = await fetch(`/api/routines/${encodeURIComponent(name)}/apply`, { method: "POST" });
        if (r.ok) {
          this.toast(this.tf("tAppliedRoutine", name), "success");
          this.loadRules();
          this.loadToday();
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotApplyRoutine")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      }
    },

    async deleteRoutine(name) {
      try {
        const r = await fetch(`/api/routines/${encodeURIComponent(name)}/delete`, { method: "POST" });
        if (r.ok) {
          this.toast(this.tf("tDeletedRoutine", name), "success");
          this.loadRoutines();
        } else {
          this.toast(this.t("tCouldNotDeleteRoutine"), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      }
    },

    // --- Signed-in devices (O77) -------------------------------------------------------
    //
    // The card exists so a lost phone costs one revocation instead of a password rotation that
    // signs out every device in the house. The server sends a *handle*, never a session id: the
    // id is a live credential and this list is rendered into the page.
    async loadSessions() {
      const answered = await this.loadList(
        "/api/sessions", "sessions", "loadingSessions", "Failed to load devices",
      );
      if (answered) this.sessionsLoaded = true;
    },

    // Load the first time the card is opened, not on page load.
    //
    // `loadAll` fires twelve requests at sign-in. Deferring the collapsed cards among them was
    // measured and declined (`DECLINED-OPTIONS.md`, raised as `O88`): they cost little, and the
    // change needs a DOM test. This card is the one place deferring is free: it is collapsed by
    // default, nothing else reads `sessions`, and it is consulted only when a parent has a reason
    // to. Adding it to `loadAll` would have made a thirteenth request for a card most visits never
    // open.
    // Now reached from the Integrations card as well, which needs the same list to say what a
    // provider is paired to. Guarded on `sessionsLoaded` rather than on `sessions.length`: under
    // the old guard a household with genuinely nothing signed in re-fetched on every open, and —
    // more to the point — the two cards would each have paid for the same list.
    loadSessionsOnce() {
      if (this.sessionsLoaded || this.loadingSessions) return;
      this.loadSessions();
    },

    // A short, best-effort name for a device, from the user agent it announced.
    //
    // **Deliberately shallow, and the raw string is always shown beside it.** User-agent sniffing
    // is unreliable by nature, and the cost of a wrong guess here is a parent revoking the wrong
    // device — so the guess is a convenience and the truth stays visible. Anything unrecognised
    // says so rather than inventing a name.
    deviceLabel(ua) {
      if (!ua) return "Unknown device";
      const platform =
        ua.indexOf("iPhone") >= 0 ? "iPhone" :
        ua.indexOf("iPad") >= 0 ? "iPad" :
        ua.indexOf("Android") >= 0 ? "Android" :
        ua.indexOf("Macintosh") >= 0 ? "Mac" :
        ua.indexOf("Windows") >= 0 ? "Windows PC" :
        ua.indexOf("Linux") >= 0 ? "Linux" : "";
      // Order matters: Edge and Chrome both contain "Chrome", and Safari appears in both.
      const browser =
        ua.indexOf("Edg/") >= 0 ? "Edge" :
        ua.indexOf("Firefox/") >= 0 ? "Firefox" :
        ua.indexOf("Chrome/") >= 0 ? "Chrome" :
        ua.indexOf("Safari/") >= 0 ? "Safari" : "";
      if (platform && browser) return browser + " on " + platform;
      if (platform) return platform;
      if (browser) return browser;
      return "Unknown device";
    },

    // What this credential may do, in the parent's words rather than the wire's.
    scopeLabel(scope) {
      if (!scope) return "Older sign-in \u2014 sign in again";
      if (scope.kind === "integration") return "App: " + scope.source;
      return "Full dashboard access";
    },

    // Revoke one device. The confirm names what is being signed out and, when it is this browser,
    // says so plainly — that is the one revocation a parent would regret doing by accident.
    async revokeSession(row) {
      const who = this.deviceLabel(row.user_agent);
      // Two literal `t()` calls rather than one with a ternary key: the key-usage guard reads
      // keys off the call site, and a computed key hides both from it.
      const warning = row.current ? this.t("tSignOutCurrentDevice") : this.t("tSignOutOtherDevice");
      if (!confirm(this.tf("tConfirmSignOut", who) + "\n\n" + warning)) return;
      try {
        const r = await fetch("/api/sessions/" + encodeURIComponent(row.handle) + "/revoke", { method: "POST" });
        if (r.ok) {
          const body = await r.json().catch(() => ({}));
          if (body.was_current) {
            // Signed ourselves out: the dashboard has no session left, so send the page to the
            // login screen rather than re-rendering cards that will all 401.
            location.reload();
            return;
          }
          this.toast(this.tf("tSignedOut", who), "success");
          this.loadSessions();
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotSignDeviceOut")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      }
    },

    // --- Minting a pairing from the card (`F7`) ------------------------------------------------
    //
    // Which provider row is mid-pairing, the password being re-entered for it, and what came back.
    // One set of fields rather than per-row state: a parent pairs one integration at a time, and
    // per-row state would keep a password alive on a row they navigated away from.
    pairingFor: null,
    pairPassword: "",
    pairResult: null,
    pairingBusy: false,

    startPairing(name) {
      this.pairingFor = name;
      this.pairPassword = "";
      this.pairResult = null;
    },

    // Closing the panel is opening it on no row: the two differ only in which row is active, and
    // the password and the minted link must be dropped either way. Delegating rather than
    // repeating them means a fifth field added to this group cannot be cleared on one path and
    // left behind on the other.
    cancelPairing() {
      this.startPairing(null);
    },

    // Ask the server to mint a link, re-sending the password for this action alone.
    //
    // The password is cleared on every path out — success, refusal, and network failure. A field
    // that kept it would leave the parent's password sitting in a live Alpine component for as
    // long as the tab stays open, which is the opposite of what re-asking for it is *for*.
    async confirmPairing() {
      const name = this.pairingFor;
      if (!name || this.pairingBusy) return;
      this.pairingBusy = true;
      const password = this.pairPassword;
      this.pairPassword = "";
      try {
        const r = await this.postJSON(
          "/api/providers/" + encodeURIComponent(name) + "/pair",
          { password },
        );
        if (r.ok) {
          this.pairResult = await r.json();
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotCreatePairingLink")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.pairingBusy = false;
      }
    },

    // The QR as an <img> source rather than markup.
    //
    // The server sends SVG source, and the obvious way to show it is `x-html`. This app has no
    // `x-html` anywhere, and a QR is a poor reason to introduce the first one: a data URI renders
    // the identical picture through `img-src 'self' blob: data:`, which the CSP already allows,
    // and an <img> cannot execute whatever it is handed.
    qrDataUri(svg) {
      if (!svg) return "";
      return "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);
    },

    // "15 minutes", from the server's number. The client must not own this threshold — the server
    // decides when the token dies, and a hard-coded 15 here would keep saying so after a change.
    pairExpiryLabel(secs) {
      if (typeof secs !== "number" || secs <= 0) return "";
      const mins = Math.round(secs / 60);
      return mins === 1 ? "1 minute" : mins + " minutes";
    },

    // --- The join (`F6`) ---------------------------------------------------------------------
    //
    // Both halves of "StudyGo: on, 25 min, paired to one phone" were already on this page, in two
    // cards that did not know about each other: the registry entry in *Integrations*, the
    // credential in *Signed-in devices*. A provider is an entry **plus** the credential bound to
    // it, and every finding in the seam report was a consequence of those being two objects that
    // share a string. This is that sentence, rendered.
    //
    // No new endpoint and no new data — `/api/sessions` already carries `scope.source`.
    pairedDevices(name) {
      return this.sessions.filter(
        (s) => s.scope && s.scope.kind === "integration" && s.scope.source === name,
      );
    },

    // What to say under a provider's name, or "" to say nothing.
    //
    // **Silence until the list has actually been fetched.** `sessions` starts `[]`, so a summary
    // computed from length alone would tell a parent "not paired to anything yet" about a
    // perfectly good pairing, purely because this card happened to render first. That is the same
    // absent-versus-empty mistake `loadList` documents one screen down, and the same one
    // `remaining_mins: null` exists to prevent on the server.
    pairingSummary(name) {
      if (!this.sessionsLoaded) return "";
      const paired = this.pairedDevices(name);
      if (paired.length === 0) return "Not paired to any device yet";
      return "Paired to " + paired.map((s) => this.deviceLabel(s.user_agent)).join(", ");
    },

    // Whether the last message reached his screen, as a sentence. Built at render time from the
    // language table rather than stored, so switching language re-translates it.
    messageStatus() {
      if (this.messageDelivered === null) return "";
      // Two plain `t()` calls rather than one with a computed key. The key-usage guard reads the
      // literal inside `t(` and cannot see a key assembled at runtime, so a ternary *inside* the
      // call makes both keys look unused — which is exactly the drift that guard is for, and it
      // said so the first time this was written the other way.
      if (this.messageDelivered) return this.t("tMessageShown");
      return this.t("tMessageNotShown");
    },

    // How much room is left in the box, so a parent is not surprised by the cap mid-sentence.
    // The bound matches `api::MAX_MESSAGE_CHARS`, and `maxlength` on the textarea enforces it —
    // this only reports it.
    messageLeft() {
      return this.tf("tCharactersLeft", MAX_MESSAGE_CHARS - this.messageText.length);
    },

    // Put what the parent typed on the child's screen, and say whether it got there.
    //
    // The answer carries `delivered` because "nobody is signed in" and "he ignored it" look
    // identical from here otherwise, and only one of them is worth sending again. The box is
    // cleared only on a delivered message: if it did not land, the words are still there to send
    // once he is back.
    async sendMessage() {
      const text = this.messageText.trim();
      if (!text || this.sendingMessage) return;
      this.sendingMessage = true;
      this.messageDelivered = null;
      try {
        const r = await this.postJSON("/api/message", { text });
        if (r.ok) {
          const body = await r.json();
          this.messageDelivered = body.delivered === true;
          if (this.messageDelivered) this.messageText = "";
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotSendMessage")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.sendingMessage = false;
      }
    },

    async loadProviders() {
      await this.loadList("/api/providers", "providers", "loadingProviders", this.t("tFailedLoadIntegrations"));
      // The API returns an object keyed by name; the template iterates an array so each row is a
      // stable value `x-model` can bind two ways. Rebuilt on every load, the same shape and reason
      // as `appLimitRows`. Sorted so the order is the parent's to predict, not the map's.
      this.providerRows = Object.keys(this.providers || {}).sort().map((name) => ({
        name,
        enabled: this.providers[name].enabled,
        minutes: this.providers[name].minutes,
        // The server omits `daily_cap_mins` when there is no ceiling, and an empty string is what
        // a number input shows for "nothing". Keeping the two spellings apart matters on save:
        // "" is sent as an explicit null, which is how a ceiling is removed.
        cap: this.providers[name].daily_cap_mins === undefined ? "" : this.providers[name].daily_cap_mins,
        // snake_case on the wire, camelCase in the row, converted at both edges rather than in the
        // markup — a binding cannot rename a field, and `tier.minutes_practised` in a directive
        // would read as a typo the first time someone met it.
        tiers: (this.providers[name].tiers || []).map((t) => ({
          questions: t.questions,
          minutesPractised: t.minutes_practised,
          rewardMins: t.reward_mins,
        })),
        // The probe, flattened the same way: a blank name is "none", which is what the box shows
        // and what `saveProvider` turns back into an explicit null. The status and the session's
        // age are read-only and only ever present once something has happened.
        probeExe: this.providers[name].probe ? this.providers[name].probe.exe : "",
        probeEvery: this.providers[name].probe ? this.providers[name].probe.every_mins : 15,
        // Skipped on the wire when it is zero, like every other opt-in field here, so `undefined`
        // and `0` are the same answer: ask straight away.
        probeSettle: (this.providers[name].probe && this.providers[name].probe.first_check_after_mins) || 0,
        probeStatus: this.providers[name].probe_status || null,
        // Present only where a probe is named, and `null` there until the loop has reported. Kept
        // out of `probeStatus`: the failure this exists to show is a scheduler that died before
        // the first run, and then there is no `probeStatus` to hang it on.
        probeSchedulerAge: this.providers[name].probe_scheduler_age_secs ?? null,
        secretAt: this.providers[name].secret_at || null,
        // Absent means off, the way the server writes it: the field is skipped entirely unless a
        // household has switched it on, so `undefined` and `false` are the same answer here.
        remindEveryCheck: this.providers[name].remind_every_check === true,
        // The gate, flattened to camelCase like the tiers and the probe. `null` when the provider
        // has none, which is the common case and the shape `saveProvider` sends back to take one
        // off. The three numbers are kept beside it so the boxes have something to bind to even
        // before a parent switches the gate on.
        gate: this.providers[name].gate
          ? {
              allowanceMins: this.providers[name].gate.allowance_mins,
              questions: this.providers[name].gate.questions || 0,
              minutesPractised: this.providers[name].gate.minutes_practised || 0,
            }
          : null,
        gateOn: !!this.providers[name].gate,
        gateAllowance: this.providers[name].gate ? this.providers[name].gate.allowance_mins : 35,
        gateQuestions: this.providers[name].gate ? this.providers[name].gate.questions || 0 : 0,
        gateMinutes: this.providers[name].gate ? this.providers[name].gate.minutes_practised || 0 : 0,
      }));
    },

    // What a practice gate actually does to his day, in the totals a parent thinks in.
    //
    // A gate is a CEILING on the day, not a budget: the parent's daily limit stays theirs, and
    // this puts a lid on it until the bar is met. That is easy to state and easy to mis-picture,
    // because the two numbers a parent types — an allowance and a bar — never name either of the
    // days that result. So this names them: what he has while he is short, what a rung buys, and
    // what he gets once he has practised, which is simply his own limit back.
    //
    // Says nothing for a provider with no gate. A plain reward ladder adds time and takes none,
    // and the tier rows already say what each rung is worth; a sentence about "his day" there
    // would be describing a limit this integration has no part in.
    //
    // Not a validation. The one genuinely broken pair — a gate with no bar — is refused by the
    // server, so what is left here is only arithmetic whose consequence was invisible.
    gateTotals(row) {
      const gate = row.gate;
      if (!gate) return "";
      // Monday-first, matching `Rules::budget_by_weekday`; `Date.getDay()` is Sunday-first, and
      // the two disagreeing would misreport one day in seven rather than fail outright.
      const perDay = this.rules.budget_by_weekday;
      const base = Array.isArray(perDay) && perDay.length === 7
        ? Number(perDay[(new Date().getDay() + 6) % 7]) || 0
        : Number(this.rules.daily_budget_mins) || 0;
      // `base <= 0` is an unlimited day, which `Rules::effective_budget_mins` still gates — so
      // there is something to say, it just has no number on the far side.
      const normal = base > 0 ? this.tf("gateOnceMet", base) : this.t("gateOnceMetNoLimit");
      // Switched off, the ceiling is gone rather than merely satisfied — the parent's own day,
      // untouched, which is the property the whole ceiling model exists to keep.
      if (!row.enabled) {
        return base > 0 ? this.tf("gateOffDay", base) : this.t("gateOffDayNoLimit");
      }
      const allowance = Number(gate.allowanceMins) || 0;
      const parts = [this.tf("gateWhileShort", allowance)];
      // A rung extends the leash rather than adding to the day, so the middle number is the
      // allowance plus the best rung — and it is only worth printing while it is genuinely in
      // between. A rung worth more than the whole day would otherwise print a total the child can
      // never see, since the ceiling stops binding at his limit.
      const rungs = (row.tiers || []).map((tier) => Number(tier.rewardMins) || 0);
      const best = rungs.length ? Math.max(...rungs) : 0;
      if (best > 0 && (base <= 0 || allowance + best < base)) {
        parts.push(this.tf("gateAfterRungs", allowance + best));
      }
      parts.push(normal);
      return parts.join(" · ");
    },

    // A gate nothing on this PC checks. Only the phone's push can lift it, and a push that never
    // comes is indistinguishable from a child who has not practised — so unlike a gate with a
    // probe, an outage does NOT hand him his day back (`probe::providers_not_checking`). Empty
    // where that is not true: no gate, the provider switched off (the gate is then not in force),
    // or a probe named. Blank is "none" here for the same reason `saveProvider` trims it.
    gateUnchecked(row) {
      if (!row.gate || !row.enabled || String(row.probeExe || "").trim()) return "";
      return this.tf("gateUnchecked", Number(row.gate.allowanceMins) || 0);
    },

    // What the last check found and whether the phone's session is still there, in one line under
    // the row. Every fragment comes from the language tables: this is bound with `x-text`, and the
    // guard in app.test.js pins the set of methods allowed to assemble English at exactly the ones
    // that already do.
    probeSummary(row) {
      if (!row.probeExe) return "";
      const parts = [];
      // A gate in force changes what a failure here means. The household chose that a check which
      // cannot run LIFTS the gate — "we cannot tell" is not "he has not practised" — and the server
      // does it in exactly the two cases below (`probe::providers_not_checking`). So for a gated
      // provider "limits still apply" named a ceiling that was no longer being applied. Off, the
      // gate is not in force and there is nothing to lift.
      const gated = Boolean(row.gate) && Boolean(row.enabled);
      let lifted = false;
      // Leads the line, because it is the fact that decides what the rest of it means: a check
      // "at 16:00" reads as recent until you know nothing has looked since. `== null` rather than
      // a falsy test, so an age of 0 — stamped this second — is not read as never.
      const age = row.probeSchedulerAge;
      if (age == null) {
        // Never ticked is deliberately NOT a lift, matching the server: a heartbeat that was never
        // stamped is a process that has not started its loop, not a loop that has died.
        parts.push(this.t("probeChecksNotRunning"));
      } else if (age > PROBE_STALE_SECS) {
        lifted = gated;
        // Two literal calls rather than one with a chosen key: the key-usage guard in
        // `web/test/app.test.js` can only see a key that is written out.
        const mins = Math.round(age / 60);
        parts.push(gated ? this.tf("probeChecksStoppedGated", mins) : this.tf("probeChecksStopped", mins));
      }
      const status = row.probeStatus;
      if (!status) {
        parts.push(this.t("probeNotRunYet"));
      } else {
        const at = new Date(status.at);
        const hhmm = String(at.getHours()).padStart(2, "0") + ":" + String(at.getMinutes()).padStart(2, "0");
        parts.push(this.tf("probeCheckedAt", hhmm));
        if (typeof status.questions === "number") {
          parts.push(this.tf("probeQuestions", status.questions));
          parts.push(this.tf("probeMinutesPractised", status.minutes));
        }
        if (typeof status.granted === "number") {
          parts.push(this.tf("probeGranted", status.granted));
        } else if (status.refused) {
          const reasons = {
            already_granted_today: this.t("refusedAlreadyGranted"),
            daily_cap_reached: this.t("refusedDailyCap"),
            below_threshold: this.t("refusedBelowBar"),
          };
          parts.push(this.tf("probeRefused", reasons[status.refused] || status.refused));
        } else if (status.error) {
          parts.push(this.tf("probeError", status.error));
          lifted = lifted || gated;
        }
      }
      // Said once, after whichever failure caused it and before the session's age, which is about
      // whether the next check can work rather than about what this one did to his day.
      if (lifted) parts.push(this.tf("probeGateLifted", Number(row.gate.allowanceMins) || 0));
      if (!row.secretAt) {
        parts.push(this.t("noSessionYet"));
      } else {
        const days = Math.floor((Date.now() - new Date(row.secretAt).getTime()) / 86_400_000);
        parts.push(days < 1 ? this.t("sessionToday") : this.tf("sessionDaysAgo", days));
      }
      return parts.join(" · ");
    },

    // Persist one integration's on/off and reward. The upsert endpoint needs both fields, so a
    // change to either sends the whole row; `minutes` is read from the row `x-model.number` keeps
    // in step with the field.
    async saveProvider(row) {
      const mins = Number(row.minutes);
      if (!Number.isInteger(mins) || mins < 1 || mins > 240) {
        this.toast(this.t("tMinutesBetween1And240"), "error");
        this.loadProviders();
        return;
      }
      // The probe's own two rules, checked here so the parent reads the sentence rather than a
      // 400: a bare file name (the server refuses anything with a separator, a drive letter or
      // whitespace) and an interval the scheduler will honour.
      const probeExe = (row.probeExe || "").trim();
      if (probeExe) {
        if (/[\\/:\s]/.test(probeExe) || probeExe.startsWith(".")) {
          this.toast(this.t("tProbeNameInvalid"), "error");
          this.loadProviders();
          return;
        }
        const every = Number(row.probeEvery);
        if (!Number.isInteger(every) || every < 5 || every > 240) {
          this.toast(this.t("tProbeEveryBetween5And240"), "error");
          this.loadProviders();
          return;
        }
        // Zero is a real answer here — no settling period — so the floor is 0 rather than 1, and
        // that is the one thing separating this check from the one above it.
        const settle = Number(row.probeSettle);
        if (!Number.isInteger(settle) || settle < 0 || settle > 240) {
          this.toast(this.t("tProbeSettleBetween0And240"), "error");
          this.loadProviders();
          return;
        }
      }
      // The gate's own two rules, checked here so the parent reads a sentence rather than a 400.
      // The second is the one that matters: the server refuses a bar nothing can meet, because a
      // gate with no bar caps the child every day until somebody notices.
      if (row.gateOn) {
        const allowance = Number(row.gateAllowance);
        if (!Number.isInteger(allowance) || allowance < 1 || allowance > 1440) {
          this.toast(this.t("tGateAllowanceBetween1And1440"), "error");
          this.loadProviders();
          return;
        }
        if (!(Number(row.gateQuestions) > 0) && !(Number(row.gateMinutes) > 0)) {
          this.toast(this.t("tGateNeedsABar"), "error");
          this.loadProviders();
          return;
        }
      }
      this.savingProvider = true;
      try {
        // This client now knows about every field, so it round-trips all of them. The server's
        // "absent means unchanged" rule still guards clients that do not — and any field added
        // after today, which this one will omit until somebody teaches it.
        const body = { enabled: row.enabled, minutes: mins };
        body.daily_cap_mins = row.cap === "" || row.cap === null ? null : Number(row.cap);
        // A blank name is an explicit null, the way a blank ceiling is: it takes the probe off.
        body.probe = probeExe
          ? {
              exe: probeExe,
              every_mins: Number(row.probeEvery),
              first_check_after_mins: Number(row.probeSettle) || 0,
            }
          : null;
        // A switch has two positions, so this is sent as a plain boolean rather than the
        // null-clears dance the ceiling and the probe need.
        body.remind_every_check = row.remindEveryCheck === true;
        // Null clears it, exactly like the probe and the ceiling: a gate has to be removable
        // without a second route, and this is the field whose accidental clear hands a gated
        // child his whole day.
        body.gate = row.gateOn
          ? {
              allowance_mins: Number(row.gateAllowance),
              questions: Number(row.gateQuestions) || 0,
              minutes_practised: Number(row.gateMinutes) || 0,
            }
          : null;
        body.tiers = (row.tiers || []).map((t) => ({
          questions: Number(t.questions) || 0,
          minutes_practised: Number(t.minutesPractised) || 0,
          reward_mins: Number(t.rewardMins) || 0,
        }));
        const r = await this.postJSON(`/api/providers/${encodeURIComponent(row.name)}`, body);
        if (r.ok) {
          this.toast(row.enabled ? `${row.name} is on` : `${row.name} is off`, "success");
          this.loadProviders();
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotSaveIntegration")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.savingProvider = false;
      }
    },

    // Add a rung to a provider's ladder, with defaults the server will accept.
    //
    // Defaulted rather than blank on purpose. A tier asking for neither questions nor minutes is
    // refused by the server — correctly, since it could never be met — so an empty new row would
    // greet the parent with an error for having pressed Add. These defaults are a rule that works
    // on the way in, and every field is editable.
    addTier(row) {
      if (!row.tiers) row.tiers = [];
      if (row.tiers.length >= 4) return;
      row.tiers.push({ questions: 10, minutesPractised: 0, rewardMins: 15 });
      this.saveProvider(row);
    },

    // Drop a rung. Saved immediately, like every other control on this row, so the page never
    // shows a ladder the server does not have.
    removeTier(row, index) {
      row.tiers.splice(index, 1);
      this.saveProvider(row);
    },

    // Remove an integration outright, which the on/off toggle does not do: a disabled provider
    // still holds one of the registry's twelve slots and still sits in this list.
    //
    // The confirm is here for the non-obvious half, not the destructive half. Removing is
    // recoverable in one click, so by itself it would not warrant asking — `deleteRoutine` does
    // not. What warrants asking is that removing does NOT hand back today's bonus: the
    // once-per-day latch is deliberately kept when a provider is uninstalled, so that
    // remove-then-reinstall cannot be used to collect twice. A parent troubleshooting the
    // obvious way — take it out, put it back — would otherwise meet silence and no explanation.
    async removeProvider(name) {
      if (!confirm(this.tf("tConfirmRemoveIntegration", name))) return;
      try {
        const r = await fetch(`/api/providers/${encodeURIComponent(name)}/delete`, { method: "POST" });
        if (r.ok) {
          this.toast(this.tf("tRemovedIntegration", name), "success");
          this.loadProviders();
        } else {
          this.toast(await this.rejection(r, this.t("tCouldNotRemoveIntegration")), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      }
    },

    async login() {
      this.busy = true;
      this.loginError = "";
      try {
        const r = await this.postJSON("/login", { password: this.password });
        if (r.ok) {
          this.password = "";
          this.authed = true;
          this.loadAll();
        } else if (r.status === 429) {
          this.loginError = "Too many attempts — wait a minute and try again.";
        } else {
          this.loginError = "Incorrect password.";
        }
      } catch {
        this.loginError = "Could not reach the server.";
      } finally {
        this.busy = false;
      }
    },

    async logout() {
      this.stopAutoRefresh();
      this.stopPolling();
      await fetch("/logout", { method: "POST" });
      this.authed = false;
      if (this.shotUrl) { URL.revokeObjectURL(this.shotUrl); this.shotUrl = null; }
      // Forget everything the session fetched. Left set, the next sign-in shows the last one's
      // numbers as current until a fetch replaces them — and a window left open overnight makes
      // "current" mean yesterday. Clearing the data itself, not a flag about it, so there is one
      // thing to reset rather than two that must agree.
      //
      // This used to clear three fields and leave eight. `audit`, `usage`, `screentime`, `codes`,
      // `timeRequests`, `routines`, `rules` and `curfew` all survived a sign-out, so a second
      // person signing in on the same browser saw the first one's child. `resetSessionData` is one
      // place rather than clearing scattered across the callers — but it *is* still an inventory
      // that must be kept aligned with the state above, and its own doc says so. The alignment is
      // deliberate rather than fixed: the thirteen fields sit beside the comments explaining them
      // and beside their `loading*` partners, and hoisting them into a shared factory would buy one
      // inventory at the price of detaching every one of them from its reason.
      this.resetSessionData();
    },

    // Every field holding data fetched for a signed-in session, back to "nothing known".
    //
    // `null` where a later reader must tell "unknown" from "empty" (see `showRequests`), the empty
    // shape elsewhere. Anything added to the component that holds server data belongs here too —
    // the failure is silent, and shows up as a tab left open overnight presenting yesterday as now.
    //
    // `rules` and `curfew` are deliberately **not** reset. They describe the machine rather than the
    // session, they are the same for whoever signs in next, and they are bound to form inputs with
    // `x-model` — blanking them would flash empty fields and then a saved-looking form built from
    // defaults, which is a worse lie than a stale one.
    resetSessionData() {
      // Cleared with the rest: a chosen file outliving a sign-out would let the next person at
      // this browser restore a document they never picked.
      this.policyFile = null;
      this.policyMsg = "";
      this.processes = [];
      this.today = null;
      this.closing = null;
      this.todayAsked = false;
      this.timeRequests = null;
      this.chosenMinutes = {};
      this.requestsAsked = false;
      this.audit = [];
      this.usage = [];
      this.codes = [];
      this.routines = [];
      this.screentime = emptyScreentime();
      this.actDate = null;
      this.actApp = null;
      this.actShowAll = false;
      // The capture's own metadata. `shotUrl` is revoked by the caller (it owns a blob), but these
      // two describe it and would otherwise outlive it — leaving "updated 3s ago" under a picture
      // that has been cleared, or a stale-view warning on the login page.
      this.shotAt = null;
      this.shotTier = null;
      this.shotStale = false;
      // No frame, nothing to age. The clock now outlives the Live toggle, so this is the one place
      // that must stop it.
      this.stopShotClock();
      // The title outlives the component state, so a sign-out that left "(2) Nestwatch" up would
      // advertise the previous session's child from the login page.
      this.syncTitle();
    },

    loadProcesses() {
      return this.loadList("/api/processes", "processes", "loadingProcs", this.t("tFailedLoadProcesses"));
    },

    // Fetch one frame.
    //
    // `tier` is separate from `silent` because they answer different questions: `silent` is how
    // loudly a failure is reported, `tier` is how many pixels are asked for. They agree at every
    // call site today, but that is a fact about the call sites rather than a rule.
    // `live` is a third, separate question from `silent` and `tier`: *who asked*. Only the audit
    // reads it, and it must not be inferred from the other two. It happens to agree with `silent`
    // at every call site today, but that is a fact about the call sites -- the same trap that made
    // the server key its audit on `tier` and then break silently when the timer started asking for
    // full frames.
    async takeScreenshot(silent = false, tier = "full", live = false) {
      // Two callers, two rules. The live timer must never stack captures — the helper can take
      // ~15s while the timer fires as often as every 2s — so a silent tick skips while one is in
      // flight. A
      // person must never be ignored: their click IS the interaction, and the old shared guard
      // dropped it silently, with the button still looking enabled because `loadingShot` is only
      // set for non-silent captures. At a 15s worst case against the 5s default — 2s if the
      // parent picks it — that was the common case, not a race.
      if (this._shotBusy) {
        if (silent) return;
        // Supersede the frame in flight. This saves the DOWNLOAD — on the order of a megabyte at
        // full tier against ~25 KiB for a preview — and nothing else.
        //
        // Do NOT reach for the 20,641 KiB figure here. That is `control/mod.rs`'s measurement of
        // the same 4K frame as **PNG**, and this endpoint has served JPEG since the tiers landed;
        // the closest measured JPEG number is `Cargo.toml`'s 979 KiB at q70, and full tier encodes
        // at q90, so somewhat above that. The PNG figure is the memorable one in this codebase and
        // it is the wrong one for anything on the wire — it was cited here once already.
        //
        // `spawn_blocking` on the server is not cancelled when the connection
        // drops, so the helper it already started runs to completion and this click commissions a
        // SECOND desktop capture alongside it. Two concurrent captures is the price of not
        // dropping the click, and it is the deliberate trade: the click is the parent's, the frame
        // it supersedes is a timer's. It is also why the generation guard below exists as well as
        // this abort rather than instead of it — that first capture still finishes, and still
        // replies.
        if (this._shotAbort) this._shotAbort.abort();
      }
      const gen = ++this._shotGen;
      this._shotBusy = true;
      if (!silent) this.loadingShot = true;
      const ctrl = new AbortController();
      this._shotAbort = ctrl;
      try {
        const endpoint = "/api/screenshot?tier=" + tier + (live ? "&live=1" : "");
        const r = await fetch(endpoint, { signal: ctrl.signal });
        if (r.status === 401) {
          this.authed = false;
          this.stopAutoRefresh();
          // Release the frame this was holding. Nothing will replace it — the dashboard is on the
          // login screen now — and this was the one exit that did not revoke, where supersede,
          // replace and sign-out all do. It cost ~25 KiB when a frame was a preview; with the
          // full-size view open it is megabyte-scale, held for as long as the tab stays open.
          if (this.shotUrl) {
            URL.revokeObjectURL(this.shotUrl);
            this.shotUrl = null;
          }
          return;
        }
        if (!r.ok) throw new Error();
        const blob = await r.blob();
        // Superseded while in flight. Abort closes the connection, but a reply can still arrive
        // after a newer capture has started — the helper finished its work regardless. Letting it
        // land would replace a newer frame with an older one and mislabel the tier with it.
        //
        // Checked BEFORE `createObjectURL`, so the superseded path never mints a URL it has to
        // revoke on the next line. The blob itself is collected with the response.
        if (gen !== this._shotGen) return;
        const url = URL.createObjectURL(blob);
        if (this.shotUrl) URL.revokeObjectURL(this.shotUrl);
        this.shotUrl = url;
        this.shotAt = Date.now();
        // What the server says it served, not what was asked for. `ShotTier::from_arg` maps
        // unknown and absent alike to full, so a typo in the query string would otherwise
        // stream full frames on a two-second timer while this recorded "preview" -- and
        // `openShotFull` reads this value to decide whether the frame is already sharp.
        // Falls back to the request so an older service without the header still works.
        this.shotTier = (r.headers && r.headers.get("X-Shot-Tier")) || tier;
        this.shotStale = false;
        // There is a frame on screen now, so the age line under it needs a clock — whatever put
        // the frame there. See `startShotClock`.
        this.startShotClock();
      } catch (e) {
        // An abort is the parent switching Live off mid-capture. Nothing failed, so it must not
        // raise a toast or mark the picture stale.
        if (e && e.name === "AbortError") return;
        // A superseded capture's failure belongs to nobody: the parent is already watching a newer
        // one, so neither a toast nor a stale mark should come from it.
        if (gen !== this._shotGen) return;
        // A failed LIVE frame is the case this whole flag exists for. It used to be swallowed
        // entirely, so a stopped service, a signed-out child or a wedged helper all left the last
        // good picture on screen with the toggle still on, indefinitely.
        if (silent) this.shotStale = true;
        else this.toast(this.t("tScreenshotFailed"), "error");
      } finally {
        if (this._shotAbort === ctrl) this._shotAbort = null;
        // Only the current capture may release the shared flags. Without this a superseded reply
        // clears the spinner and the busy flag belonging to the capture that replaced it — which
        // is exactly the "dropped click traded for out-of-order frames" the naive fix produces.
        if (gen === this._shotGen) {
          if (!silent) this.loadingShot = false;
          this._shotBusy = false;
        }
      }
    },

    toggleAutoRefresh() {
      if (this.autoRefresh) this.startAutoRefresh();
      else this.stopAutoRefresh();
    },

    startAutoRefresh() {
      this.stopAutoRefresh(); // never stack two timers when the cadence changes mid-session
      this.autoRefresh = true;
      this.shotStale = false;
      this._liveUntil = Date.now() + this._liveMaxMs;
      // The first frame is full so switching Live on gives an immediately sharp picture and
      // surfaces a failure at once; every frame after it follows `liveTier()`.
      this.takeScreenshot();
      this._armShotTimer();
    },

    // Arm, or re-arm, the capture timer at the current cadence.
    //
    // Split out of `startAutoRefresh` because changing the cadence must not restage the session:
    // that path aborts the in-flight capture and commissions a **full-tier** one, so clicking
    // "15s" to make the live view cheaper bought the most expensive capture available.
    _armShotTimer() {
      if (this._shotTimer) clearInterval(this._shotTimer);
      this._shotTimer = setInterval(() => this._liveTick(), this._refreshMs);
    },

    // One tick of the live timer. A method rather than a closure so the decisions in it can be
    // tested; the interval callback that used to hold this body could not be reached from a test.
    _liveTick() {
      if (Date.now() > this._liveUntil) {
        this.stopAutoRefresh();
        return;
      }
      // A hidden tab is nobody watching, and a frame costs a whole helper process in the child's
      // session. The `typeof` guard is for the tests, which have no document.
      if (typeof document !== "undefined" && document.hidden) return;
      this.takeScreenshot(true, this.liveTier(), true);
    },

    // Which tier a live frame should be: the one the surface currently on screen needs.
    //
    // The tiers were introduced on an explicit promise -- a parent who wants to READ something can
    // still get a full-resolution frame. That held only while Live was OFF. With it on, the timer
    // overwrote the overlay's sharp frame within one refresh interval, and Live being on is exactly
    // the state a parent is in when they press Expand. The tier was being decided by *who asked for
    // the frame* when the property that matters is *which surface is displaying it*.
    //
    // The cost is real and deliberate, and larger than the obvious arithmetic suggests. Dividing
    // the measured numbers gives about thirty -- `Cargo.toml`'s 979 KiB against a ~25-32 KiB
    // preview -- but that 979 KiB was measured at **q70** and this tier encodes at `FULL_QUALITY`
    // (q90), so thirty is a floor rather than an estimate. The true multiple at q90 has not been
    // measured; do not quote one until it has. Either way this is the most expensive thing the
    // tool can be asked to do, and it is bounded three ways -- the
    // overlay is a transient state a person opened, `_liveUntil` still caps an unattended session,
    // and the cadence selector is on the card if the parent would rather trade rate for cost.
    //
    // The rejected alternative was giving the overlay its own buffer that only human captures
    // write. That keeps a *stale* sharp frame: a picture that looks live and is not, which is the
    // failure mode this codebase exists to avoid rather than a fix for it.
    liveTier() {
      return this.shotFull ? "full" : "preview";
    },

    // Change cadence without making the parent toggle Live off and on.
    setRefreshMs(ms) {
      this._refreshMs = ms;
      if (!this.autoRefresh) return;
      // Re-arming pushes the auto-stop out again, exactly as restarting the session used to: a
      // parent adjusting the cadence is plainly still watching, and should not be cut off because
      // they touched a button at minute fourteen.
      this._liveUntil = Date.now() + this._liveMaxMs;
      this._armShotTimer();
    },

    stopAutoRefresh() {
      if (this._shotTimer) { clearInterval(this._shotTimer); this._shotTimer = null; }
      // Drop an in-flight capture on the floor: its frame would land after the parent said stop.
      if (this._shotAbort) { this._shotAbort.abort(); this._shotAbort = null; }
      // The age clock deliberately keeps running. The picture is still on screen and still getting
      // older, and this is the path the fifteen-minute auto-stop takes — see `startShotClock`.
      this.autoRefresh = false;
    },

    // Ticks `now` so the age under the picture counts up by itself.
    //
    // Runs whenever a frame is on screen, **not** only while Live is on. Bound to the toggle it
    // lied: the fifteen-minute auto-stop calls `stopAutoRefresh`, which stopped this clock without
    // setting `shotStale`, so the age froze at "updated 4s ago" — in `opacity-70`, over a picture
    // by then hours old. That is not silence, it is a confident wrong answer, and it is the exact
    // failure the line was added to prevent. Following `shotAt` makes every stop path truthful.
    //
    // Idempotent, so landing a frame does not restart the interval.
    startShotClock() {
      if (this._clockTimer) return;
      this._clockTimer = setInterval(() => { this.now = Date.now(); }, 1000);
    },

    stopShotClock() {
      if (this._clockTimer) { clearInterval(this._clockTimer); this._clockTimer = null; }
    },

    // "updated 4s ago", or a plain statement that it is not updating any more.
    //
    // Deliberately says "not updating" rather than staying silent: the whole failure being
    // addressed is that a frozen live view and a motionless child look identical.
    shotAge() {
      if (!this.shotAt) return "";
      const secs = Math.max(0, Math.round((this.now - this.shotAt) / 1000));
      const ago = secs < 60
        ? secs + "s ago"
        : Math.floor(secs / 60) + "m " + (secs % 60) + "s ago";
      if (this.shotStale) return "not updating — last frame " + ago;
      return "updated " + ago;
    },

    // Tone for the age line, so a stalled view is not merely readable but visible.
    shotAgeClass() {
      return this.shotStale ? "text-error" : "opacity-70";
    },

    askKill(p) { this.killTarget = p; },

    async killProcess() {
      const p = this.killTarget;
      this.killTarget = null;
      if (!p) return;
      try {
        const r = await fetch(`/api/processes/${p.pid}/kill`, { method: "POST" });
        if (r.ok) {
          this.toast(this.tf("tClosedApp", p.name), "success");
          this.loadProcesses();
        } else {
          this.toast(this.tf("tCouldNotCloseApp", p.name), "error");
        }
      } catch {
        this.toast(this.t("tKillRequestFailed"), "error");
      }
    },

    async doShutdown() {
      this.confirmShutdown = false;
      try {
        const r = await fetch("/api/shutdown", { method: "POST" });
        this.toast(r.ok ? "Shutting down…" : "Shutdown failed", r.ok ? "success" : "error");
      } catch {
        this.toast(this.t("tShutdownRequestFailed"), "error");
      }
    },

    // Compare two dotted versions numerically. "0.10.0" is newer than "0.9.0", which a
    // string compare gets backwards -- and will bite the first time a minor reaches 10.
    // Missing or non-numeric parts count as 0, so "1.2" and "1.2.0" are equal.
    compareVersions(a, b) {
      const parts = (v) => String(v).replace(/^v/, "").split(".").map((n) => parseInt(n, 10) || 0);
      const [x, y] = [parts(a), parts(b)];
      for (let i = 0; i < Math.max(x.length, y.length); i++) {
        const d = (x[i] || 0) - (y[i] || 0);
        if (d !== 0) return d < 0 ? -1 : 1;
      }
      return 0;
    },

    // Ask GitHub what the latest release is.
    //
    // Runs in the parent's browser, on the parent's own device, and only on a click. The
    // monitored PC makes no outbound connection -- it serves this page and nothing else,
    // which is what "nothing leaves the house" means. Nothing is fetched on page load, so
    // simply opening the dashboard contacts no one.
    async checkForUpdate() {
      this.checkingUpdate = true;
      this.updateState = "";
      this.updateError = "";
      try {
        const r = await fetch(
          "https://api.github.com/repos/emrecdr/nestwatch/releases/latest",
          { headers: { Accept: "application/vnd.github+json" } }
        );
        if (r.status === 403 || r.status === 429) {
          // 60 requests an hour per IP, unauthenticated. Worth naming rather than
          // reporting as a generic failure, since waiting genuinely fixes it.
          throw new Error("GitHub is rate-limiting this device — try again in a few minutes.");
        }
        if (!r.ok) throw new Error("GitHub returned " + r.status + ".");
        const j = await r.json();
        const tag = (j.tag_name || "").replace(/^v/, "");
        if (!tag) throw new Error("GitHub did not report a version.");
        this.latestVersion = tag;
        this.latestUrl = j.html_url || "https://github.com/emrecdr/nestwatch/releases/latest";
        const d = this.compareVersions(this.version, tag);
        this.updateState = d < 0 ? "newer" : d > 0 ? "ahead" : "current";
      } catch (e) {
        // Offline, blocked, or CSP-refused. This is a convenience -- say what happened and
        // leave the manual link, rather than implying anything is wrong with the install.
        this.updateState = "failed";
        this.updateError =
          "Could not reach GitHub from this device (" +
          (e?.message || "network error") +
          ") — use the releases link instead.";
      } finally {
        this.checkingUpdate = false;
      }
    },

    // An element of the screenshot overlay, looked up per call rather than held: the component is
    // built before Alpine has walked the DOM, so a reference captured in the constructor would be
    // null forever.
    //
    // Guarded the way `syncTitle` is, and for the same reason — `web/test/harness.js` evaluates
    // this file in a `vm` with no `document` at all, and `openShotFull` is covered there ("expanding
    // a frame that is already full does not capture the desktop again"). A bare `document` here
    // would turn that test's subject into a ReferenceError.
    byId(id) {
      if (typeof document === "undefined") return null;
      return document.getElementById(id);
    },

    // Open the full-size view, refetching at full tier first.
    //
    // The thumbnail and this overlay bind the same `shotUrl`, so while Live is running that value
    // holds a 960x540 preview, and opening the overlay on it would stretch a preview across the
    // whole window at the moment the parent is looking hardest.
    //
    // The overlay is shown *before* the fetch resolves, so it opens instantly with the frame
    // already on screen and sharpens a moment later, rather than pausing on a click.
    //
    // While Live runs, the timer keeps this sharp rather than overwriting it: `liveTier()` returns
    // "full" for as long as the overlay is open. It used to return a preview regardless of what was
    // on screen, so the frame fetched here survived at most one refresh interval. See `liveTier`
    // for what that costs and why it is bounded.
    openShotFull() {
      this.shotFull = true;
      // `showModal` throws InvalidStateError on a dialog that is already open, and the button that
      // reaches here is not the only path in.
      const el = this.byId("shot-full");
      if (el && !el.open) el.showModal();
      // Only when the frame on screen is not already a full one. Pressing "Take screenshot" and
      // then Expand used to commission a second complete capture — helper process, whole desktop,
      // resize, encode, pipe, 15s watchdog — for bytes the browser already had.
      if (this.shotTier !== "full") this.takeScreenshot();
    },

    // Close the full-size view, and leave real fullscreen if we entered it -- otherwise the
    // browser stays fullscreen over a dashboard the parent can no longer see the chrome of.
    // Reached three ways — the Close button, a backdrop click, and the dialog's own `close` event
    // after Esc — so it has to be idempotent. `close()` on an already-closed dialog is a no-op and
    // fires no second event, which is what stops the `@close` handler recursing into itself.
    closeShotFull() {
      this.shotFull = false;
      const el = this.byId("shot-full");
      if (el && el.open) el.close();
      if (typeof document !== "undefined" && document.fullscreenElement) {
        document.exitFullscreen().catch(() => {});
      }
    },

    // True fullscreen, for "as big as the monitor gets". Separate from the overlay on
    // purpose: the overlay always works, while requestFullscreen needs a user gesture and
    // can be refused outright by policy. If it fails the overlay is still up and usable,
    // so the failure costs nothing and does not need reporting.
    // The surface inside the dialog, never the dialog: **a <dialog> cannot go fullscreen** — the
    // Fullscreen API's element-ready check excludes it, and `requestFullscreen()` on one rejects
    // with "Dialog elements are invalid".
    //
    // Takes no element any more. It used to be handed `$el.closest('[role=dialog]')` from the
    // markup, which was a <div> and worked — and then became a real <dialog>, so the button did
    // nothing and the rejection below hid it. Looking the surface up here keeps the choice of
    // element next to the comment explaining it.
    toggleBrowserFullscreen() {
      if (typeof document === "undefined") return;
      if (document.fullscreenElement) {
        document.exitFullscreen().catch(() => {});
        return;
      }
      const el = this.byId("shot-surface");
      if (el?.requestFullscreen) el.requestFullscreen().catch(() => {});
    },

    async doLock() {
      try {
        const r = await fetch("/api/lock", { method: "POST" });
        this.toast(r.ok ? "Screen locked" : "Lock failed", r.ok ? "success" : "error");
      } catch {
        this.toast(this.t("tLockRequestFailed"), "error");
      }
    },

    async changePassword() {
      this.savingPw = true;
      try {
        const r = await this.postJSON("/api/password", { current: this.pwCurrent, new: this.pwNew });
        if (r.ok) {
          this.toast(this.t("tPasswordChanged"), "success");
          this.pwCurrent = "";
          this.pwNew = "";
        } else if (r.status === 401) {
          this.toast(this.t("tCurrentPasswordWrong"), "error");
        } else if (r.status === 400) {
          // The server explains exactly what is wrong (how many characters it counted, or
          // which guessable pattern it matched). This used to repeat a fixed "too short",
          // which told the parent the wrong thing whenever length was not the problem.
          // `postJSON` hands back the raw Response, so read the body -- guarded, because a
          // non-JSON error body must not turn a rejection into a thrown exception.
          let detail = "";
          try { detail = (await r.json())?.error || ""; } catch {}
          this.toast(detail || "That password was rejected", "error");
        } else {
          this.toast(this.t("tCouldNotChangePassword"), "error");
        }
      } catch {
        this.toast(this.t("tPasswordRequestFailed"), "error");
      } finally {
        this.savingPw = false;
      }
    },

    // `ms` is optional and defaults to the 3.5s every existing caller was written against, so
    // adding it changes nothing already on screen. It exists because one message needs longer:
    // the curfew note on a grant is two sentences explaining why the thing you just did will not
    // do what it looks like, and 3.5 seconds is not enough time to read that — it would scroll
    // past exactly the parent it is for.
    toast(msg, kind, ms = 3500) {
      const id = (this._n = (this._n || 0) + 1);
      const cls = {
        success: "alert-success",
        error: "alert-error",
        warning: "alert-warning",
        info: "alert-info",
      }[kind] || "alert-info";
      this.toasts.push({ id, msg, cls });
      setTimeout(() => { this.toasts = this.toasts.filter((t) => t.id !== id); }, ms);
    },

    // How long a limit note stays up. Long enough to read twice, because it arrives at the
    // moment a parent has stopped paying attention — they pressed Approve and moved on.
    _limitNoteMs: 12000,

    // Show what a grant will actually do, when that differs from what it looks like it does.
    //
    // Not an error: the action succeeded. `warning` is the honest level, and it is a separate
    // toast from the success one rather than appended to it, so the confirmation still reads as a
    // confirmation.
    //
    // One function for both notes because they are one idea pointing two ways: screen time and
    // bedtime are independent limits, so whichever one the parent just moved, the *other* can
    // still stop the child. `curfew_note` answers it for a screen-time grant, `budget_note` for a
    // bedtime extension.
    //
    // Shows every note present rather than the first one. Today no response carries both — each
    // endpoint reports on the limit it did not move — so this reads as belt-and-braces. It is
    // cheap insurance against a specific mistake: `a || b` would silently drop the second note,
    // and a warning that exists and is not shown is the exact failure both of these were added to
    // stop. If an endpoint ever has two things to say, it will say them.
    noteOtherLimit(j) {
      if (!j) return;
      for (const note of [j.curfew_note, j.budget_note]) {
        if (note) this.toast(note, "warning", this._limitNoteMs);
      }
    },

    pause(ms) {
      return new Promise((done) => { setTimeout(done, ms); });
    },

    // How long the PC gets to look at what is open before it is asked. It checks at once when time
    // is given, and this is several times what that check takes.
    _closingCheckMs: 500,

    // After `mins` were given: which other limits still close something before they are used?
    //
    // Every limit is separate, so time given to the PC, to bedtime or to one app leaves an app's
    // own limit and its group's where they were. A parent gave time, saw "Granted", and watched
    // the game close seconds later. This names what will close, with the button that raises it.
    //
    // Judged on figures read again after the change, never on the ones on screen: those are from
    // before it, and would name the very limit just raised. If they cannot be read, nothing is said.
    async checkStillCloses(mins) {
      await this.pause(this._closingCheckMs);
      if (!(await this.loadToday())) return;
      const ending = this.limitRows().filter((l) => this.endsWithin(l.row, mins));
      this.closing = { mins, keys: ending.map((l) => l.key) };
    },

    // Every app limit and app group on the Today card. Asked only once there are figures.
    limitRows() {
      const of = (kind, rows) => rows.map((row) => ({ kind, row, key: `${kind}:${row.name}` }));
      return [...of("app", this.today.per_app), ...of("group", this.today.groups)];
    },

    // Whether a limit closes an open app before `mins` more are used, or has closed it already.
    // `open` is there only while the PC sees one of the limit's apps running: a limit nobody is
    // using is no reason to interrupt.
    endsWithin(row, mins) {
      const left = row.limit_mins - row.used_mins;
      return left <= 0 || (!!row.open && left < mins);
    },

    // The limits to show, worded. The set is the one the check found, but each is judged again on
    // today's figures, so one that is raised goes by itself.
    stillCloses() {
      if (!this.closing || !this.authed || this.isPaused) return [];
      const { mins, keys } = this.closing;
      return this.limitRows()
        .filter((l) => keys.includes(l.key) && this.endsWithin(l.row, mins))
        .map(({ kind, row, key }) => {
          const left = row.limit_mins - row.used_mins;
          const who = this.closesLabel(kind, row);
          const text = left > 0 ? this.tf("stillCloses", who, left) : this.tf("staysClosed", who);
          return { key, kind, name: row.name, mins, text };
        });
    },

    // A group's name, or a `*` limit's, does not say which program is meant, so the open ones are
    // added. An app's own limit is the program.
    closesLabel(kind, row) {
      const name = this.limitName(kind, row.name);
      const shared = kind === "group" || row.name.includes("*");
      return shared && row.open ? `${name} (${row.open.map((a) => this.appLabel(a)).join(", ")})` : name;
    },

    // POST a JSON body; the caller inspects the returned Response for status handling.
    postJSON(url, body) {
      return fetch(url, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
    },

    // The reason the server gave for rejecting a save, or `fallback` when it did not give one.
    //
    // Every `AppError` renders as `{"error": "..."}` (`src/error.rs`) and those strings are
    // written for a parent to read: "daily limit must be <= 10080 minutes" names which of the
    // five rules in `Rules::validate` was broken. Each caller here used to name one cause and
    // show it for all of them -- so a 5,000-minute daily budget was reported as "Warning
    // seconds must be <= 600", sending the parent to a field they had not touched and which
    // could not have been the problem, since that input is the one carrying a `max`.
    //
    // Two guards, both load-bearing:
    //
    // `fallback` covers a body that is not ours. Axum's `Json` extractor rejects a malformed
    // body before any handler runs, and answers with plain text rather than our envelope --
    // "invalid type: string, expected u32 at line 1 column 42" in a toast is worse than a
    // wrong-but-human sentence, so anything without a string `error` field is discarded.
    //
    // The message is passed through whole, deliberately. An earlier draft showed only its
    // first line, because `change_password` reuses the several-line messages `install` prints
    // to a console and those read awkwardly in a toast. But `x-text` collapses newlines rather
    // than clipping, so a long message renders as a run-on sentence and stays complete --
    // whereas first-line-only would have dropped exactly the part worth reading, the counted
    // and required character totals. Dropping what the server said to make the result tidier
    // is the failure this whole method exists to undo, so it is not reintroduced here.
    //
    // One `400` handler deliberately does NOT use this. `changePassword` keeps its own inline
    // copy: its 400 body is multi-line by design and its 401 means something entirely different,
    // so it reads better beside those two branches.
    //
    // `grantExtra` and `issueCode` were exceptions too until the server learned to send the
    // number. They spelled out fixed strings -- "Minutes out of range (1-240)" and "Minutes
    // 1-240, and at most 50 active codes" -- because `AppError` named the verdict and not the
    // bound. `api::require_minutes` and the active-code cap now carry their own limits, so both
    // route through here and the `web.rs` loop that pinned their literal wording is gone with
    // them. `issueCode`'s was the worse of the two and its removal is a correctness gain, not
    // just less duplication: it read "and at most 50 active codes" because the client could not
    // tell which of two causes had fired, and the server can now say which.
    //
    // The note that used to sit here is worth remembering as a mistake. It stated the
    // precondition -- "the real fix is server-side... after which these two can join the rest" --
    // meaning to leave a trigger for a future reader. A precondition is only a trigger if it is
    // findable FROM the thing that satisfies it, and nothing in `require_minutes` points back
    // here. So once the condition was met the paragraph went on instructing the next person to
    // preserve a workaround whose reason had expired, and it read *more* authoritative than an
    // ordinary stale comment because it explained itself. The durable form is a test that fails
    // when the condition is met, not prose asking to be re-read.
    async rejection(response, fallback) {
      let message = "";
      try {
        const body = await response.json();
        if (typeof body?.error === "string") message = body.error.trim();
      } catch {
        // Not JSON, or the body was already consumed. Either way `fallback` is the answer.
      }
      if (!message) return fallback;
      return message.charAt(0).toUpperCase() + message.slice(1);
    },

    // GET a list into `this[field]`. `flag` (optional) toggles a loading spinner; `errMsg`
    // (optional) toasts on failure. Logs out on 401.
    //
    // `this[field]` is assigned only on success, so the field itself answers "did this arrive"
    // and no caller needs a second flag for it — start it at `null`/`[]` and let its own emptiness
    // be the signal, the way every panel here already does.
    //
    // `wanted` (optional) says whether the answer is still wanted when it arrives. A field asked
    // for with one URL at a time needs none; see `loadScreentime`, whose URL changes.
    async loadList(url, field, flag, errMsg, wanted = () => true) {
      if (flag) this[flag] = true;
      try {
        const r = await fetch(url);
        // `false`, not a bare return: a 401 is the session ending, not an answer about the
        // thing that was asked for, and a caller recording "loaded" on it would state an
        // empty card as fact on the way to the login screen.
        if (r.status === 401) { this.authed = false; return false; }
        // Throw on a failed status so it lands in the same catch a network fault does. `if (r.ok)`
        // alone meant an errored server was indistinguishable from an empty one: the field kept
        // its old value, no toast fired, and every caller's `errMsg` was dead code for the failure
        // it actually names. Cards gated on `length > 0` then render as "nothing to show".
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        const answer = await r.json();
        if (!wanted()) return false;
        this[field] = answer;
        return true;
      } catch {
        if (errMsg && wanted()) this.toast(errMsg, "error");
        return false;
      } finally {
        if (flag && wanted()) this[flag] = false;
      }
    },

    loadAudit() { return this.loadList("/api/audit", "audit", "loadingAudit", this.t("tFailedLoadAccessLog")); },
    loadUsage() { return this.loadList("/api/usage", "usage", "loadingUsage", this.t("tFailedLoadUsageHistory")); },
    async loadToday() {
      const arrived = await this.loadList("/api/usage/today", "today", "loadingToday");
      // Set even when the fetch failed: loadList swallows that error, and a failure is exactly
      // when the staleness warning needs to be reachable. Whether the figures *arrived* needs no
      // flag beside it — `today` is null until they do, and stays at its last real value if a
      // later refresh fails, which is stale rather than imaginary and already has its own warning.
      this.todayAsked = true;
      return arrived;
    },
    // Choose a theme. "auto" clears the override and follows the device again.
    setTheme(theme) {
      this.theme = theme;
      try {
        if (theme === "auto") localStorage.removeItem(THEME_KEY);
        else localStorage.setItem(THEME_KEY, theme);
      } catch {
        // Storage refused. The choice still applies to this page; it just will not be remembered,
        // which is a better outcome than refusing to change the theme at all.
      }
      applyTheme(theme);
    },

    // --- Written for Alpine's CSP build ---------------------------------------------------------
    //
    // That build parses attribute expressions with its own small parser instead of handing them to
    // `new Function`, which is the whole reason `script-src` can drop `'unsafe-eval'`. Four
    // constructs it cannot parse, established by probing the build rather than by reading — the
    // documentation is silent on two of them, and this entry's own history is a confident claim
    // about `x-model` that died on contact with the code:
    //
    //     `?.`     CSP Parser Error: Unexpected token: PUNCTUATION "."
    //     `??`     CSP Parser Error: Unexpected token: PUNCTUATION "?"
    //     backtick CSP Parser Error: Unexpected token: OPERATOR
    //     [...x]   renders nothing at all, with no error
    //
    // Everything in this block exists to move one of those out of an attribute and into JavaScript,
    // where all four are ordinary. Property paths, ternaries, comparisons, method calls with
    // arguments, assignment, `x-model` and array literals *do* parse, and are left in the markup —
    // the migration is deliberately the smallest one that works, not a wholesale move of logic.
    //
    // The `?.` here is load-bearing and must not be "simplified" by making `today` a zeroed object
    // again: that placeholder is what the card used to read out as measurement, telling a parent
    // "0 min used today" on a dashboard that had never reached the service.
    get isPaused() { return this.today?.enabled === false; },
    get hasPerApp() { return !!this.today?.per_app?.length; },
    get hasGroups() { return !!this.today?.groups?.length; },

    // A group or `*` limit is charged from the pages the helper reports as well as the programs, so
    // with no focus figures today those rows count less than he used. Said on the Today card, under
    // those rows, and only when one of them is there to be misread.
    todayFocusNote() {
      const day = this.today;
      if (!day || !day.focus_missing) return "";
      const pages = day.groups.length > 0 || day.per_app.some((a) => a.name.includes("*"));
      return pages ? this.t("noFocusFiguresTodayLimits") : "";
    },
    get killTargetName() { return this.killTarget?.name ?? ""; },
    get killTargetPid() { return this.killTarget?.pid ?? ""; },

    todayUsedOrZero() { return this.today?.used_mins ?? 0; },
    // Whether the glance row shows the certificate line at all. A getter beside its siblings
    // rather than a `?.` chain in the attribute, for the reason this whole block exists.
    get certExpiring() { return !!this.today?.cert_expiring; },

    // Whether anything was refused today. The server sends `refused_total` already summed, so this
    // file holds no copy of the arithmetic — the same argument `cert_expiring` makes for shipping
    // a verdict beside a number.
    get refusedAny() { return (this.today?.refused_total ?? 0) > 0; },

    // The non-zero refusals, as sentences.
    //
    // Zero rows are dropped rather than rendered greyed-out: the card only appears at all when
    // something happened, so a "0 clock changes" line inside it would be answering a question
    // nobody asked and diluting the two lines that matter.
    //
    // The wording states what *this tool did*, never what the child intended. "Clock change
    // ignored" is a fact; "tampering detected" is a guess, and a guess that is wrong whenever the
    // family actually travelled. That distinction is what makes this card safe to show the child
    // too — which is the shape the research on monitoring says survives contact with a teenager,
    // where an accusation does not.
    refusedRows() {
      const r = this.today?.refused;
      if (!r) return [];
      const rows = [];
      // Every key is written out as a literal argument to `this.t(...)`, one line per kind, rather
      // than looked up from a table of key names. The guard in `web/test/app.test.js` finds used
      // keys by scanning for exactly that shape, so a key reached through a variable is invisible
      // to it — and a key it cannot see is one that can be dropped from the table, or left
      // untranslated in two languages, without anything failing. The repetition is the price of
      // the check, and it is worth it.
      // The one-or-many branch lives here rather than at each call site, so a counter is named
      // once instead of three times — the shape where a copy-paste leaves `day_resets` reading
      // `refusedShutdownOne`. Both keys are evaluated either way; `t` is a table lookup that
      // falls back to English and then to the key itself, so it has nothing to be lazy about.
      const push = (key, count, one, many) => {
        if (count > 0) rows.push({ key, count, text: count === 1 ? one : many });
      };
      push("clock", r.clock_changes, this.t("refusedClockOne"), this.t("refusedClockMany"));
      push("reset", r.day_resets, this.t("refusedResetOne"), this.t("refusedResetMany"));
      push("shutdown", r.shutdown_cancels, this.t("refusedShutdownOne"), this.t("refusedShutdownMany"));
      push("code", r.time_codes_refused, this.t("refusedCodeOne"), this.t("refusedCodeMany"));
      push("password", r.wrong_passwords, this.t("refusedPasswordOne"), this.t("refusedPasswordMany"));
      return rows;
    },
    bonusLabel() { return " (incl. +" + this.today.extra_mins + " bonus)"; },
    todayBarLabel() {
      return "Screen time: " + this.today.used_mins + " of " + this.today.budget_mins + " minutes used";
    },
    // Both the per-app and per-group rows carry `{name, used_mins, limit_mins}`, so one label
    // serves both rather than two that could drift.
    limitLabel(row) {
      return row.name + ": " + row.used_mins + " of " + row.limit_mins + " minutes";
    },

    // How far back this install can see at all, which is not the same as the window on screen.
    //
    // Shown unconditionally rather than only when history is shorter than the range asked for,
    // and that is the point of it. Rotation deletes the oldest days silently — two 2 MiB
    // generations, no prune, no setting, no notice — so a parent looking at a 90-day report has
    // no way to discover the tool will never show them a year. Surfacing the horizon only when it
    // happened to bite would leave exactly the parent who has not hit it yet uninformed, which is
    // the same silence written differently.
    //
    // Empty string while nothing has loaded, so the row renders nothing rather than a stray label
    // with no value beside it.
    stHistoryLabel() {
      const from = this.screentime.history_from;
      return from ? from : "";
    },
    // Newest first for the day list, oldest first for the chart — the same days read in opposite
    // orders, which is deliberate: the list is read from the top, the chart from the left.
    get stDaysNewestFirst() { return this.screentime.days.slice().reverse(); },
    get timeRequestRows() { return this.timeRequests || []; },
    // What Approve gives for this request: the amount asked for, until the parent picks another.
    minutesToGive(r) { return this.chosenMinutes[r.id] ?? r.minutes; },
    chooseMinutes(id, minutes) { this.chosenMinutes[id] = Number(minutes); },
    // A short list to pick from and not a number to type: on a phone that is two taps and no
    // keyboard, and it cannot hold an amount the service refuses. More than this is what the +15 /
    // +30 / +60 under today's screen time are for.
    amountsToGive(r) {
      const usual = [5, 10, 15, 20, 30, 45, 60, 90, 120];
      return [...new Set([...usual, r.minutes])].sort((a, b) => a - b);
    },
    requestBadgeCount() {
      const n = this.requestCount();
      return n === null ? "?" : n;
    },

    // Does the curfew have any hours that could actually fire?
    //
    // The same three-state honesty the rules card needs, for the same reason: `enabled` only means
    // "not switched off". A window whose start equals its end is never active — `is_within` treats
    // it as empty — so a curfew can be on and still do nothing, and saying "On" there tells a
    // parent the PC has a bedtime when it does not.
    curfewHasHours() {
      const windows = this.curfew.windows;
      if (windows && windows.length) {
        return windows.some((w) => w.start && w.end && w.start !== w.end);
      }
      return !!(this.curfew.start && this.curfew.end && this.curfew.start !== this.curfew.end);
    },

    // What the switch beside "Curfew" is doing, in words.
    //
    // It was a bare toggle with only an `aria-label`, which names it for a screen reader and leaves
    // a sighted parent guessing — and this is the control that decides whether a child's PC powers
    // itself off at night. The equivalent switch on the rules card has carried visible state all
    // along; these two doing the same job and looking different was the oversight.
    curfewStateLabel() {
      if (!this.curfew.enabled) return "Off";
      return this.curfewHasHours() ? "On" : "On — no hours set";
    },

    // The three answers a parent opens this page for, in one place above everything else.
    //
    // They were spread across three non-adjacent cards, one of them below the fold on any phone —
    // and a phone is what the onboarding hands you, since `install` prints a QR precisely because
    // typing an IP on a phone keyboard is the worst friction in setup. Source order was standing in
    // for priority order.
    //
    // Pure and separately testable, because each has a state that is neither good nor bad but
    // *unknown*, and that is the one every earlier version of this page got wrong.
    // --- Settings backup ------------------------------------------------------------------------

    // Remember the chosen file; do not read it yet.
    //
    // Reading on change would mean a file sitting in memory from the moment it is picked, for a
    // parent who may just have been browsing. It is read once, inside `restorePolicy`, after the
    // confirmation — so the only copy exists for the duration of the request.
    pickPolicyFile(event) {
      const files = event && event.target ? event.target.files : null;
      this.policyFile = files && files.length ? files[0] : null;
      this.policyMsg = "";
    },

    // Read the chosen file and POST it.
    //
    // Confirmed first, and the confirmation names what is replaced rather than asking "are you
    // sure?": this overwrites the curfew and every rule in one step, and a parent who picked the
    // wrong file from their downloads folder has no undo. The server refuses a document with no
    // `policy` key for the same reason — the *history* export sits right beside this one.
    //
    // The response's `warning` is surfaced rather than swallowed. It appears when the file came
    // from a different version, and it is the only signal that a setting may not have carried
    // over; discarding it would turn a partial restore into a silent one.
    async restorePolicy() {
      if (!this.policyFile) return;
      if (!confirm(this.tf("tConfirmRestoreSettings", this.policyFile.name))) return;

      this.restoringPolicy = true;
      this.policyMsg = "";
      try {
        const text = await this.policyFile.text();
        let doc;
        try {
          doc = JSON.parse(text);
        } catch {
          // Distinguished from a server rejection on purpose: "that file is not JSON" is
          // actionable ("you picked the wrong file"), and "the server said no" is not.
          this.policyMsg = "That file isn't a settings file — it isn't valid JSON.";
          return;
        }
        const r = await fetch("/api/policy", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(doc),
        });
        if (r.status === 401) { this.authed = false; return; }
        if (!r.ok) {
          const detail = await r.text();
          this.policyMsg = "Not restored: " + (detail || r.status);
          this.toast(this.t("tSettingsNotRestored"), "error");
          return;
        }
        const out = await r.json();
        this.policyMsg = out.warning || "Settings restored.";
        this.toast(this.t("tSettingsRestored"), "success");
        // Reload everything the document just replaced, so the page is not showing the old
        // curfew and the old limits beside a message saying they changed.
        this.loadAll();
      } catch {
        this.policyMsg = "Couldn't read that file.";
        this.toast(this.t("tSettingsNotRestored"), "error");
      } finally {
        this.restoringPolicy = false;
      }
    },

    glanceEnforcement() {
      if (!this.todayAsked) return { text: "Enforcement: checking…", tone: "muted" };
      if (this.stEnforcementStale()) return { text: "Enforcement may not be running", tone: "bad" };
      if (this.today && this.today.enabled === false) return { text: "Enforcement paused", tone: "warn" };
      return { text: "Enforcement running", tone: "good" };
    },

    glanceToday() {
      if (!this.today) return { text: "Today: not known yet", tone: "muted" };
      const used = this.today.used_mins ?? 0;
      if (!(this.today.budget_mins > 0)) {
        return { text: `Today: ${this.fmtDuration(used)} used, no limit set`, tone: "muted" };
      }
      const left = this.today.remaining_mins;
      const tone = left === 0 ? "bad" : left <= 15 ? "warn" : "good";
      return { text: `Today: ${this.fmtDuration(used)} used, ${this.fmtDuration(left)} left`, tone };
    },

    glanceRequests() {
      const n = this.requestCount();
      if (n === null) return this.requestsAsked
        ? { text: "Requests: not known", tone: "warn" }
        : { text: "Requests: checking…", tone: "muted" };
      if (n === 0) return { text: "Nothing waiting for you", tone: "muted" };
      return { text: n === 1 ? "1 request waiting" : `${n} requests waiting`, tone: "warn" };
    },

    // The certificate, but only once it is nearly out of time.
    //
    // Returns null the rest of the time so the row does not carry a permanent line about
    // something that is fine for 795 of its 825 days — the glance row answers "what needs me",
    // and a fact that never changes is not that.
    //
    // The threshold is NOT here. The server sends `cert_expiring` already decided, because
    // `RENEW_WARN_DAYS` has three readers in the Rust crate and a fourth in the phone app, which
    // reads it from `tests/golden/limits.json` (O72); a `30` written here would be a fifth copy in
    // the one place nobody greps. This asks only whether the server said so.
    //
    // Why it earns a place at all: nothing renews the certificate, and when it lapses the browser
    // hard-fails — so THIS PAGE is what breaks. The warning has to arrive before that, on the
    // surface that is about to stop working, because afterwards there is nowhere left to put it.
    glanceCert() {
      const d = this.today ? this.today.cert_days_left : null;
      // `null` is not zero, so an unknown number is never rendered as "expires in 0 days". The
      // server only sets `cert_expiring` on a real reading, so this branch is belt-and-braces —
      // kept because the alternative reads as a countdown that reached zero, which is a
      // different and much more alarming claim than "nobody could measure it".
      if (typeof d !== "number") return { text: "Certificate needs renewing — re-run install on the PC", tone: "warn" };
      if (d === 0) return { text: "Certificate has expired — re-run install on the PC", tone: "bad" };
      const days = d === 1 ? "1 day" : `${d} days`;
      return { text: `Certificate expires in ${days} — re-run install on the PC`, tone: "warn" };
    },

    // One place mapping a tone to its classes, so the three above stay free of styling and the
    // markup stays free of conditionals.
    glanceClass(tone) {
      if (tone === "bad") return "text-error font-semibold";
      if (tone === "warn") return "text-warning font-semibold";
      if (tone === "good") return "text-success";
      return "opacity-70";
    },

    // The page title, given a pending count. Pure, so the decision is testable; `syncTitle` below
    // is the two lines that touch the document.
    //
    // A tab title is the whole mechanism available here, and that is a consequence of the product
    // rather than a shortcut. Web Push needs an external push service, which "nothing leaves the
    // house" forbids outright. The Badging API — `navigator.setAppBadge` — badges an *installed*
    // app's icon, and `docs/MOBILE-APP.md` already establishes that an installable page cannot work
    // for this product, because a home-screen app does not inherit the browser's certificate
    // exception. The Notifications API was rejected here on the grounds that it "needs a secure
    // context, and whether a self-signed certificate accepted on a private IP counts as one is
    // unverified". **That reasoning was wrong, and the conclusion survives for a better reason.**
    //
    // It is a secure context. W3C Secure Contexts, "Is origin potentially trustworthy?", returns
    // Potentially Trustworthy on step 3 — the `https` scheme, full stop — and the algorithm has no
    // step that examines certificate validity at all. Chromium's own position, stated on the W3C
    // webpayments list, is that once the user clicks through the interstitial the context IS
    // considered secure, and individual APIs are neutered case by case rather than the context
    // being downgraded. So `isSecureContext` is almost certainly true on the paired phone.
    //
    // What actually rules it out is the shape of the API on the devices this product runs on:
    //
    //   * `new Notification()` throws a TypeError in nearly all MOBILE browsers, by design — MDN
    //     states it outright and adds "this is unlikely to change", because pages on phones do not
    //     run in the background. The phone path therefore needs
    //     `ServiceWorkerRegistration.showNotification()`.
    //   * Chromium refuses to REGISTER a service worker on an origin whose certificate error was
    //     bypassed (crbug 40423989), which is every install of this tool.
    //   * iOS Safari needs an installed Home Screen web app, and `docs/MOBILE-APP.md` already
    //     refutes that route: an installed PWA does not inherit the certificate exception, so it
    //     cannot connect at all.
    //
    // Net: notifications are available in a DESKTOP browser tab and nowhere else — the surface
    // this product cares least about, since the parent is on a phone. So: the title, which needs
    // no permission, no service worker and no external anything. An audio cue on the SSE arrival
    // needs none of the above either, and was declined (`DECLINED-OPTIONS.md`, raised as `O78`): a
    // phone suspends a hidden page's events and audio, so it would sound only where the request
    // already shows.
    //
    // `null` is unknown, not zero. Titling the tab "(0)" for a service we could not reach is the
    // same false confidence the badge used to show.
    titleFor(pending) {
      if (pending === null || pending === undefined) return "Nestwatch";
      return pending > 0 ? `(${pending}) Nestwatch` : "Nestwatch";
    },

    // Reflect the pending count in the tab title. Guarded rather than assumed: the component is
    // also evaluated by the tests, where there is no document, and a method that throws there would
    // make every caller untestable rather than marking itself as needing a browser.
    syncTitle() {
      if (typeof document === "undefined") return;
      document.title = this.titleFor(this.requestCount());
    },

    // Whether the more-time requests card belongs on screen.
    //
    // Three states, not two, and the third is the one this exists for. `[]` means the service
    // answered and the child has asked for nothing — hide the card, it is only clutter. `null`
    // *after* an attempt means the service did not answer, and hiding on that is how a pending
    // request became invisible: the card and its badge were both gated on `length > 0`, so a failed
    // fetch removed the only surface on which anything could have been noticed. `null` *before* an
    // attempt is simply "too early", and shows nothing rather than flashing a failure on load.
    showRequests() {
      if (this.timeRequests === null) return this.requestsAsked;
      return this.timeRequests.length > 0;
    },

    // How many are waiting, or null when that is not known. Kept separate from `showRequests` so
    // the badge and the card cannot disagree about the same three states.
    requestCount() {
      return this.timeRequests === null ? null : this.timeRequests.length;
    },

    // Badge text. "?" rather than a number when the answer did not arrive — a badge is an assertion,
    // and asserting zero for a service we could not reach is the whole bug.
    requestBadge() {
      const n = this.requestCount();
      if (n === null) return "requests ?";
      return n === 1 ? "1 request" : `${n} requests`;
    },

    // Minutes as something a person reads. Over a month a heavy app reaches four digits, and
    // "1847 min" is a number you have to do arithmetic on before it means anything.
    fmtDuration(mins) {
      const m = Number(mins) || 0;
      if (m < 60) return m + " min";
      const h = Math.floor(m / 60);
      const rest = m % 60;
      return rest === 0 ? h + " h" : h + " h " + rest + " min";
    },

    // --- Activity: the Day / Week / Month card -------------------------------------------------
    //
    // Which apps he used and for how long, for one calendar day, week or month at a time. The
    // server builds the report (`screentime::build_report`); everything here is how the card reads
    // it, and none of it touches a browser API, so all of it is tested in `app.test.js`.
    //
    // Two figures meet on each bar and they are not the same measurement. The bar's height is the
    // day's total — the time the daily limit counted, the number "Today's screen time" shows. Its
    // colours are on-screen time per app, which comes from a helper running as the child and is
    // only ever a description of that total. So the colours are fitted inside the height, never the
    // other way round, and a day the helper did not report on is drawn without colours at all
    // rather than as one big "Other".

    // The request for the period on screen. No date means "the one holding today", which is what
    // the server assumes too, so the URL a parent bookmarks keeps meaning "now".
    //
    // Only the newest request may fill the card. The minute poll, the tabs, the arrows and the bars
    // all ask, and answers can come back in any order: an older one landing last would put another
    // period's figures under the tab the parent just chose.
    loadScreentime() {
      const ask = (this._actAsk = Symbol());
      const date = this.actDate ? "&date=" + this.actDate : "";
      return this.loadList(
        "/api/screentime?period=" + this.actPeriod + date,
        "screentime",
        "loadingScreentime",
        this.t("tFailedLoadScreenTime"),
        () => ask === this._actAsk,
      );
    },

    // Choose Day, Week or Month, keeping the date in view: a week stepped back to stays the week
    // that month is looked up from. Remembered on this device only, the way the language is.
    setActPeriod(p) {
      this.actPeriod = p;
      this.actShowAll = false;
      try {
        localStorage.setItem(ACT_KEY, p);
      } catch {
        // Not remembered; this visit still shows the tab they chose.
      }
      return this.loadScreentime();
    },

    // Back to the period before, or on to the one after. There is nothing after the period that
    // holds today, so the step forward stops there rather than asking for a future the server
    // would answer with today again.
    actBack() {
      if (!this.screentime.from) return Promise.resolve(false);
      this.actDate = this.screentime.prev_from;
      return this.loadScreentime();
    },

    actForward() {
      const st = this.screentime;
      if (!st.from || st.includes_today) return Promise.resolve(false);
      this.actDate = actNextDay(st.to);
      return this.loadScreentime();
    },

    actGoToday() {
      this.actDate = null;
      return this.loadScreentime();
    },

    // A bar, or a date in the day list, opens that day.
    actOpenDay(date) {
      this.actDate = date;
      return this.setActPeriod("day");
    },

    // Show one app alone, or every app again by choosing it a second time.
    toggleActApp(name) {
      this.actApp = this.actApp === name ? null : name;
    },

    // One of three already-translated strings, by period. Each key is written out at the call
    // site, because `every UI key is used` finds keys by reading `this.t("…")` in this file.
    //
    // The period is the report's, not `actPeriod`, here and wherever the card words a figure: the
    // words then always describe the figures beside them, even while the next request is out.
    _actPick(day, week, month) {
      const k = this.screentime.period;
      return k === "day" ? day : k === "month" ? month : week;
    },

    // The period's four heaviest apps by on-screen time, in the server's order: the apps that get
    // a colour. A colour follows its app across every bar of the period, so it is chosen once per
    // period and never per day.
    get actTopApps() {
      return this.screentime.focus_totals.slice(0, ACT_TOP_APPS).map((a) => a.name);
    },

    actColourClass(name) {
      const i = this.actTopApps.indexOf(name);
      return i < 0 ? "act-pick" : ["act-c1", "act-c2", "act-c3", "act-c4"][i];
    },

    // The limit line and the over-the-limit marker, named once for the bars and the key. Methods
    // rather than literals in both places, so `src/web.rs` checks the stylesheet has their rules
    // and a renamed mark renames its swatch with it.
    actLimitClass() {
      return "act-limit";
    },

    actOverClass() {
      return "act-over";
    },

    // A day with screen time and no on-screen figures. Under five minutes the helper may not have
    // reported yet, which is the same threshold the server uses (`FOCUS_EVIDENCE_SECS`).
    _actNoFocus(d) {
      return d.minutes_used >= ACT_FOCUS_EVIDENCE_MINS && !d.focused.length;
    },

    // The figure a bar stands for: the day's total, or the chosen app's minutes. `null` is "no
    // figure" — a day not measured, or, for one app, a day without on-screen figures — and never
    // zero: an app missing from a day the helper did report on is a real 0.
    _actValue(d) {
      if (this.actApp === null) return d.minutes_used;
      if (!d.focused.length) return null;
      const hit = d.focused.find((a) => a.name === this.actApp);
      return hit ? hit.minutes : 0;
    },

    // The tallest thing the chart has to fit: a bar, or a day's limit line, so a limit above every
    // bar still lands inside the chart.
    _actPeak() {
      let peak = 1;
      for (const d of this.screentime.days) {
        // `Math.max` reads a `null` figure or limit as 0, which is what an absent one adds.
        peak = Math.max(peak, this._actValue(d));
        if (this.actApp === null) peak = Math.max(peak, d.budget);
      }
      return peak;
    },

    // A bar's colours, bottom to top: the top apps in their order, then "Other" — the rest of the
    // apps and the time no app was in front. Percentages of the bar, so they sum to 100.
    //
    // On-screen time can exceed the total: the helper and the enforcer count on separate clocks,
    // and the helper's figures are the child's to influence. The apps are then scaled down to fit
    // rather than drawn past the top of a bar whose height is the number the limit counted.
    actSegments(d) {
      if (this._actValue(d) == null) return [];
      if (this.actApp !== null) return [{ name: this.actApp, pct: 100, cls: this.actColourClass(this.actApp) }];
      if (this._actNoFocus(d)) return [];
      const total = d.minutes_used;
      const focused = d.focused;
      const top = this.actTopApps.map((name) => {
        const hit = focused.find((a) => a.name === name);
        return { name, minutes: hit ? hit.minutes : 0 };
      });
      const sum = top.reduce((n, a) => n + a.minutes, 0);
      // Stryker disable next-line EqualityOperator: at `sum === total` both sides give 1.
      const scale = sum > total ? total / sum : 1;
      const pct = (m) => (total > 0 ? (m / total) * 100 : 0);
      const segs = top.map((a) => ({ name: a.name, pct: pct(a.minutes * scale), cls: this.actColourClass(a.name) }));
      segs.push({ name: null, pct: pct(total - sum * scale), cls: "act-other" });
      return segs;
    },

    // Bar height as a percentage of the chart. The floors are the old chart's, for its reasons: a
    // measured zero keeps a mark you can point at and hover, distinct from the hatch of a day with
    // no figure, and a small day does not round away beside a large one.
    actBarPct(d) {
      const v = this._actValue(d);
      if (v == null) return 100;
      if (v === 0) return 3;
      return Math.max(4, Math.round((v / this._actPeak()) * 100));
    },

    actBarStyle(d) {
      return "height: " + this.actBarPct(d) + "%";
    },

    actSegmentStyle(s) {
      return "height: " + s.pct + "%";
    },

    // On top of its bar, with a hair of space, so it reads as a mark above the day and not as part
    // of the bar.
    actOverStyle(d) {
      return "bottom: calc(" + this.actBarPct(d) + "% + 2px)";
    },

    // Under each bar: the weekday in a week, and every seventh day's date in a month, which is as
    // many as fit under thirty-one narrow bars on a phone.
    actBarCaption(d) {
      if (this.screentime.period === "week") return this._actFormat(d.date, { weekday: "narrow" });
      const day = actUtcDate(d.date).getUTCDate();
      return (day - 1) % 7 === 0 ? String(day) : "";
    },

    // Where the dashed limit line sits, or `null` for no line: no limit that day, or one app on
    // screen, whose minutes the daily limit does not describe.
    actBudgetPct(d) {
      if (this.actApp !== null || !(d.budget > 0)) return null;
      return Math.min(100, Math.round((d.budget / this._actPeak()) * 100));
    },

    actBudgetStyle(d) {
      return "bottom: " + this.actBudgetPct(d) + "%";
    },

    // Over the limit is drawn as a marker above the bar, a shape, because colour names apps now.
    actOverLimit(d) {
      return this.actApp === null && !!d.over_budget;
    },

    // The bar's own fill, under its segments: neutral for an ordinary day (so a measured zero and
    // the space above the apps show), plain neutral with a dashed edge for a day without app
    // figures, and the hatch for a day with no figure at all.
    actBarClass(d) {
      if (this._actValue(d) == null) return "st-nodata";
      if (this._actNoFocus(d)) return "act-nofocus";
      return "act-other";
    },

    // What a bar says to a screen reader and on hover: its day, then its figure. Every state the
    // chart draws is in words here, so no colour or texture carries meaning alone.
    actBarLabel(d) {
      const day = this.actDayName(d.date);
      if (d.minutes_used == null) return this.tf("actBarNotMeasured", day);
      // Past the line above, only a chosen app can lack a figure: with none chosen the value is
      // the day's own minutes.
      if (this._actValue(d) == null) return this.tf("actBarAppsNotRecorded", day);
      return this.tf("actBarDay", day, this.actDayFigure(d));
    },

    // A day's figure in words: the bar's own phrasing without its date, which is what the day list
    // shows beside the date it already has. A day with no figure gets the key's short name, since
    // the list repeats it on every such row.
    actDayFigure(d) {
      if (d.minutes_used == null) return this.t("actNotMeasured");
      if (this.actApp !== null) {
        const v = this._actValue(d);
        if (v == null) return this.t("actAppsNotRecorded");
        return this.tf("actBarApp", this.appLabel(this.actApp), this.fmtDuration(v));
      }
      const used = this.fmtDuration(d.minutes_used);
      const limit = d.budget > 0 ? this.fmtDuration(d.budget) : "";
      const text = d.over_budget && limit
        ? this.tf("actBarOverLimit", used, limit)
        : limit ? this.tf("actBarOfLimit", used, limit) : used;
      return this._actNoFocus(d) ? this.tf("actWithNoApps", text) : text;
    },

    // The chart's key. An app's swatch comes from `actColourClass`, the rule `actSegments` paints
    // with; the day states name the classes `actBarClass` returns, and the two marks theirs. The
    // old chart's key went wrong by spelling its classes out in the markup, so a restyled bar left
    // its swatch behind; here "the key is the bars' own classes" is a test that compares the two
    // over a week holding every state.
    get actLegend() {
      const one = this.actApp !== null;
      const key = (one ? [this.actApp] : this.actTopApps).map((name) => ({
        label: this.appLabel(name),
        cls: this.actColourClass(name),
      }));
      const notMeasured = { label: this.t("actNotMeasured"), cls: "st-nodata" };
      if (one) return [...key, notMeasured];
      key.push(
        { label: this.t("actOther"), cls: "act-other" },
        { label: this.t("actAppsNotRecorded"), cls: "act-nofocus" },
        notMeasured,
      );
      const days = this.screentime.days;
      if (days.some((d) => d.budget > 0)) key.push({ label: this.t("actLimitLine"), cls: this.actLimitClass() });
      if (days.some((d) => d.over_budget)) key.push({ label: this.t("actOverLimit"), cls: this.actOverClass() });
      return key;
    },

    // The days of a running week or month that have not happened yet, each an empty slot after the
    // bars. The server sends a period's days up to today, or to its end once it is over, so only a
    // running period stops short of `to`; drawn as sent, a bar's width would say how far into the
    // period it is, and the chart would change shape every morning. Bounded by a month's length,
    // so a damaged `to` cannot run away.
    get actComing() {
      const st = this.screentime;
      const days = st.days;
      if (!days.length) return [];
      const coming = [];
      let date = days[days.length - 1].date;
      while (coming.length < 31) {
        date = actNextDay(date);
        if (date > st.to) break;
        coming.push({ date });
      }
      return coming;
    },

    // The Day tab's chart: minutes in each hour. `null` — not 24 zeroes — for a day recorded before
    // hours were, which the card says in words instead of drawing an empty chart.
    get actHours() {
      const st = this.screentime;
      if (st.period !== "day") return null;
      const d = st.days[0];
      if (!d || !Array.isArray(d.hours)) return null;
      const peak = Math.max(1, ...d.hours);
      return d.hours.map((minutes, h) => ({ h, minutes, pct: Math.round((minutes / peak) * 100) }));
    },

    actHourStyle(x) {
      return "height: " + (x.minutes > 0 ? Math.max(4, x.pct) : 0) + "%";
    },

    // "20:00–21:00: 45 min". Clock times and a duration, which read the same in every language.
    actHourLabel(x) {
      const hh = (h) => String(h % 24).padStart(2, "0") + ":00";
      return hh(x.h) + "–" + hh(x.h + 1) + ": " + this.fmtDuration(x.minutes);
    },

    // Every app with on-screen time in the period, heaviest first, each with a bar relative to the
    // heaviest. The first ten, until the parent asks for all; the colour is the one the app wears
    // in the chart, and empty for an app that has none.
    get actApps() {
      const all = this.screentime.focus_totals;
      const peak = Math.max(1, ...all.map((a) => a.minutes));
      const rows = this.actShowAll ? all : all.slice(0, ACT_LIST_ROWS);
      return rows.map((a, i) => ({
        name: a.name,
        minutes: a.minutes,
        pct: Math.round((a.minutes / peak) * 100),
        cls: i < ACT_TOP_APPS ? this.actColourClass(a.name) : "",
      }));
    },

    get actAppCount() {
      return this.screentime.focus_totals.length;
    },

    get actHasMore() {
      return !this.actShowAll && this.actAppCount > ACT_LIST_ROWS;
    },

    actAppsHeading() {
      return this.tf("actAppsHeading", this.actAppCount);
    },

    actAppBarStyle(a) {
      return "width: " + Math.max(1, a.pct) + "%";
    },

    actShowAllLabel() {
      return this.tf("actShowAllApps", this.actAppCount);
    },

    // The chosen app, day by day: its minutes, 0 on a day the helper reported without it, and
    // `null` where there are no figures.
    actAppDays() {
      return this.screentime.days.map((d) => ({ date: d.date, today: d.today, minutes: this._actValue(d) }));
    },

    // The chosen app's total, and its average over the finished days that have figures. Today is
    // left out of the average for the reason the server leaves it out of its own: half a day would
    // drag it down every morning. "Not used" is a claim about every day of the period, so a day
    // without figures for it — the PC off, or the helper silent — leaves only "no use recorded".
    actAppSummary() {
      const days = this.actAppDays();
      const known = days.filter((x) => x.minutes != null);
      const total = known.reduce((n, x) => n + x.minutes, 0);
      if (total === 0) return known.length === days.length ? this.t("actAppNotUsed") : this.t("actAppNoUseRecorded");
      const done = known.filter((x) => !x.today);
      if (this.screentime.period === "day" || !done.length) return this.tf("actAppTotal", this.fmtDuration(total));
      const avg = Math.round(done.reduce((n, x) => n + x.minutes, 0) / done.length);
      return this.tf("actAppTotalAvg", this.fmtDuration(total), this.fmtDuration(avg));
    },

    // How long an app was open, for an app with a limit: the figure its limit counted, which is
    // not its on-screen time. Nothing for an app without a limit, whose open time is not recorded.
    actOpenTimeLabel(name) {
      const hit = this.screentime.app_totals.find((a) => a.name === name);
      return hit ? this.tf("actOpenTime", this.fmtDuration(hit.minutes)) : "";
    },

    // A period with no measured day at all: the PC was off throughout, or the period is from before
    // this install's history. Empty before anything has loaded, which is not the same claim.
    actEmptyNote() {
      const st = this.screentime;
      if (!st.days.length || st.measured_days > 0) return "";
      return this._actPick(this.t("actNothingDay"), this.t("actNothingWeek"), this.t("actNothingMonth"));
    },

    // A period with screen time and no app figures at all, which leaves the app list empty: this
    // says why. For today the helper can still be put right, so the note says what it is; for an
    // earlier day, week or month the cause is not knowable any more. A period with some figures
    // says it bar by bar instead, in each outlined bar's label and the key.
    actNoFocusNote() {
      const st = this.screentime;
      if (st.focus_totals.length || !st.days.some((d) => this._actNoFocus(d))) return "";
      const day = st.days[0].today ? this.t("noFocusFiguresTodayTime") : this.t("actNoFocusPastDay");
      return this._actPick(day, this.t("actNoFocusWeek"), this.t("actNoFocusMonth"));
    },

    _actLocale() {
      return this.lang === "en" ? "en-GB" : this.lang;
    },

    // A `YYYY-MM-DD` date in the dashboard's language. Read as UTC and written as UTC, so the
    // calendar day the server named is the one shown, whatever this device's time zone.
    _actFormat(iso, opts) {
      try {
        return new Intl.DateTimeFormat(this._actLocale(), { timeZone: "UTC", ...opts }).format(actUtcDate(iso));
      } catch {
        return String(iso);
      }
    },

    actDayName(iso) {
      return this._actFormat(iso, { weekday: "short", day: "numeric", month: "short" });
    },

    // The period's name: "Monday 7 December 2026", "30 November – 6 December 2026",
    // "December 2026". Empty until a report has loaded.
    actTitle() {
      const st = this.screentime;
      if (!st.from) return "";
      if (st.period === "day") {
        return this._actFormat(st.from, { weekday: "long", day: "numeric", month: "long", year: "numeric" });
      }
      if (st.period === "month") return this._actFormat(st.from, { month: "long", year: "numeric" });
      try {
        return new Intl.DateTimeFormat(this._actLocale(), {
          timeZone: "UTC", day: "numeric", month: "long", year: "numeric",
        }).formatRange(actUtcDate(st.from), actUtcDate(st.to));
      } catch {
        return st.from + " – " + st.to;
      }
    },

    // Nothing at all when no day was measured: "Total 0 min" beside "nothing was recorded" would be
    // an absent day summed as zero. A measured day nobody used the PC is a real zero, and says so.
    actTotalLabel() {
      if (this.screentime.measured_days === 0) return "";
      return this.tf("actTotal", this.fmtDuration(this.screentime.total_mins));
    },

    // The average of the finished days. Nothing for a single day, whose average is itself.
    actAvgLabel() {
      const a = this.screentime.daily_avg_mins;
      if (a == null || this.screentime.period === "day") return "";
      return this.tf("actDailyAvg", this.fmtDuration(a));
    },

    // The change in the daily average against the period before. Averages rather than totals: a
    // month has more days than the month before it, and the current period is not over yet. Says
    // nothing without a baseline, rather than "no change".
    actChangeLabel() {
      const c = this.screentime.change_pct;
      if (c == null) return "";
      const n = Math.abs(c);
      if (c < 0) return this._actPick(this.tf("actLessDay", n), this.tf("actLessWeek", n), this.tf("actLessMonth", n));
      if (c > 0) return this._actPick(this.tf("actMoreDay", n), this.tf("actMoreWeek", n), this.tf("actMoreMonth", n));
      return this._actPick(this.t("actSameDay"), this.t("actSameWeek"), this.t("actSameMonth"));
    },

    // --- first-seen notice -------------------------------------------------
    //
    // Three states, and the UI must not merge them: `null` means the report could not tell (no
    // focus history, only one day of it, or a baseline too large to hold); an empty list means it
    // checked and nothing was new; a non-empty list is the notice.

    get firstSeen() {
      const st = this.screentime;
      if (!st) return null;
      return st.first_seen || null;
    },

    // Only worth showing when something actually turned up. "Nothing new" is the normal case and
    // does not deserve a panel — a notice that is present every day stops being read.
    get showFirstSeen() {
      const fs = this.firstSeen;
      return !!fs && fs.apps && fs.apps.length > 0;
    },

    // The report carries four states and the card used to render two of them.
    //
    // `null` is "could not tell" — no history, or the first day — and stays silent, because there
    // is nothing to say. The other three each get their own shape: a **quiet day** says so in
    // words, a **stopped check** says that, and only an actual find gets the warning panel. Two of
    // those used to be the same blank space, which is exactly the confusion the `Option` was added
    // to prevent, arriving one layer past where it was guarded.
    //
    // Plain text rather than a panel for the quiet day on purpose: a warning that appears every day
    // stops being read, and most days are quiet ones.
    get showFirstSeenQuiet() {
      const fs = this.firstSeen;
      return !!fs && !fs.baseline_overflow && !!fs.apps && fs.apps.length === 0;
    },

    get showFirstSeenStopped() {
      const fs = this.firstSeen;
      return !!fs && !!fs.baseline_overflow;
    },

    // The strength-of-claim clause both notes end with: "against 40 earlier days" and "against 1
    // earlier day" are different statements, and only the parent can weigh them. One function
    // because both sentences render on the same card, so a wording or pluralisation change to one
    // copy would have left the card phrasing one fact two ways, with nothing comparing them.
    _baselineDaysPhrase(fs) {
      return fs.baseline_days === 1 ? this.t("actOneEarlierDay") : this.tf("actNEarlierDays", fs.baseline_days);
    },

    firstSeenQuietNote() {
      const fs = this.firstSeen;
      if (!fs) return "";
      const days = this._baselineDaysPhrase(fs);
      return this._actPick(this.tf("actQuietDay", days), this.tf("actQuietWeek", days), this.tf("actQuietMonth", days));
    },

    // Says what stopped and what to do, not just that something is wrong. The cause is worth
    // naming: reaching this takes thousands of distinct program names, which ordinary use does not
    // produce.
    firstSeenStoppedNote() {
      return this.t("actFirstSeenStopped");
    },

    // The claim's strength, stated rather than implied. See `_baselineDaysPhrase`.
    firstSeenNote() {
      const fs = this.firstSeen;
      if (!fs) return "";
      return this.tf("actFirstSeenAgainst", this._baselineDaysPhrase(fs));
    },

    // Named separately from the list because the count can exceed what is shown. "New" is new in
    // the period on screen, against everything held before it, so the heading names the period.
    firstSeenHeading() {
      const fs = this.firstSeen;
      if (!fs) return "";
      const n = fs.count;
      const what = n > fs.apps.length
        ? this.tf("actNAppsShowing", n, fs.apps.length)
        : n === 1 ? this.t("actOneApp") : this.tf("actNApps", n);
      return this._actPick(this.tf("actNewDay", what), this.tf("actNewWeek", what), this.tf("actNewMonth", what));
    },

    // Which game portal a page title names, or "" if none is recognised.
    //
    // The product question is "an evening of Roblox or an evening of homework". Native Roblox is
    // already exact -- it has a process name. Browser portals had nothing, and they are what a
    // child reaches for when the native app is blocked. This costs no Win32 call, no COM, no
    // browser reconfiguration and no privacy escalation: the watcher already has the title.
    //
    // Two limits that must reach the reader, not just this comment: a renamed tab defeats it, and
    // so does any portal not in `GAME_PORTALS`. No match therefore means "nothing was recognised",
    // never "no game sites were visited" -- the same null-vs-zero rule as everywhere else here.
    // The card says so in as many words.
    gamePortal(title) {
      if (!title) return "";
      const t = String(title).toLowerCase();
      for (const [re, label] of GAME_PORTALS) {
        if (re.test(t)) return label;
      }
      return "";
    },

    // What to call an executable when showing it to a parent.
    //
    // The keys stay as process names everywhere they matter — enforcement matches on them, and
    // `apps` and `focused` are rendered side by side on the same key, so renaming the data would
    // split one app into two rows. Only the presentation changes.
    //
    // A curated set rather than asking Windows. Reading `FileDescription` out of the version
    // resource means file I/O per app and still misses Store-packaged programs, which is exactly
    // the Roblox case this product most cares about. Anything unknown falls back to the executable
    // without its extension, which is already an improvement on "RobloxPlayerBeta.exe".
    appLabel(name) {
      if (!name) return "";
      const known = {
        "chrome.exe": "Google Chrome",
        "msedge.exe": "Microsoft Edge",
        "firefox.exe": "Firefox",
        "brave.exe": "Brave",
        "opera.exe": "Opera",
        "robloxplayerbeta.exe": "Roblox",
        "windows10universal.exe": "Roblox",
        "minecraft.windows.exe": "Minecraft",
        "javaw.exe": "Minecraft (Java)",
        "steam.exe": "Steam",
        "steamwebhelper.exe": "Steam",
        "discord.exe": "Discord",
        "spotify.exe": "Spotify",
        "vlc.exe": "VLC",
        "obs64.exe": "OBS Studio",
        "explorer.exe": "Windows Explorer",
        "notepad.exe": "Notepad",
        "winword.exe": "Word",
        "excel.exe": "Excel",
        "powerpnt.exe": "PowerPoint",
        "onenote.exe": "OneNote",
        "teams.exe": "Teams",
        "ms-teams.exe": "Teams",
        "zoom.exe": "Zoom",
        "code.exe": "Visual Studio Code",
        "whatsapp.exe": "WhatsApp",
        "telegram.exe": "Telegram",
      };
      const hit = known[String(name).toLowerCase()];
      if (hit) return hit;
      return String(name).replace(/\.exe$/i, "");
    },

    curfewUntilLabel() {
      return this.curfewUntil ? `bedtime paused until ${this.curfewUntil}` : "";
    },

    // Push tonight's bedtime back. Mirrors `grantExtra`, including its error handling, because a
    // parent pressing these two rows of buttons should not have to learn two behaviours.
    async extendCurfew(mins) {
      this.extendingCurfew = true;
      try {
        const r = await this.postJSON("/api/curfew/extend", { minutes: mins });
        if (r.ok) {
          const j = await r.json().catch(() => ({}));
          // `curfewUntil` is deliberately NOT set from `j.until` here. `loadCurfew()` below is the
          // single place it is derived, and it applies a rule this response cannot: render the
          // label only while the instant is still in the future. Setting it from the response as
          // well was dead on arrival — overwritten moments later — except on the one path where
          // `loadCurfew()` fails, where it left the un-future-checked value on screen.
          this.toast(this.tf("tBedtimePushedBack", mins), "success");
          // Screen time can still stop them tonight even though bedtime no longer will.
          this.noteOtherLimit(j);
          this.checkStillCloses(mins);
          this.loadCurfew();
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotExtendBedtime")), "error");
        } else {
          this.toast(this.t("tCouldNotExtendBedtime"), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.extendingCurfew = false;
      }
    },

    // Take tonight's extension back — to fifteen minutes from now at the earliest, so he still
    // gets the bedtime warning he would have had (`api::undo_curfew_extension`). The button is
    // shown only while an extension runs, which is the undo shape rather than a confirm on every
    // +15: the common case is the parent who meant it.
    async undoCurfewExtension() {
      this.extendingCurfew = true;
      try {
        const r = await this.postJSON("/api/curfew/extend/undo", {});
        const j = r.ok ? await r.json().catch(() => ({})) : {};
        if (r.ok && j.ok) {
          this.toast(this.t("tBedtimeBackToNormal"), "success");
        } else {
          this.toast(this.t("tCouldNotUndoBedtime"), "error");
        }
        this.loadCurfew();
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.extendingCurfew = false;
      }
    },

    async grantExtra(mins) {
      this.grantingExtra = true;
      try {
        const r = await this.postJSON("/api/extra-time", { minutes: mins });
        if (r.ok) {
          this.toast(this.tf("tGrantedMinutes", mins), "success");
          this.noteOtherLimit(await r.json().catch(() => ({})));
          this.loadToday();
          this.loadUsage();
          this.checkStillCloses(mins);
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotGrantTime")), "error");
        } else {
          this.toast(this.t("tCouldNotGrantTime"), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.grantingExtra = false;
      }
    },

    // Extra time for one app limit or app group, for today only. The saved limit is not touched:
    // the server keeps the raise beside it with today's date, and from midnight it counts for
    // nothing, so there is no setting to remember to put back.
    grantAppExtra(kind, name, mins) {
      return this.postAppExtra(
        "/api/app-extra",
        { kind: kind, name: name, minutes: mins },
        this.tf("tAppExtraGranted", this.limitName(kind, name), mins),
        this.t("tCouldNotGrantTime"),
      );
    },
    // Back to the usual limit now rather than at midnight. When more than the usual limit has
    // been used today, that closes the program at the next check, so ask first, as a save that
    // closes something does: the ✕ is small, and a mistaken tap would end his game.
    async undoAppExtra(kind, row) {
      const name = this.limitName(kind, row.name);
      const usual = row.limit_mins - row.extra_mins;
      if (row.used_mins >= usual && !confirm(this.tf("tConfirmTakeBackCloses", name, row.used_mins, usual))) {
        return;
      }
      return this.postAppExtra(
        "/api/app-extra/undo",
        { kind: kind, name: row.name },
        this.tf("tTodaysExtraTakenBack", name),
        this.t("tCouldNotTakeBack"),
      );
    },
    // The round trip both share. A refusal shows the server's reason, which names the limit or the
    // bound; anything else falls back to the action's own sentence.
    async postAppExtra(url, body, done, failed) {
      this.grantingAppExtra = true;
      try {
        const r = await this.postJSON(url, body);
        if (r.ok) {
          this.toast(done, "success");
          // The catch keeps a body that does not parse from reading as a failed raise; what it
          // returns is never read, since `noteOtherLimit` passes over any empty answer.
          // Stryker disable next-line ArrowFunction: `undefined` and `{}` both carry no note
          this.noteOtherLimit(await r.json().catch(() => ({})));
          this.loadToday();
          this.loadUsage();
          // Taking a raise back sends no minutes, and gives nothing to ask about.
          if (body.minutes) this.checkStillCloses(body.minutes);
        } else if (r.status === 400 || r.status === 404) {
          this.toast(await this.rejection(r, failed), "error");
        } else {
          this.toast(failed, "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.grantingAppExtra = false;
      }
    },
    // How a limit is named to a parent: an app by its friendly name, a group by the name they
    // gave it.
    limitName(kind, name) {
      return kind === "app" ? this.appLabel(name) : name;
    },
    // The line under a row raised today, or "" for a row that was not.
    appExtraLabel(row) {
      return row.extra_mins > 0 ? this.tf("extraTodayUntilMidnight", row.extra_mins) : "";
    },
    // What a +15 / +30 / +60 button says to a screen reader: which limit it raises, since every
    // row has the same three.
    moreTodayLabel(kind, name, mins) {
      return this.tf("tAppExtraGranted", this.limitName(kind, name), mins);
    },
    takeBackLabel(kind, name) {
      return this.tf("takeBackTodaysExtra", this.limitName(kind, name));
    },
    // Worth a message more than any other list here. Both surfaces for a pending request — the
    // header badge and the card itself — are hidden when the list is empty, so a failed load is
    // pixel-identical to "your child has asked for nothing". That is the one thing this screen
    // exists to tell a parent, and the failure to tell them is otherwise completely silent.
    loadTimeRequests() {
      const done = this.loadList("/api/time-requests", "timeRequests", null, this.t("tFailedLoadTimeRequests"));
      return done.finally(() => {
        this.requestsAsked = true;
        // The one place a pending count changes on its own. A parent with the dashboard open in a
        // background tab now learns a request arrived without looking at the page — which is the
        // whole of what this product can offer without sending anything outside the house.
        this.syncTitle();
      });
    },
    loadCodes() {
      return this.loadList("/api/time-codes", "codes", "loadingCodes", this.t("tFailedLoadCodes"));
    },

    async issueCode() {
      this.issuingCode = true;
      try {
        const r = await this.postJSON("/api/time-codes", { minutes: this.newCodeMins });
        if (r.ok) {
          const j = await r.json().catch(() => ({}));
          this.toast(this.tf("tCodeWorth", j.code, j.minutes), "success");
          this.loadCodes();
        } else if (r.status === 400) {
          this.toast(await this.rejection(r, this.t("tCouldNotGenerateACode")), "error");
        } else {
          this.toast(this.t("tCouldNotGenerateACode"), "error");
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      } finally {
        this.issuingCode = false;
      }
    },

    async copyCode(code) {
      try {
        await navigator.clipboard.writeText(code);
        this.toast(this.t("tCodeCopied"), "success");
      } catch {
        this.toast(this.t("tCopyFailedSelectManually"), "error");
      }
    },

    // `decision` is the literal "approve" or "deny", not a boolean. It was a boolean, and the
    // wrong-argument case granted the child time: any truthy value — including the *string*
    // "deny" — took the approve branch. That is the wrong direction to fail in for a parental
    // control, and it is not hypothetical; it happened while exercising this page, and the log
    // recorded an approval for a request that had been denied. Anything not exactly "approve"
    // now denies.
    //
    // `minutes` is how many to give, and only an approval sends it.
    async resolveTimeRequest(id, decision, minutes) {
      const approve = decision === "approve";
      const verb = approve ? "approve" : "deny";
      try {
        const url = `/api/time-requests/${id}/${verb}`;
        const r = await (approve ? this.postJSON(url, { minutes }) : fetch(url, { method: "POST" }));
        if (r.ok) {
          const j = await r.json().catch(() => ({}));
          this.toast(approve ? `Granted ${j.minutes ?? ""} min` : "Denied", "success");
          if (approve) this.noteOtherLimit(j);
          this.loadTimeRequests();
          if (approve) {
            this.loadUsage();
            this.checkStillCloses(j.minutes);
          }
        } else {
          // 400 is the server saying nothing with that id is waiting: answered on another device, or
          // its day is over. Either way the row on screen is wrong, so the list is read again.
          this.toast(
            r.status === 400 ? this.t("tRequestNoLongerWaiting") : this.t("tCouldNotUpdateRequest"),
            "error",
          );
          this.loadTimeRequests();
        }
      } catch {
        this.toast(this.t("tRequestFailed"), "error");
      }
    },

    usageDetail(e) {
      if (e.event === "screentime_daily")
        return `${e.minutes_used ?? "?"}/${e.budget ?? "?"} min`;
      // Which limit was raised or set back matters more than the minutes: two raises in one
      // evening are otherwise two identical rows.
      if (e.event === "app_extra_granted") return `${this.limitName(e.kind, e.name)}: +${e.minutes} min`;
      if (e.event === "app_extra_undone") return this.limitName(e.kind, e.name);
      // A countdown row says which limit warned and what it promised, by the name the popup used,
      // rather than the reason tag (or nothing, for the PC's and bedtime's).
      if (e.event === "app_countdown") return this.tf("tLimitMinLeft", e.limit, e.minutes_remaining);
      if (e.event === "budget_countdown" || e.event === "curfew_countdown")
        return this.tf("tMinLeft", e.minutes_remaining);
      if (e.reason) return e.reason;
      if (e.minutes != null) return `${e.minutes} min`;
      return "—";
    },

    // Shared by the "Today" panel banner and the screen-time card, so the two can never
    // disagree about what counts as stale.
    //
    // `== null`, so an absent age counts as stale alongside an explicit null. This used to be
    // `=== null` to stop the warning flashing on every page load, because the initial `today`
    // literal carries no `enforcer_age_secs` key and `undefined` would have matched. That
    // suppressed the flash and the real signal together: `loadToday()` routes through
    // `loadList`, which swallows a failed fetch, so a load that never succeeds leaves `today`
    // at its initial value forever — and the dashboard reported healthy enforcement for a
    // service it could not reach at all. The flash is now prevented by `todayAsked` below,
    // which says whether an answer has been *attempted*, rather than by reading "no answer" as
    // "a good answer".
    // Which urgency the remaining-time indicators show, as a daisyUI suffix.
    //
    // Extracted because the summary strip and the Today card must never disagree about when time
    // is "nearly gone" — a strip saying amber above a bar saying green is worse than either alone,
    // and the inline ternary this replaces was already written out once and about to be twice.
    // Pure, so the thresholds are testable without a browser.
    budgetTone(remaining) {
      if (remaining === null || remaining === undefined) return "primary";
      if (remaining === 0) return "error";
      if (remaining <= BUDGET_LOW_MINS) return "warning";
      return "primary";
    },

    // Tone for a per-app or per-group limit bar. A different decision from `budgetTone`, and
    // deliberately not folded into it: this one is binary — a limit is reached or it is not — with
    // no amber band, because a per-app limit has no equivalent of the child's 15-minute warning.
    // Named anyway, because the expression was written out byte-identically in two places, and the
    // next per-limit bar would have made it three.
    limitTone(used, limit) {
      return used >= limit ? "error" : "primary";
    },

    isEnforcerStale(age) {
      return age == null || age > ENFORCER_STALE_SECS;
    },

    // The enforcer heartbeat, already served by /api/usage/today. A stale or absent value
    // means the figures below may be missing days rather than showing light use.
    //
    // Silent until the first attempt finishes, so the warning never appears on a page that
    // simply has not loaded yet. After that it reports honestly, including when the load failed.
    stEnforcementStale() {
      return this.todayAsked && this.isEnforcerStale(this.today?.enforcer_age_secs);
    },

    // The sentence after "Enforcement may not be running." Three states, not two, and they point
    // at different things: a service that answered and is late, a service that answered and has
    // never ticked, and a service that did not answer at all. The third only became reachable
    // when the staleness check stopped reading "no answer" as a good answer — and the markup then
    // rendered "No check-in for NaN min.", because it divided an absent age by 60.
    //
    // Returns the whole sentence so the markup is a bare method call: no template literal and no
    // `Math` in an attribute, which is also the form the CSP build needs (O8).
    enforcementDetail() {
      const age = this.today?.enforcer_age_secs;
      if (age === undefined) return "The dashboard could not reach the service to ask.";
      if (age === null) return "The background checks haven't reported yet.";
      return `No check-in for ${Math.round(age / 60)} min.`;
    },

    // Unix *seconds* as a short, human date. Distinct from `fmtTime`, which takes milliseconds:
    // the sessions API speaks seconds because that is what the session store records, and feeding
    // those to `fmtTime` silently renders every date in January 1970 rather than failing.
    fmtWhen(secs) {
      if (!secs) return "\u2014";
      const d = new Date(secs * 1000);
      return isNaN(d.getTime()) ? "\u2014" : d.toLocaleDateString();
    },

    // The clock time alone, for a row that can only be from today. 24-hour, as the curfew card is.
    fmtClock(ts) {
      if (!ts) return "—";
      const d = new Date(ts);
      return isNaN(d.getTime())
        ? ts
        : d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
    },

    fmtTime(ts) {
      if (!ts) return "—";
      const d = new Date(ts);
      return isNaN(d.getTime()) ? ts : d.toLocaleString();
    },

    fmtBytes(b) {
      if (!b) return "—";
      const u = ["B", "KB", "MB", "GB"];
      let i = 0;
      while (b >= 1024 && i < u.length - 1) { b /= 1024; i++; }
      return `${b.toFixed(i ? 1 : 0)} ${u[i]}`;
    },
  };
}
