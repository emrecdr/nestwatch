// Tests for the pure decision and formatting methods in `assets/app.js`.
//
// Why these and not others: the dashboard's script is where the parent's *reading* of the system
// is decided — is enforcement alive, is this build current, how much time was used. Those answers
// are computed by a handful of small functions that need no browser, and until now nothing
// checked any of them. The methods that drive the DOM or the network are deliberately out of
// scope; see harness.js.
//
// Run with `npm test` in `web/`. No test framework is installed — this is `node:test`, which
// ships with Node, so the JavaScript side stays a zero-dependency addition to a project whose
// build has been one CSS compile.

import test from "node:test";
import assert from "node:assert/strict";
import { withState, loadApp, READS_SOURCE } from "./harness.js";
// For the i18n guards at the foot of this file, which read the tables and the script as text rather than
// standing up a DOM — the same trade harness.js records for the rest of app.js.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
// The dashboard's own comment stripper, reused rather than re-implemented: the bound-method scan
// below must not read a sentence out of a comment, and `//` inside a URL is exactly the case a
// regex gets wrong. `strip-comments.test.js` already covers it, and importing it runs no build.
import { stripHtml, stripJs } from "../scripts/strip-comments.mjs";

// One spelling of the path to a shipped asset, matching `contrast.test.js`. It was written out
// four different ways in this file.
const asset = (name) =>
  readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "..", "assets", name), "utf8");

// Every `t('key')` the markup calls. At module scope because two guards below need it and the
// lookbehind had to be fixed in both of them.
//
// That lookbehind is load-bearing: without it, `t` matches the last letter of any identifier
// ending in one. `$el.closest('dialog')` reported `dialog` as a missing translation key — a false
// positive on markup that calls no translator at all, and the kind that gets a guard deleted
// rather than fixed. `closest`, `insertAt`, `at`, `split` are all one edit away.
const T_IN_MARKUP = /(?<![A-Za-z0-9_$])t\('([A-Za-z0-9]+)'\)/g;

// --- compareVersions -------------------------------------------------------
//
// This decides whether the dashboard tells a parent they are behind. Getting it wrong in the
// "looks current" direction is the bad one: it means a security fix has shipped, the parent is
// told nothing, and the machine stays on the old build. The string comparison this replaced
// ("0.2.10" < "0.2.9") is exactly the bug worth pinning against.

test("compareVersions orders releases numerically, not as strings", () => {
  const app = loadApp();
  assert.equal(app.compareVersions("0.2.3", "0.2.4"), -1, "older is less");
  assert.equal(app.compareVersions("0.2.4", "0.2.3"), 1, "newer is greater");
  assert.equal(app.compareVersions("0.2.3", "0.2.3"), 0, "equal is zero");
  // The case a lexicographic compare gets backwards.
  assert.equal(app.compareVersions("0.2.9", "0.2.10"), -1, "10 comes after 9");
  assert.equal(app.compareVersions("0.9.0", "0.10.0"), -1, "minor 10 comes after 9");
});

test("compareVersions tolerates a leading v and uneven lengths", () => {
  const app = loadApp();
  // GitHub's tag_name carries the v; the local version does not.
  assert.equal(app.compareVersions("v0.2.3", "0.2.3"), 0, "leading v is not a difference");
  assert.equal(app.compareVersions("0.2", "0.2.0"), 0, "missing parts read as zero");
  assert.equal(app.compareVersions("0.2", "0.2.1"), -1, "missing parts still compare");
});

test("compareVersions stays coherent on a tag it cannot fully parse", () => {
  // What `parseInt(n, 10) || 0` is actually for. Without it the subtraction yields NaN, `NaN !==
  // 0` is true, and the function answers "greater" for *both* orderings of the same pair — so a
  // release candidate on GitHub would tell a parent they are behind a version they already have.
  // Asserting the symmetry rather than one blessed answer: the point is that the result is a
  // consistent ordering, not which side of it a suffix lands on.
  const app = loadApp();
  const pairs = [["0.3.0-rc1", "0.3.0"], ["abc", "0.2.3"], ["0.2.3", ""]];
  for (const [a, b] of pairs) {
    const forward = app.compareVersions(a, b);
    const back = app.compareVersions(b, a);
    // Summed rather than negated: the two must cancel, and `assert.equal` compares with
    // `Object.is`, under which `-0` is not `0` — so asserting `forward === -back` fails on the
    // equal case for a reason that has nothing to do with version ordering.
    assert.equal(forward + back, 0, `compareVersions(${a}, ${b}) must be the reverse of (${b}, ${a})`);
  }
});

// --- isEnforcerStale -------------------------------------------------------
//
// `heartbeat.rs` calls a silently dead enforcer "the worst failure this product can have". This
// is the browser half of reporting it, and the `null` case is the one that matters most: it means
// the enforcer never checked in at all, which after a tick's uptime means the loops never
// started. Reading that as "fine" would hide a total enforcement failure behind a normal-looking
// dashboard.

test("isEnforcerStale treats never-reported as stale, not as fresh", () => {
  const app = loadApp();
  assert.equal(app.isEnforcerStale(null), true, "null means it never checked in");
});

test("isEnforcerStale draws the line at the shared threshold", () => {
  const app = loadApp();
  assert.equal(app.isEnforcerStale(0), false, "just beat");
  assert.equal(app.isEnforcerStale(149), false, "inside the window");
  assert.equal(app.isEnforcerStale(150), false, "exactly at the threshold is not yet stale");
  assert.equal(app.isEnforcerStale(151), true, "past it");
  assert.equal(app.isEnforcerStale(86_400), true, "a day later");
});

test("isEnforcerStale treats an absent age as stale, not as healthy", () => {
  // The regression this pins: `=== null` let `undefined` fall through both arms and return
  // false. The initial `today` literal has no `enforcer_age_secs` key, and `loadList` swallows a
  // failed fetch — so a load that never succeeded reported healthy enforcement for a service the
  // page could not reach.
  const app = loadApp();
  assert.equal(app.isEnforcerStale(undefined), true, "no answer is not a good answer");
});

// The two properties below are in tension, and the bug was fixing one by breaking the other.
// Both are asserted so neither can be traded away silently.

test("stEnforcementStale stays quiet until the first attempt has finished", () => {
  const app = withState({ todayAsked: false, today: {} });
  assert.equal(app.stEnforcementStale(), false, "a page that has not loaded yet is not evidence");
});

test("stEnforcementStale warns once an attempt finished without an age", () => {
  // Reached when the fetch failed: loadToday marks the attempt done, `today` keeps its initial
  // literal, and that literal has no age in it.
  const app = withState({ todayAsked: true, today: {} });
  assert.equal(app.stEnforcementStale(), true, "asked, and the answer never came");
});

test("stEnforcementStale follows the age once one is known", () => {
  assert.equal(withState({ todayAsked: true, today: { enforcer_age_secs: 10 } }).stEnforcementStale(), false);
  assert.equal(withState({ todayAsked: true, today: { enforcer_age_secs: 999 } }).stEnforcementStale(), true);
  assert.equal(
    withState({ todayAsked: true, today: { enforcer_age_secs: null } }).stEnforcementStale(),
    true,
    "an explicit null means the enforcer never checked in",
  );
});

test("enforcementDetail says which of the three things went wrong", () => {
  // The NaN case is the one that shipped for as long as the banner was reachable at all: the
  // markup divided an absent age by 60 and rendered "No check-in for NaN min."
  assert.equal(
    withState({ today: {} }).enforcementDetail(),
    "The dashboard could not reach the service to ask.",
    "no answer at all",
  );
  assert.equal(
    withState({ today: { enforcer_age_secs: null } }).enforcementDetail(),
    "The background checks haven't reported yet.",
    "answered, but the enforcer has never ticked",
  );
  assert.equal(
    withState({ today: { enforcer_age_secs: 600 } }).enforcementDetail(),
    "No check-in for 10 min.",
    "answered, and it is late",
  );
});

test("enforcementDetail never renders NaN, whatever the age is", () => {
  for (const age of [undefined, null, 0, 59, 600, 86_400]) {
    const text = withState({ today: { enforcer_age_secs: age } }).enforcementDetail();
    assert.doesNotMatch(text, /NaN|undefined|\[object/, `age ${String(age)} produced: ${text}`);
  }
});

// --- resolveTimeRequest ----------------------------------------------------
//
// Not a pure method — it posts — so what is tested is only which endpoint it decides on. That is
// the part that went wrong: the parameter was a boolean, so any truthy value approved, and the
// string "deny" is truthy. Approving a request a parent denied is the wrong direction to fail in.

/** An app whose fetch records the URLs it was given and always reports failure. */
function appRecordingFetch() {
  const calls = [];
  const app = loadApp({ fetch: async (url) => (calls.push(url), { ok: false }) });
  app.toast = () => {};
  app.loadTimeRequests = () => {}; // read again after a failure, which is another test's subject
  return { app, calls };
}

test("resolveTimeRequest denies anything that is not exactly an approval", async () => {
  const { app, calls } = appRecordingFetch();
  const decisions = ["deny", "", null, undefined, "nonsense", true, 1, {}];
  for (const decision of decisions) {
    await app.resolveTimeRequest("req-1", decision);
  }
  assert.equal(calls.length, decisions.length, "every call reached the endpoint");
  const approved = calls.filter((u) => u.endsWith("/approve"));
  assert.deepEqual(approved, [], `these decisions approved: ${JSON.stringify(approved)}`);
});

test("resolveTimeRequest approves on the literal approval", async () => {
  const { app, calls } = appRecordingFetch();
  await app.resolveTimeRequest("req-1", "approve");
  assert.equal(calls.length, 1);
  assert.ok(calls[0].endsWith("/req-1/approve"), `posted to ${calls[0]}`);
});

test("a request that is no longer waiting is said to be gone, and the list is read again", async () => {
  // At midnight the server forgets a request the page still shows. Answering it changed nothing,
  // and the row must not stay there to be pressed again.
  for (const [status, said] of [
    [400, "That request is no longer waiting"],
    [500, "Could not update the request"],
  ]) {
    const toasts = [];
    let reloads = 0;
    const app = loadApp({ fetch: async () => ({ ok: false, status }) });
    app.toast = (text, kind) => toasts.push([text, kind]);
    app.loadTimeRequests = () => { reloads += 1; };
    await app.resolveTimeRequest("req-1", "approve");
    assert.deepEqual(toasts, [[said, "error"]]);
    assert.equal(reloads, 1, `after a ${status}`);
  }
});

test("an answer is sent, said, and read back, with today's minutes after an approval", async () => {
  for (const [decision, reloaded] of [
    ["approve", ["POST /api/time-requests/req-1/approve", "Granted 7 min (success)", "noted 7", "requests", "usage", "checked 7"]],
    ["deny", ["POST /api/time-requests/req-1/deny", "Denied (success)", "requests"]],
  ]) {
    const did = [];
    const app = loadApp({
      fetch: async (url, { method }) => {
        did.push(`${method} ${url}`);
        return { ok: true, json: async () => ({ minutes: 7 }) };
      },
    });
    app.toast = (text, kind) => did.push(`${text} (${kind})`);
    app.noteOtherLimit = (j) => did.push(`noted ${j.minutes}`);
    app.loadTimeRequests = () => did.push("requests");
    app.loadUsage = () => did.push("usage");
    app.checkStillCloses = (mins) => did.push(`checked ${mins}`);
    await app.resolveTimeRequest("req-1", decision);
    assert.deepEqual(did, reloaded, decision);
  }
});

test("an approval says how many minutes to give, and a denial does not", async () => {
  const sent = [];
  const app = loadApp({
    fetch: async (url, { body, headers }) => {
      sent.push([url.split("/").pop(), body, headers && headers["Content-Type"]]);
      return { ok: false };
    },
  });
  app.toast = () => {};
  app.loadTimeRequests = () => {};
  await app.resolveTimeRequest("req-1", "approve", 15);
  await app.resolveTimeRequest("req-1", "deny", 15);
  assert.deepEqual(sent, [
    ["approve", '{"minutes":15}', "application/json"],
    ["deny", undefined, undefined],
  ]);
});

test("a request is offered as asked, until another amount is chosen for it", () => {
  const app = loadApp();
  const [first, second] = [{ id: "r1", minutes: 30 }, { id: "r2", minutes: 20 }];
  assert.equal(app.minutesToGive(first), 30);

  // A string, because that is what a <select> hands over.
  app.chooseMinutes("r1", "15");
  assert.equal(app.minutesToGive(first), 15);
  assert.equal(app.minutesToGive(second), 20, "the choice belongs to one request");

  // The list is read again every minute, and brings new objects for the same requests.
  assert.equal(app.minutesToGive({ id: "r1", minutes: 30 }), 15, "kept when the list is read again");
});

test("the amounts on offer include the one that was asked for, in order and once", () => {
  const app = loadApp();
  const offered = (minutes) => Array.from(app.amountsToGive({ id: "r", minutes }));
  const usual = offered(30);
  assert.ok(usual.includes(15) && usual.includes(60), "less and more than was asked");
  assert.deepEqual(usual, [...new Set(usual)].sort((a, b) => a - b));
  assert.deepEqual(offered(60), usual, "an amount already offered is not listed twice");
  const odd = offered(25);
  assert.deepEqual(odd, [...usual, 25].sort((a, b) => a - b));
  assert.deepEqual(offered(240), [...usual, 240], "the most a child can ask for");
  assert.ok(usual[0] >= 1 && usual.at(-1) <= 240, "the service takes every one of them");
});

test("an answer that never reached the PC says so", async () => {
  const toasts = [];
  const app = loadApp({ fetch: async () => { throw new TypeError("offline"); } });
  app.toast = (text, kind) => toasts.push([text, kind]);
  await app.resolveTimeRequest("req-1", "approve");
  assert.deepEqual(toasts, [["Request failed", "error"]]);
});

test("the buttons that answer a request are not in a table", READS_SOURCE, () => {
  // They were, in its last column, and on a phone that column sat past the right edge of the card
  // with nothing to show it was there. Nothing here lays a page out, so what is held is the cause.
  const html = asset("index.html").replace(/<!--[\s\S]*?-->/g, "");
  const card = html.split("<section").find((s) => s.includes("resolveTimeRequest"));
  assert.ok(card, "found the card the buttons are on");
  const upTo = card.slice(0, card.indexOf("resolveTimeRequest"));
  assert.ok(upTo.includes("timeRequestRows"), "read the row the buttons belong to");
  assert.doesNotMatch(upTo, /<table|overflow-/);
});

test("a request shows the clock time it was made at, for it can only be from today", () => {
  const app = loadApp();
  const made = new Date(2026, 11, 25, 9, 5);
  assert.equal(app.fmtClock(made.toISOString()), "09:05");
  assert.equal(app.fmtClock(""), "—");
  assert.equal(app.fmtClock("not a time"), "not a time");
});

// --- loadList --------------------------------------------------------------
//
// Every list on the dashboard arrives through this one method, so its failure mode is the whole
// dashboard's failure mode. Three callers pass an error message that could never fire: only a
// *thrown* exception reached the toast, and an HTTP error status does not throw. A 500 left the
// field at whatever it already held and said nothing — which on /api/time-requests renders
// identically to a child who has asked for nothing, on a screen whose entire job is to show that
// they did.

test("loadList surfaces an HTTP failure, not only a thrown one", async () => {
  const toasts = [];
  const app = loadApp({ fetch: async () => ({ ok: false, status: 500 }) });
  app.toast = (msg, kind) => toasts.push([msg, kind]);

  await app.loadList("/api/usage", "usage", null, "Failed to load usage history");

  assert.deepEqual(
    toasts,
    [["Failed to load usage history", "error"]],
    "a server error must reach the parent, not leave the card looking merely empty",
  );
});

test("loadList leaves the field alone when the server errors", async () => {
  const app = loadApp({ fetch: async () => ({ ok: false, status: 503 }) });
  app.toast = () => {};
  app.usage = [{ date: "2026-08-01" }];

  await app.loadList("/api/usage", "usage", null, "Failed to load usage history");

  assert.deepEqual(app.usage, [{ date: "2026-08-01" }], "a failed refresh must not blank the card");
});

// 401 is not a failure to report — it is the session ending, and the login screen says so already.
test("loadList treats 401 as a logout rather than an error to toast", async () => {
  const toasts = [];
  const app = loadApp({ fetch: async () => ({ ok: false, status: 401 }) });
  app.toast = (msg, kind) => toasts.push([msg, kind]);
  app.authed = true;

  await app.loadList("/api/usage", "usage", null, "Failed to load usage history");

  assert.equal(app.authed, false, "an expired session signs the parent out");
  assert.deepEqual(toasts, [], "a toast on top of the login screen is noise, not information");
});

// The spinner must stop whichever way the request ended, or a failed load reads as a load that is
// still going and the parent waits for something that is never coming.
test("loadList clears its loading flag after a failure", async () => {
  const app = loadApp({ fetch: async () => ({ ok: false, status: 500 }) });
  app.toast = () => {};

  await app.loadList("/api/usage", "usage", "loadingUsage", "Failed to load usage history");

  assert.equal(app.loadingUsage, false, "the spinner must not outlive the request");
});

// --- loadToday -------------------------------------------------------------
//
// `todayAsked` means "an attempt finished", including a failed one — which is exactly right for
// reaching the staleness warning, and exactly wrong for deciding whether the figures beside it can
// be trusted. Before a load succeeds, `today` is a literal of zeroes, and the card reads them out
// as fact: "0 min used today. No daily limit set — tracking only." A parent seeing that on a
// dashboard that could not reach the service is being told something nobody measured.
//
// `day` cannot stand in for this: a successful response carries `day: null` on a machine whose
// enforcer has not yet written a tally, so it means "no data recorded", not "no data received".

const okJson = (body) => async () => ({ ok: true, json: async () => body });

test("loadToday records the attempt but does not trust figures it never received", async () => {
  const app = loadApp({ fetch: async () => ({ ok: false, status: 500 }) });
  app.toast = () => {};

  await app.loadToday();

  assert.equal(app.todayAsked, true, "the attempt is recorded, so the staleness warning can fire");
  assert.equal(app.today, null, "a failed load must not license a confident zero");
});

test("loadToday trusts figures it did receive", async () => {
  const app = loadApp({ fetch: okJson({ day: "2026-08-24", budget_mins: 0, used_mins: 12 }) });
  app.toast = () => {};

  await app.loadToday();

  assert.notEqual(app.today, null);
  assert.equal(app.today.used_mins, 12);
});

// A response that legitimately has nothing recorded yet is still a response.
test("loadToday trusts a successful reply that carries no tally", async () => {
  const app = loadApp({ fetch: okJson({ day: null, budget_mins: 0, used_mins: 0 }) });
  app.toast = () => {};

  await app.loadToday();

  assert.notEqual(app.today, null, "'nothing recorded' is a measurement; 'no reply' is not");
});

// Once real figures are on screen, a failed refresh must not blank them — they are stale, not
// absent, and staleness already has its own warning.
test("figures already received survive a later failed refresh", async () => {
  let healthy = true;
  const app = loadApp({
    fetch: async () =>
      healthy ? { ok: true, json: async () => ({ used_mins: 12 }) } : { ok: false, status: 500 },
  });
  app.toast = () => {};

  await app.loadToday();
  healthy = false;
  await app.loadToday();

  assert.notEqual(app.today, null, "stale is not the same as never measured");
});

// Signing out has to forget the figures too, not just the session. `logout` already clears the
// process list, so the intent is established; `today` was simply missed. Left behind, the next
// sign-in renders the previous session's numbers as current until a fetch replaces them — and if
// the tab sat overnight, "current" means yesterday.
test("logging out forgets today's figures, not just the session", async () => {
  const app = loadApp({ fetch: okJson({ used_mins: 42, budget_mins: 60 }) });
  app.toast = () => {};

  await app.loadToday();
  assert.notEqual(app.today, null, "precondition: figures were loaded");

  await app.logout();

  assert.equal(app.authed, false);
  assert.equal(
    app.today,
    null,
    "the next sign-in must not present the last one's numbers as today's",
  );
});

// --- anyRulesSet -----------------------------------------------------------
//
// Drives the "no limits are set" empty state. A false positive here tells a parent limits are in
// place when nothing is enforced.

const NO_RULES = {
  rules: { daily_budget_mins: 0, budget_by_weekday: null, blocklist: [] },
  appLimitRows: [],
  groupRows: [],
};

test("anyRulesSet is false when nothing is configured", () => {
  assert.equal(withState(NO_RULES).anyRulesSet(), false);
});

test("anyRulesSet ignores blank and zero entries", () => {
  const app = withState({
    ...NO_RULES,
    rules: { ...NO_RULES.rules, blocklist: ["", "   "] },
    appLimitRows: [{ name: "", mins: 0 }, { name: "game.exe", mins: 0 }],
    groupRows: [{ appsText: "  ", limit_mins: 30 }],
  });
  assert.equal(app.anyRulesSet(), false, "a half-filled row is not a rule");
});

test("anyRulesSet notices each kind of rule on its own", () => {
  const set = (over) => withState({ ...NO_RULES, ...over }).anyRulesSet();
  assert.equal(set({ rules: { ...NO_RULES.rules, daily_budget_mins: 60 } }), true, "daily budget");
  assert.equal(set({ rules: { ...NO_RULES.rules, budget_by_weekday: [0, 0, 0, 0, 0, 0, 90] } }), true, "per-weekday");
  assert.equal(set({ rules: { ...NO_RULES.rules, blocklist: ["game.exe"] } }), true, "blocklist");
  assert.equal(set({ appLimitRows: [{ name: "game.exe", mins: 30 }] }), true, "per-app limit");
  assert.equal(set({ groupRows: [{ appsText: "a.exe", limit_mins: 30 }] }), true, "group limit");
});

test("anyRulesSet counts a group with only words", () => {
  const set = (row) => withState({ ...NO_RULES, groupRows: [row] }).anyRulesSet();
  assert.equal(set({ appsText: "", wordsText: "roblox", limit_mins: 60 }), true, "a word-only group");
  assert.equal(set({ appsText: "", wordsText: " , ", limit_mins: 60 }), false, "only blank entries");
  assert.equal(set({ appsText: "", wordsText: "roblox", limit_mins: 0 }), false, "no limit");
});

// --- Words on a group (docs/WORDS-IN-GROUPS.md) ------------------------------------------------
//
// The dashboard keeps no copy of the word rules: what a word matches is asked of the server, which
// answers with the enforcer's own rule on the real owner snapshot (`POST /api/rules/words-preview`).
// What is left here is splitting the field and showing the answer.

test("groupWordList separates words by commas only, so a phrase is not split into broader words", () => {
  const app = loadApp();
  assert.deepEqual([...app.groupWordList("%Roblox%, Roblox Studio ,now.gg, ,")], ["%Roblox%", "Roblox Studio", "now.gg"]);
  assert.deepEqual([...app.groupWordList("")], []);
  assert.deepEqual([...app.groupWordList(undefined)], []);
});

/** An app whose `fetch` answers the preview with `answer`, recording what it was asked. */
function previewApp(answer) {
  const asked = [];
  const app = loadApp({
    fetch: async (url, init) => {
      asked.push({ url, body: JSON.parse(init.body) });
      if (answer instanceof Error) throw answer;
      return { ok: answer.ok ?? true, json: async () => answer.body };
    },
  });
  app.lang = "en";
  return { app, asked };
}

test("previewWords asks the server and shows what it answered", async () => {
  const { app, asked } = previewApp({ body: { programs: ["RobloxPlayerBeta.exe"] } });
  const row = { wordsText: "%roblox%, now.gg" };
  await app.previewWords(row);
  assert.equal(asked.length, 1);
  assert.equal(asked[0].url, "/api/rules/words-preview");
  assert.deepEqual(asked[0].body, { words: ["%roblox%", "now.gg"] });
  assert.equal(app.wordPreviewText(row), "Running now with these words in the name: RobloxPlayerBeta.exe");
});

test("an empty answer says nothing matches, but only for the words it was asked about", async () => {
  const { app } = previewApp({ body: { programs: [] } });
  const row = { wordsText: "zzz" };
  await app.previewWords(row);
  assert.equal(app.wordPreviewText(row), "Nothing running now has these words in its name.");
  row.wordsText = "zzz, host";
  assert.equal(app.wordPreviewText(row), "", "an answer about other words must not be shown");
});

// The preview is the safeguard against a word that is too broad, so an answer that never arrived —
// a failed request, an owner lookup the server could not make — must not read as "nothing matches".
test("an unknown answer shows no line at all", async () => {
  for (const answer of [
    { body: { programs: null } },
    { ok: false, body: { error: "boom" } },
    new Error("offline"),
  ]) {
    const { app } = previewApp(answer);
    const row = { wordsText: "roblox" };
    await app.previewWords(row);
    assert.equal(app.wordPreviewText(row), "", JSON.stringify(answer));
  }
});

test("previewWords does not ask again for words it already has an answer for", async () => {
  const { app, asked } = previewApp({ body: { programs: ["RobloxPlayerBeta.exe"] } });
  const row = { wordsText: "roblox" };
  await app.previewWords(row);
  await app.previewWords(row);
  assert.equal(asked.length, 1, "focusing the field again re-asked for the same words");
  row.wordsText = "roblox, now.gg";
  await app.previewWords(row);
  assert.equal(asked.length, 2, "changed words must be asked about");
});

test("previewWords asks nothing for a field with no words", async () => {
  const { app, asked } = previewApp({ body: { programs: [] } });
  const row = { wordsText: " , " };
  await app.previewWords(row);
  assert.equal(asked.length, 0);
  assert.equal(app.wordPreviewText(row), "");
});

test("collapseRules keeps a group that has only words, and sends its words", () => {
  const app = withState({
    rules: { blocklist: [] },
    appLimitRows: [],
    groupRows: [
      { name: "Roblox", appsText: "", wordsText: "%roblox%, now.gg", limit_mins: 60 },
      { name: "Games", appsText: "Minecraft.exe", wordsText: "", limit_mins: 30 },
      { name: "Empty", appsText: " ", wordsText: " , ", limit_mins: 30 },
    ],
  });
  app.collapseRules();
  assert.deepEqual(JSON.parse(JSON.stringify(app.rules.app_groups)), [
    { name: "Roblox", apps: [], words: ["%roblox%", "now.gg"], limit_mins: 60 },
    { name: "Games", apps: ["Minecraft.exe"], words: [], limit_mins: 30 },
  ]);
});

test("loadRules shows a group's words back as typed", async () => {
  const app = loadApp({
    fetch: okJson({
      blocklist: [],
      app_limits: {},
      app_groups: [{ name: "Roblox", apps: [], words: ["%roblox%", "now.gg"], limit_mins: 60 }],
    }),
  });
  await app.loadRules();
  assert.equal(app.groupRows[0].wordsText, "%roblox%, now.gg");
  assert.equal(app.groupRows[0].appsText, "");
});

// --- fmtBytes --------------------------------------------------------------

test("fmtBytes scales units and shows a dash for nothing", () => {
  const app = loadApp();
  assert.equal(app.fmtBytes(0), "—", "zero is not '0 B'");
  assert.equal(app.fmtBytes(null), "—");
  assert.equal(app.fmtBytes(512), "512 B", "whole bytes carry no decimal");
  assert.equal(app.fmtBytes(1536), "1.5 KB");
  assert.equal(app.fmtBytes(5 * 1024 ** 3), "5.0 GB", "stops at GB");
});

// --- More-time requests: three states, not two -------------------------------------------------
//
// The card and its badge were both gated on `timeRequests.length > 0`, so a failed fetch left the
// field at `[]` and removed every surface the parent could have noticed anything on. It rendered
// identically to a child who had asked for nothing. A pending request has a person waiting behind
// it, which makes this the one panel where an invisible failure has a cost beyond the display.

test("showRequests hides the card once the service answers and nothing is pending", () => {
  const a = loadApp();
  a.timeRequests = [];
  a.requestsAsked = true;
  assert.equal(a.showRequests(), false, "an answered empty queue is just clutter");
});

test("showRequests shows the card when the answer never arrived", () => {
  const a = loadApp();
  a.timeRequests = null;
  a.requestsAsked = true;
  assert.equal(
    a.showRequests(),
    true,
    "a service we could not reach must not render as a quiet evening",
  );
});

test("showRequests stays quiet before the first attempt finishes", () => {
  const a = loadApp();
  a.timeRequests = null;
  a.requestsAsked = false;
  assert.equal(
    a.showRequests(),
    false,
    "the unknown state must not flash on every page load before the first response",
  );
});

test("showRequests shows the card when something is pending", () => {
  const a = loadApp();
  a.timeRequests = [{ id: "r1", minutes: 20 }];
  a.requestsAsked = true;
  assert.equal(a.showRequests(), true);
});

test("the badge reports a count only when it has one", () => {
  const a = loadApp();

  a.timeRequests = null;
  assert.equal(a.requestCount(), null, "unknown is not a number");
  assert.equal(a.requestBadge(), "requests ?", "a badge is an assertion; do not assert zero");

  a.timeRequests = [];
  assert.equal(a.requestCount(), 0);

  a.timeRequests = [{ id: "r1" }];
  assert.equal(a.requestBadge(), "1 request", "singular");

  a.timeRequests = [{ id: "r1" }, { id: "r2" }];
  assert.equal(a.requestBadge(), "2 requests", "plural");
});

// --- Signing out forgets the session ------------------------------------------------------------

test("resetSessionData clears every field holding fetched data", () => {
  const a = loadApp();
  a.processes = [{ pid: 1 }];
  a.today = { used_mins: 90 };
  a.todayAsked = true;
  a.timeRequests = [{ id: "r1" }];
  a.chooseMinutes("r1", 15);
  a.requestsAsked = true;
  a.audit = [{ event: "login" }];
  a.usage = [{ event: "lock" }];
  a.codes = [{ code: "AAAA1111" }];
  a.routines = ["Homework"];
  a.actShowAll = true;
  a.screentime = { days: [{ date: "2026-08-24" }], total_mins: 400, measured_days: 1,
                   daily_avg_mins: 400, prev_daily_avg_mins: 300, change_pct: 33 };

  a.resetSessionData();

  // Lengths and values, never `deepEqual` against a literal built here. `app.js` is evaluated in a
  // `vm` context, so an array it creates has that realm's `Array.prototype` and
  // `deepStrictEqual` rejects it as a different type — "same structure but not reference-equal"
  // against two empty arrays, which reads as a bug in the code rather than in the comparison.
  assert.equal(a.processes.length, 0);
  assert.equal(a.today, null);
  assert.equal(a.todayAsked, false);
  assert.equal(a.timeRequests, null, "unknown again, not an empty queue");
  assert.equal(a.minutesToGive({ id: "r1", minutes: 30 }), 30, "no choice left from before");
  assert.equal(a.requestsAsked, false);
  assert.equal(a.audit.length, 0);
  assert.equal(a.usage.length, 0);
  assert.equal(a.codes.length, 0);
  assert.equal(a.routines.length, 0);
  assert.equal(a.actShowAll, false);
  assert.equal(a.screentime.days.length, 0);
  assert.equal(a.screentime.total_mins, 0);
  assert.equal(a.screentime.daily_avg_mins, null);
  // The windowed totals too. These were the fields that exposed the duplicated literal: added to
  // the initial state and missed in the reset, they would have survived a sign-out alone.
  assert.equal(a.screentime.app_totals.length, 0);
  assert.equal(a.screentime.focus_totals.length, 0);
  assert.equal(a.screentime.page_totals.length, 0);
  assert.equal(a.screentime.group_totals.length, 0);
});

test("a signed-out component reports nothing pending rather than nothing known", () => {
  const a = loadApp();
  a.timeRequests = [{ id: "r1" }];
  a.requestsAsked = true;

  a.resetSessionData();

  assert.equal(
    a.showRequests(),
    false,
    "after a sign-out the previous session's requests must not still be on screen",
  );
});

// --- Curfew day picker -------------------------------------------------------------------------
//
// `Days::includes` on the Rust side treats an all-false selector as *every* day, which is right for
// the data model — an omitted `days` field must mean daily. The markup offers seven live checkboxes,
// so a parent can clear them all and get the opposite of what clearing them looks like it means. The
// consequence runs the wrong way: deselect Friday and Saturday to lift bedtime for the weekend,
// clear the last box doing it, and the PC shuts down on exactly those two evenings.

test("clearing every day says the window still applies every day", () => {
  const a = loadApp();
  const w = { days: { mon: false, tue: false, wed: false, thu: false, fri: false, sat: false, sun: false } };
  assert.equal(a.windowDayLabel(w), "Applies: every day");
  assert.equal(a.windowDaysImplicit(w), true, "and it is the accidental kind, worth flagging");
});

test("ticking every day also says every day, but not accidentally", () => {
  const a = loadApp();
  const w = { days: { mon: true, tue: true, wed: true, thu: true, fri: true, sat: true, sun: true } };
  assert.equal(a.windowDayLabel(w), "Applies: every day");
  assert.equal(
    a.windowDaysImplicit(w),
    false,
    "all seven ticked is the same outcome by deliberate choice — do not warn about it",
  );
});

test("a partial selection is named in weekday order, not click order", () => {
  const a = loadApp();
  // Deliberately out of order in the object, to prove the output follows dayOptions.
  const w = { days: { sat: true, tue: true, mon: false, wed: false, thu: false, fri: false, sun: false } };
  assert.equal(a.windowDayLabel(w), "Applies: Tue, Sat");
  assert.equal(a.windowDaysImplicit(w), false);
});

test("a window with no days object at all is treated as every day, not as a crash", () => {
  const a = loadApp();
  // Config written by an older build, or hand-edited: `days` absent entirely. Rust deserializes
  // that to all-false, which means daily — the UI must agree rather than throw.
  assert.equal(a.windowDayLabel({}), "Applies: every day");
  assert.equal(a.windowDaysImplicit({}), true);
});

test("every weekday has a two-character caption and a full accessible name", () => {
  const a = loadApp();
  assert.equal(a.dayOptions.length, 7);
  const shorts = a.dayOptions.map((d) => d.short);
  assert.equal(new Set(shorts).size, 7, "two letters, so no two days share a caption");
  for (const d of a.dayOptions) {
    assert.equal(d.short.length, 2, `${d.full} caption must be two characters`);
    assert.ok(d.full.length > 2, `${d.key} needs a full name for the screen reader`);
    assert.ok(d.full.startsWith(d.short), `${d.full} and ${d.short} must agree`);
  }
});

// --- Activity: the Day / Week / Month card ------------------------------------------------------
//
// What the parent came for: which apps, how long, for a day, a week or a month. The report is the
// server's; what is tested here is how the card reads it — which request it sends, how a bar is
// split, what an absent figure looks like, and what each label claims.

// Arrays made inside the `vm` realm fail `deepStrictEqual` against literals made here, so compare
// their JSON. See the note in the `resetSessionData` test.
const plain = (x) => JSON.parse(JSON.stringify(x));

const fa = (name, minutes) => ({ name, minutes });

// One row of the report, measured unless `minutes_used` is null.
const actDay = (date, minutes_used, focused = [], extra = {}) => ({
  date, measured: minutes_used != null, minutes_used, budget: null, over_budget: false,
  apps: [], focused, pages: [], groups: [], hours: null, today: false, ...extra,
});

// A week before today, as the server sends it.
// The app's own empty report with a week's dates, so a field the report gains reaches every test
// that starts from this one instead of leaving them on a shape the app never holds.
const WEEK = {
  ...plain(loadApp().screentime),
  period: "week", from: "2026-11-30", to: "2026-12-06",
  prev_from: "2026-11-23", prev_to: "2026-11-29",
};

// A component whose `fetch` answers `report` and records every URL it was asked for.
function actWithFetch(report = WEEK, globals = {}) {
  const seen = [];
  const a = loadApp({
    fetch: async (url) => {
      seen.push(url);
      return { ok: true, status: 200, json: async () => report };
    },
    ...globals,
  });
  return { a, seen };
}

function fakeStorage() {
  const store = {};
  return {
    store,
    localStorage: {
      getItem: (k) => (k in store ? store[k] : null),
      setItem: (k, v) => { store[k] = String(v); },
      removeItem: (k) => { delete store[k]; },
    },
  };
}

test("the activity request names the period and the date", async () => {
  const { a, seen } = actWithFetch();
  await a.loadScreentime();
  assert.equal(seen[0], "/api/screentime?period=day", "the first visit opens on today");

  await a.setActPeriod("week");
  assert.equal(seen[1], "/api/screentime?period=week", "today's week sends no date");

  await a.actBack();
  assert.equal(seen[2], "/api/screentime?period=week&date=2026-11-23", "back to the week before");

  await a.actGoToday();
  assert.equal(seen[3], "/api/screentime?period=week", "Today drops the date again");
});

// The minute poll, the tabs, the arrows and the bars all ask for this card, and answers can come
// back in any order.
test("a late answer to an earlier request does not replace the period on screen", async () => {
  const waiting = [];
  const a = loadApp({ fetch: (url) => new Promise((done) => waiting.push({ url, done })) });
  const answer = (i, period) =>
    waiting[i].done({ ok: true, status: 200, json: async () => ({ ...WEEK, period }) });

  const first = a.setActPeriod("month");
  const second = a.setActPeriod("day");
  answer(1, "day");
  assert.equal(await second, true);
  assert.equal(a.loadingScreentime, false);
  answer(0, "month");
  assert.equal(await first, false, "nobody is waiting for that answer any more");
  assert.equal(a.screentime.period, "day", "the card shows the tab that is lit");
});

test("an earlier request that fails late says nothing and leaves the spinner to the later one", async () => {
  const waiting = [];
  const a = loadApp({ fetch: () => new Promise((done, fail) => waiting.push({ done, fail })) });
  const said = [];
  a.toast = (m) => said.push(m);

  const first = a.setActPeriod("month");
  const second = a.setActPeriod("day");
  waiting[0].fail(new Error("network"));
  assert.equal(await first, false);
  assert.deepEqual(said, []);
  assert.equal(a.loadingScreentime, true, "the later request is still out");
  waiting[1].fail(new Error("network"));
  assert.equal(await second, false);
  assert.equal(said.length, 1, "the request on screen does report its failure");
  assert.equal(a.loadingScreentime, false);
});

test("stepping forward stops at the period that holds today", async () => {
  const { a, seen } = actWithFetch();
  a.screentime = { ...WEEK, includes_today: true };
  assert.equal(await a.actForward(), false, "there is no next period yet");
  assert.equal(seen.length, 0);

  a.screentime = { ...WEEK, includes_today: false };
  await a.actForward();
  assert.equal(seen[0], "/api/screentime?period=day&date=2026-12-07", "the day after the period ends");

  // The step is calendar arithmetic, so it has to cross a month end and a leap day correctly.
  a.screentime = { ...WEEK, to: "2026-02-28" };
  await a.actForward();
  assert.equal(seen[1], "/api/screentime?period=day&date=2026-03-01");
  a.screentime = { ...WEEK, to: "2028-02-28" };
  await a.actForward();
  assert.equal(seen[2], "/api/screentime?period=day&date=2028-02-29");
});

test("the chosen tab is remembered, and an unknown stored value falls back to day", async () => {
  const { store, localStorage } = fakeStorage();
  store["nw-activity"] = "month";
  assert.equal(loadApp({ localStorage }).actPeriod, "month");
  store["nw-activity"] = "year";
  assert.equal(loadApp({ localStorage }).actPeriod, "day", "an unrecognised tab is not a tab");
  assert.equal(loadApp().actPeriod, "day", "storage that is not there at all");

  delete store["nw-activity"];
  const { a } = actWithFetch(WEEK, { localStorage });
  await a.setActPeriod("week");
  assert.equal(store["nw-activity"], "week");
});

test("a bar is split into the top apps and the rest", () => {
  const a = loadApp();
  a.screentime = {
    ...WEEK,
    focus_totals: [fa("roblox.exe", 500), fa("chrome.exe", 300), fa("discord.exe", 50),
                   fa("minecraft.exe", 40), fa("notepad.exe", 30)],
  };
  const d = actDay("2026-12-01", 100, [fa("roblox.exe", 50), fa("chrome.exe", 30),
    fa("discord.exe", 5), fa("minecraft.exe", 5), fa("notepad.exe", 5)]);
  const segs = plain(a.actSegments(d));

  assert.deepEqual(segs.map((s) => s.name), ["roblox.exe", "chrome.exe", "discord.exe", "minecraft.exe", null]);
  assert.deepEqual(segs.map((s) => s.pct), [50, 30, 5, 5, 10],
    "Other is the fifth app and the time no app was in front");
  assert.deepEqual(segs.map((s) => s.cls), ["act-c1", "act-c2", "act-c3", "act-c4", "act-other"]);
  assert.deepEqual(plain(a.actTopApps), ["roblox.exe", "chrome.exe", "discord.exe", "minecraft.exe"]);
});

test("on-screen time above the day's total is scaled to fit", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, focus_totals: [fa("a.exe", 80), fa("b.exe", 40)] };
  const segs = plain(a.actSegments(actDay("2026-12-01", 60, [fa("a.exe", 80), fa("b.exe", 40)])));
  assert.ok(Math.abs(segs[0].pct - 2 * segs[1].pct) < 1e-9, "the apps keep their proportion");
  assert.ok(Math.abs(segs[0].pct + segs[1].pct - 100) < 1e-9, "and fill the bar exactly");
  assert.equal(segs[2].name, null);
  assert.equal(segs[2].pct, 0, "nothing is left over for Other");
});

test("a day with no on-screen figures is one neutral bar, labelled so", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, focus_totals: [fa("a.exe", 80)] };
  const blind = actDay("2026-12-02", 30, []);
  assert.equal(a.actBarClass(blind), "act-nofocus");
  assert.equal(plain(a.actSegments(blind)).length, 0, "no segment may claim an app nobody saw");
  assert.match(a.actBarLabel(blind), /wasn't recorded/);

  // The threshold is the server's five minutes (`FOCUS_EVIDENCE_SECS`), from both sides.
  assert.equal(a.actBarClass(actDay("2026-12-02", 5, [])), "act-nofocus", "five minutes is enough to expect figures");
  assert.notEqual(a.actBarClass(actDay("2026-12-02", 4, [])), "act-nofocus", "four minutes is not");
  assert.notEqual(a.actBarClass(actDay("2026-12-02", 30, [fa("a.exe", 30)])), "act-nofocus");
});

test("an unmeasured day is hatched, never a zero", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", 60), actDay("2026-12-02", null), actDay("2026-12-03", 0)] };
  const [, off, zero] = a.screentime.days;
  assert.equal(a.actBarClass(off), "st-nodata");
  assert.equal(a.actBarPct(off), 100, "the hatch fills the column");
  assert.equal(plain(a.actSegments(off)).length, 0);
  assert.match(a.actBarLabel(off), /not measured/);

  assert.notEqual(a.actBarClass(zero), "st-nodata", "a measured zero is a measurement");
  assert.equal(a.actBarPct(zero), 3, "and keeps a mark you can point at");
  assert.equal(a.actBarPct(a.screentime.days[0]), 100, "the heaviest day is full height");
});

test("the limit line sits at the budget's height, and only when there is one", () => {
  const a = loadApp();
  a.screentime = {
    ...WEEK,
    days: [actDay("2026-12-01", 120, [], { budget: 60, over_budget: true }),
           actDay("2026-12-02", 30, [], { budget: 0 }), actDay("2026-12-03", 30)],
  };
  const [over, zero, none] = a.screentime.days;
  assert.equal(a.actBudgetPct(over), 50);
  assert.equal(a.actBudgetPct(zero), null, "a zero budget draws no line");
  assert.equal(a.actBudgetPct(none), null);
  assert.match(a.actBarLabel(over), /over the limit/);
  assert.doesNotMatch(a.actBarLabel(none), /over the limit/);

  // A limit above every bar still has to land inside the chart.
  a.screentime.days = [actDay("2026-12-01", 120, [], { budget: 240 })];
  assert.equal(a.actBudgetPct(a.screentime.days[0]), 100);
  assert.equal(a.actBarPct(a.screentime.days[0]), 50, "the bars make room for the line");
});

test("choosing an app shows that app alone, day by day", () => {
  const a = loadApp();
  a.screentime = {
    ...WEEK,
    focus_totals: [fa("roblox.exe", 60), fa("chrome.exe", 60)],
    days: [
      actDay("2026-12-01", 100, [fa("roblox.exe", 60), fa("chrome.exe", 30)], { budget: 60 }),
      actDay("2026-12-02", 50, [fa("chrome.exe", 30)]),
      actDay("2026-12-03", null),
      actDay("2026-12-04", 20, []),
    ],
  };
  a.toggleActApp("roblox.exe");
  assert.deepEqual(plain(a.actAppDays()).map((x) => x.minutes), [60, 0, null, null],
    "0 where figures say it was not used; null where there are no figures");
  const [used, unused, off, blind] = a.screentime.days;
  assert.deepEqual(plain(a.actSegments(used)), [{ name: "roblox.exe", pct: 100, cls: "act-c1" }]);
  assert.equal(a.actBarPct(used), 100);
  assert.equal(a.actBarPct(unused), 3, "a day without it is a visible zero");
  assert.equal(a.actBarClass(off), "st-nodata");
  assert.equal(a.actBarClass(blind), "st-nodata", "no figures for that app is no figure, not zero");
  assert.equal(a.actBudgetPct(used), null, "the daily limit is not this app's");
  assert.match(a.actAppSummary(), /1 h/);

  a.toggleActApp("fortnite.exe");
  assert.ok(plain(a.actAppDays()).every((x) => x.minutes === 0 || x.minutes === null));
  assert.equal(a.actAppSummary(), "No use recorded in this period", "a day the PC was off is not a day of 0");

  a.toggleActApp("fortnite.exe");
  assert.equal(a.actApp, null, "choosing it again shows every app");
});

test("hours are read for one day, and are null for a day recorded before hours existed", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-01", 60, [], { hours: null })] };
  assert.equal(a.actHours, null);

  const hours = Array.from({ length: 24 }, () => 0);
  hours[20] = 45;
  hours[21] = 15;
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-01", 60, [], { hours })] };
  const h = plain(a.actHours);
  assert.equal(h.length, 24);
  assert.deepEqual(h[20], { h: 20, minutes: 45, pct: 100 });
  assert.equal(h[21].pct, 33);
  assert.equal(h[0].pct, 0);

  a.screentime = { ...WEEK, period: "week", days: [actDay("2026-12-01", 60, [], { hours })] };
  assert.equal(a.actHours, null, "a week is drawn by day, not by hour");
});

test("the app list shows ten until asked for all", () => {
  const a = loadApp();
  a.screentime = {
    ...WEEK,
    focus_totals: Array.from({ length: 12 }, (_, i) => fa("app" + i + ".exe", 120 - i * 10)),
  };
  const ten = plain(a.actApps);
  assert.equal(ten.length, 10);
  assert.equal(ten[0].pct, 100);
  assert.equal(ten[1].pct, 92, "relative to the heaviest");
  assert.deepEqual(ten.slice(0, 5).map((x) => x.cls), ["act-c1", "act-c2", "act-c3", "act-c4", ""],
    "the colour an app wears in the chart is the one it wears in the list");
  assert.equal(a.actHasMore, true);
  assert.match(a.actShowAllLabel(), /12/);
  assert.match(a.actAppsHeading(), /12/, "the heading counts every app, not the ten shown");
  a.actShowAll = true;
  assert.equal(plain(a.actApps).length, 12);
  assert.equal(a.actHasMore, false);

  // Exactly ten has nothing more to show; eleven does.
  a.actShowAll = false;
  a.screentime.focus_totals = a.screentime.focus_totals.slice(0, 10);
  assert.equal(a.actHasMore, false);
  a.screentime.focus_totals.push(fa("eleventh.exe", 1));
  assert.equal(a.actHasMore, true);
});

// The markup binds geometry as plain style strings, the form Alpine's CSP build accepts.
test("each bar's geometry is the style the markup binds", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", 120, [], { budget: 60, over_budget: true }), actDay("2026-12-02", 30)] };
  const [over, small] = a.screentime.days;
  assert.equal(a.actBarStyle(over), "height: 100%");
  assert.equal(a.actBarStyle(small), "height: 25%");
  assert.equal(a.actBudgetStyle(over), "bottom: 50%");
  assert.equal(a.actOverStyle(over), "bottom: calc(100% + 2px)", "the marker sits on top of its bar");
  assert.equal(a.actSegmentStyle({ pct: 37.5 }), "height: 37.5%");
  assert.equal(a.actAppBarStyle({ pct: 0 }), "width: 1%", "an app with a minute still shows");
  assert.equal(a.actHourStyle({ minutes: 0, pct: 0 }), "height: 0%");
  assert.equal(a.actHourStyle({ minutes: 1, pct: 2 }), "height: 4%", "a minute in an hour is visible");
  assert.equal(a.actHourLabel({ h: 23, minutes: 45 }), "23:00–00:00: 45 min");
});

// A bar's width must not say how far into the week it is. Drawn as the server sends it, a Tuesday
// week was two half-width bars, and every day redrew the chart's geometry.
test("a period still running keeps a slot for each day to come; a finished one has none", () => {
  const a = loadApp();
  a.screentime = {
    ...WEEK, from: "2026-12-07", to: "2026-12-13", includes_today: true,
    days: [actDay("2026-12-07", 66), actDay("2026-12-08", 90, [], { today: true })],
  };
  assert.deepEqual(plain(a.actComing), [
    { date: "2026-12-09" }, { date: "2026-12-10" }, { date: "2026-12-11" },
    { date: "2026-12-12" }, { date: "2026-12-13" },
  ]);
  a.screentime = {
    ...WEEK, period: "month", from: "2026-12-01", to: "2026-12-31", includes_today: true,
    days: [actDay("2026-12-30", 10, [], { today: true })],
  };
  assert.deepEqual(plain(a.actComing), [{ date: "2026-12-31" }], "the last day of the month is a slot too");
  a.screentime = { ...a.screentime, days: [actDay("2026-12-31", 10, [], { today: true })] };
  assert.deepEqual(plain(a.actComing), [], "today is the period's last day");
  a.screentime = { ...WEEK, days: [actDay("2026-11-30", 1), actDay("2026-12-06", 2)] };
  assert.deepEqual(plain(a.actComing), [], "a finished week has no days to come");
  a.screentime = { ...WEEK, period: "day", includes_today: true, from: "2026-12-08", to: "2026-12-08", days: [] };
  assert.deepEqual(plain(a.actComing), [], "nothing drawn, nothing to pad");
});

test("a week's bars are captioned by weekday, a month's every seventh day", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "week" };
  assert.equal(a.actBarCaption({ date: "2026-12-07" }), "M");
  a.screentime = { ...WEEK, period: "month" };
  assert.equal(a.actBarCaption({ date: "2026-12-01" }), "1");
  assert.equal(a.actBarCaption({ date: "2026-12-08" }), "8");
  assert.equal(a.actBarCaption({ date: "2026-12-02" }), "", "the rest stay blank, or a month is unreadable");
  a.lang = "tr";
  a.screentime = { ...WEEK, period: "week" };
  assert.equal(a.actBarCaption({ date: "2026-12-07" }), "P", "Pazartesi");
});

test("the change line says less, more or the same, and nothing without a baseline", () => {
  const a = loadApp();
  const line = (period, change_pct, prev) => {
    a.screentime = { ...WEEK, period, change_pct, prev_daily_avg_mins: prev };
    return a.actChangeLabel();
  };
  assert.match(line("week", -12, 100), /12% less/);
  assert.match(line("week", -12, 100), /week/);
  assert.match(line("week", 25, 100), /25% more/);
  assert.match(line("month", 25, 100), /month/);
  assert.match(line("day", 25, 100), /day/);
  assert.match(line("week", 0, 100), /same/i);
  assert.equal(line("week", null, null), "", "no earlier period, no comparison");
});

test("a limited app shows the time that counted toward its limit", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, app_totals: [fa("roblox.exe", 90)] };
  assert.equal(a.actOpenTimeLabel("roblox.exe"), "Counted toward its limit: 1 h 30 min");
  assert.equal(a.actOpenTimeLabel("chrome.exe"), "", "no limit, no open time");
});

test("from one day, an app's week is one step away", async () => {
  const { a, seen } = actWithFetch();
  a.actPeriod = "day";
  a.actDate = "2026-12-02";
  a.actApp = "roblox.exe";
  await a.setActPeriod("week");
  assert.equal(a.actPeriod, "week");
  assert.equal(a.actDate, "2026-12-02");
  assert.equal(a.actApp, "roblox.exe", "the app stays chosen");
  assert.equal(seen[0], "/api/screentime?period=week&date=2026-12-02");
});

test("a bar opens its day", async () => {
  const { a, seen } = actWithFetch();
  a.actPeriod = "month";
  await a.actOpenDay("2026-12-02");
  assert.equal(a.actPeriod, "day");
  assert.equal(seen[0], "/api/screentime?period=day&date=2026-12-02");
});

// The Today card used to say when the helper that reports on-screen time was not running. That
// figure lives on the Day tab now, so the explanation moves with it.
test("a day without app figures explains why, and today names the helper", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-08", 30, [], { today: true })] };
  assert.match(a.actNoFocusNote(), /helper/);
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-01", 30, [])] };
  assert.match(a.actNoFocusNote(), /wasn't recorded/);
  assert.doesNotMatch(a.actNoFocusNote(), /helper/, "a past day's cause is not knowable now");
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-01", 30, [fa("a.exe", 30)])] };
  assert.equal(a.actNoFocusNote(), "");
  a.screentime = { ...WEEK, period: "week", days: [actDay("2026-12-01", 30, [])] };
  assert.equal(a.actNoFocusNote(), "Which apps he used this week wasn't recorded.",
    "a week with no figures at all says why its app list is empty");
});

test("a period with nothing measured says so, and a measured one says nothing", () => {
  const a = loadApp();
  assert.equal(a.actEmptyNote(), "", "nothing has loaded yet, which is not 'nothing recorded'");
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", null), actDay("2026-12-02", null)], measured_days: 0 };
  assert.match(a.actEmptyNote(), /Nothing was recorded/);
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", 30), actDay("2026-12-02", null)], measured_days: 1 };
  assert.equal(a.actEmptyNote(), "");
});

test("the title names the period in the dashboard's language", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "month", from: "2026-12-01", to: "2026-12-31" };
  assert.match(a.actTitle(), /December 2026/);
  a.lang = "nl";
  assert.match(a.actTitle(), /december 2026/);
  a.lang = "en";
  a.screentime = { ...WEEK, period: "day", from: "2026-12-07", to: "2026-12-07" };
  assert.match(a.actTitle(), /Monday/);
  a.screentime = { ...WEEK };
  assert.match(a.actTitle(), /30 November/);
  assert.match(a.actTitle(), /6 December 2026/);
  assert.equal(loadApp().actTitle(), "", "nothing loaded, no title");
});

// A week holding every state a bar can be in, for the key and the labels below.
const EVERY_STATE = () => ({
  ...WEEK,
  focus_totals: [fa("chrome.exe", 50), fa("robloxplayerbeta.exe", 40), fa("a.exe", 5), fa("b.exe", 4), fa("c.exe", 1)],
  days: [
    actDay("2026-11-30", 60, [fa("chrome.exe", 30), fa("robloxplayerbeta.exe", 20)], { budget: 120 }),
    actDay("2026-12-01", 90, [fa("robloxplayerbeta.exe", 20)], { budget: 60, over_budget: true }),
    actDay("2026-12-02", 30, []),
    actDay("2026-12-03", null),
    actDay("2026-12-04", 4, []),
    actDay("2026-12-05", 0, []),
    actDay("2026-12-06", 45, [fa("chrome.exe", 20)]),
  ],
});

test("the key names the top apps, Other, the day states, and only the limit marks the bars carry", () => {
  const a = loadApp();
  a.screentime = EVERY_STATE();
  assert.deepEqual(plain(a.actLegend), [
    { label: "Google Chrome", cls: "act-c1" },
    { label: "Roblox", cls: "act-c2" },
    { label: "a", cls: "act-c3" },
    { label: "b", cls: "act-c4" },
    { label: "Other", cls: "act-other" },
    { label: "Apps not recorded", cls: "act-nofocus" },
    { label: "Not measured", cls: "st-nodata" },
    { label: "Daily limit", cls: "act-limit" },
    { label: "Over the limit", cls: "act-over" },
  ]);
  const tail = () => plain(a.actLegend).map((k) => k.cls).slice(-3);
  a.screentime = { ...EVERY_STATE(), days: [actDay("2026-11-30", 60, [fa("chrome.exe", 30)])] };
  assert.deepEqual(tail(), ["act-other", "act-nofocus", "st-nodata"], "no limit that week, no limit marks");
  a.screentime = { ...EVERY_STATE(), days: [actDay("2026-11-30", 60, [], { budget: 120 })] };
  assert.deepEqual(tail(), ["act-nofocus", "st-nodata", "act-limit"], "a limit kept: the line, not the marker");

  // One app: its own colour, and the hatch; a day's limit describes the day, not the app.
  a.screentime = EVERY_STATE();
  a.actApp = "robloxplayerbeta.exe";
  assert.deepEqual(plain(a.actLegend), [
    { label: "Roblox", cls: "act-c2" },
    { label: "Not measured", cls: "st-nodata" },
  ]);
  a.actApp = "c.exe";
  assert.deepEqual(plain(a.actLegend)[0], { label: "c", cls: "act-pick" }, "an app outside the top four");
});

// The key is right only while it names what the bars wear. Its classes and theirs are compared
// over a week holding every state, so a restyled bar fails here rather than leaving its swatch.
test("the key's swatches are exactly the classes the bars wear", () => {
  const a = loadApp();
  a.screentime = EVERY_STATE();
  const worn = new Set();
  for (const d of a.screentime.days) {
    worn.add(a.actBarClass(d));
    for (const seg of a.actSegments(d)) worn.add(seg.cls);
    if (a.actBudgetPct(d) !== null) worn.add(a.actLimitClass());
    if (a.actOverLimit(d)) worn.add(a.actOverClass());
  }
  assert.deepEqual([...worn].sort(), plain(a.actLegend).map((k) => k.cls).sort());
});

test("a day of no minutes splits into empty segments, never into NaN", () => {
  const a = loadApp();
  a.screentime = EVERY_STATE();
  const segs = plain(a.actSegments(actDay("2026-12-05", 0, [fa("chrome.exe", 0)])));
  assert.ok(segs.length > 0);
  assert.ok(segs.every((x) => x.pct === 0), JSON.stringify(segs));
});

test("each bar's label gives the day, the time and the limit in words", () => {
  const a = loadApp();
  a.screentime = EVERY_STATE();
  assert.deepEqual(a.screentime.days.map((d) => a.actBarLabel(d)), [
    "Mon 30 Nov: 1 h of the 2 h limit",
    "Tue 1 Dec: 1 h 30 min of the 1 h limit — over the limit",
    "Wed 2 Dec: 30 min — which apps he used wasn't recorded",
    "Thu 3 Dec: not measured — the PC was off or nestwatch was not running",
    "Fri 4 Dec: 4 min",
    "Sat 5 Dec: 0 min",
    "Sun 6 Dec: 45 min",
  ]);
  assert.equal(a.actBarLabel(actDay("2026-12-06", 45, [fa("x.exe", 1)], { budget: 0, over_budget: true })),
    "Sun 6 Dec: 45 min", "a limit of 0 is no limit, and nothing can be over it");
  assert.deepEqual(a.screentime.days.map((d) => a.actOverLimit(d)), [false, true, false, false, false, false, false]);

  a.actApp = "robloxplayerbeta.exe";
  assert.deepEqual(a.screentime.days.map((d) => a.actBarLabel(d)), [
    "Mon 30 Nov: Roblox, 20 min",
    "Tue 1 Dec: Roblox, 20 min",
    "Wed 2 Dec: which apps he used wasn't recorded",
    "Thu 3 Dec: not measured — the PC was off or nestwatch was not running",
    "Fri 4 Dec: which apps he used wasn't recorded",
    "Sat 5 Dec: which apps he used wasn't recorded",
    "Sun 6 Dec: Roblox, 0 min",
  ]);
  assert.ok(a.screentime.days.every((d) => a.actOverLimit(d) === false), "the daily limit is not the app's");
});

// The day list is the chart's text alternative, so it says what each bar says, in the same three
// languages. It once had its own English-only phrasing, and the two disagreed on the same card.
test("the day list gives each day its bar's words, and the key's name for a day with no figure", () => {
  const a = loadApp();
  a.screentime = EVERY_STATE();
  assert.deepEqual(a.screentime.days.map((d) => a.actDayFigure(d)), [
    "1 h of the 2 h limit",
    "1 h 30 min of the 1 h limit — over the limit",
    "30 min — which apps he used wasn't recorded",
    "Not measured",
    "4 min",
    "0 min",
    "45 min",
  ]);
  a.actApp = "robloxplayerbeta.exe";
  assert.deepEqual(a.screentime.days.map((d) => a.actDayFigure(d)), [
    "Roblox, 20 min", "Roblox, 20 min", "Apps not recorded", "Not measured",
    "Apps not recorded", "Apps not recorded", "Roblox, 0 min",
  ]);
});

test("with one app chosen, the bars are scaled to that app and not to the day's limit", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, days: [
    actDay("2026-12-01", 100, [fa("r.exe", 20)], { budget: 600 }),
    actDay("2026-12-02", 100, [fa("r.exe", 40)], { budget: 600 }),
  ] };
  a.actApp = "r.exe";
  assert.deepEqual(a.screentime.days.map((d) => a.actBarPct(d)), [50, 100]);
  a.actApp = null;
  assert.deepEqual(a.screentime.days.map((d) => a.actBarPct(d)), [17, 17], "every app: the limit is on the chart");
});

test("one app's summary is its total and the average of the finished days that have figures", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, includes_today: true, days: [
    actDay("2026-11-30", 60, [fa("r.exe", 10)]),
    actDay("2026-12-01", 60, [fa("r.exe", 21)]),
    actDay("2026-12-02", null),
    actDay("2026-12-03", 30, [fa("x.exe", 30)]),
    actDay("2026-12-04", 50, [fa("r.exe", 40)], { today: true }),
  ] };
  a.actApp = "r.exe";
  assert.equal(a.actAppSummary(), "1 h 11 min in total, 10 min a day on average",
    "(10 + 21 + 0) / 3: an unmeasured day is not a day of 0, and today is not finished");
  a.screentime = { ...a.screentime, days: [actDay("2026-12-04", 50, [fa("r.exe", 40)], { today: true })] };
  assert.equal(a.actAppSummary(), "40 min in total", "no finished day, no average");
  a.screentime = { ...WEEK, period: "day", days: [actDay("2026-12-03", 30, [fa("r.exe", 25)])] };
  assert.equal(a.actAppSummary(), "25 min in total", "a day is its own average");
  a.screentime = { ...WEEK, days: [actDay("2026-12-03", 30, [fa("x.exe", 30)])] };
  assert.equal(a.actAppSummary(), "Not used in this period");
});

test("the headline reads the period's total, its daily average and the change, in words", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, total_mins: 157, measured_days: 3, daily_avg_mins: 66 };
  assert.equal(a.actTotalLabel(), "Total 2 h 37 min");
  assert.equal(a.actAvgLabel(), "Daily average 1 h 6 min");
  a.screentime = { ...WEEK, daily_avg_mins: null };
  assert.equal(a.actAvgLabel(), "", "no finished day yet");
  a.screentime = { ...WEEK, period: "day", daily_avg_mins: 66 };
  assert.equal(a.actAvgLabel(), "", "a day has no daily average");

  const change = (period, change_pct) => {
    a.screentime = { ...WEEK, period, change_pct };
    return a.actChangeLabel();
  };
  assert.deepEqual(["day", "week", "month"].map((p) => [change(p, -49), change(p, 20), change(p, 0)]), [
    ["49% less than the day before", "20% more than the day before", "The same as the day before"],
    ["49% less a day than the week before", "20% more a day than the week before",
      "The same daily average as the week before"],
    ["49% less a day than the month before", "20% more a day than the month before",
      "The same daily average as the month before"],
  ]);
  assert.equal(change("week", null), "");
});

// "Total 0 min" beside "nothing was recorded" is the absent-as-zero the card exists to avoid,
// and the Day tab of a today paused from its start would open on it.
test("a period with nothing measured states no total", () => {
  const a = loadApp();
  assert.equal(a.actTotalLabel(), "", "nothing loaded yet");
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", null)], total_mins: 0, measured_days: 0 };
  assert.equal(a.actTotalLabel(), "");
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", 0, [])], total_mins: 0, measured_days: 1 };
  assert.equal(a.actTotalLabel(), "Total 0 min", "a measured day nobody used the PC is a real zero");
});

// "Not used" is a claim about every day of the period. With a day the PC was off, or a day the
// helper reported nothing, the most the card knows is that no use was recorded.
test("an app is called unused only when every day of the period has figures", () => {
  const a = loadApp();
  a.actApp = "r.exe";
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", null), actDay("2026-12-02", 30, [])] };
  assert.equal(a.actAppSummary(), "No use recorded in this period", "no day has figures for it");
  a.screentime = { ...WEEK, days: [actDay("2026-12-01", null), actDay("2026-12-02", 30, [fa("x.exe", 30)])] };
  assert.equal(a.actAppSummary(), "No use recorded in this period", "a day the PC was off");
  a.screentime = { ...WEEK, days: [actDay("2026-12-02", 30, [fa("x.exe", 30)])] };
  assert.equal(a.actAppSummary(), "Not used in this period");
});

// A dead helper on the real PC would otherwise give a week of outlined bars and no app list,
// with nothing saying why the list is missing.
test("a week or month with screen time and no app figures says so in a sentence", () => {
  const a = loadApp();
  const blind = { ...WEEK, focus_totals: [], days: [actDay("2026-12-01", 60, []), actDay("2026-12-02", null)] };
  a.screentime = blind;
  assert.equal(a.actNoFocusNote(), "Which apps he used this week wasn't recorded.");
  a.screentime = { ...blind, period: "month" };
  assert.equal(a.actNoFocusNote(), "Which apps he used this month wasn't recorded.");
  a.screentime = { ...blind, focus_totals: [fa("x.exe", 5)] };
  assert.equal(a.actNoFocusNote(), "", "some figures: the outlined bars and the key say it");
  a.screentime = { ...blind, days: [actDay("2026-12-01", 4, [])] };
  assert.equal(a.actNoFocusNote(), "", "under the five minutes that count as evidence");
});

// A group or `*` limit is charged from the pages the helper reports, so with the helper silent
// those rows count less than he used. The Today card is where the parent reads them.
test("the Today card explains a page-counting limit when the helper has reported nothing", () => {
  const a = loadApp();
  const note = "No focus figures today. Group and * limits count web pages using a helper that runs in your child's own session — if it is not running, the pages he visited are missing from them.";
  assert.equal(a.todayFocusNote(), "", "nothing loaded");
  a.today = { focus_missing: true, per_app: [{ name: "chrome.exe" }], groups: [] };
  assert.equal(a.todayFocusNote(), "", "an exact name is charged by the program, not by pages");
  a.today = { focus_missing: true, per_app: [{ name: "chrome.exe" }, { name: "*roblox*" }], groups: [] };
  assert.equal(a.todayFocusNote(), note);
  a.today = { focus_missing: true, per_app: [], groups: [{ name: "Games" }] };
  assert.equal(a.todayFocusNote(), note);
  a.today = { focus_missing: false, per_app: [{ name: "*roblox*" }], groups: [{ name: "Games" }] };
  assert.equal(a.todayFocusNote(), "", "figures arrived: nothing to explain");
});

test("a period with nothing recorded says so in its own words", () => {
  const a = loadApp();
  const note = (period) => {
    a.screentime = { ...WEEK, period, days: [actDay("2026-12-01", null)], measured_days: 0 };
    return a.actEmptyNote();
  };
  assert.equal(note("day"), "Nothing was recorded on this day — the PC was off, or it is from before nestwatch's history starts.");
  assert.equal(note("month"), "Nothing was recorded this month — the PC was off, or it is from before nestwatch's history starts.");
});

test("the title is exact for each period, and a date it cannot read is shown as sent", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "month", from: "2026-12-01", to: "2026-12-31" };
  assert.equal(a.actTitle(), "December 2026");
  a.screentime = { ...WEEK, from: "garbage", to: "2026-12-06" };
  assert.equal(a.actTitle(), "garbage – 2026-12-06");
  assert.equal(a.actDayName("garbage"), "garbage");
});

test("the arrows refuse what they cannot do, and say so", async () => {
  const { a, seen } = actWithFetch();
  assert.equal(await a.actBack(), false, "nothing loaded, nothing to step back from");
  assert.equal(await a.actForward(), false);
  assert.equal(seen.length, 0);

  a.actShowAll = true;
  await a.setActPeriod("week");
  assert.equal(a.actShowAll, false, "another period starts with its first ten apps");
});

test("the empty slots stop at the period's end, and at a month's length whatever `to` says", () => {
  const a = loadApp();
  a.screentime = { ...WEEK, period: "day", includes_today: true, from: "2026-12-08", to: "2026-12-08",
    days: [actDay("2026-12-08", 5, [], { today: true })] };
  assert.deepEqual(plain(a.actComing), [], "a day has no days to come");
  a.screentime = { ...WEEK, includes_today: true, to: "2027-12-31", days: [actDay("2026-12-01", 5)] };
  assert.equal(a.actComing.length, 31);
  assert.equal(a.actComing[30].date, "2027-01-01");
});

test("a failed report says which card it was for", async () => {
  const toasts = [];
  const a = loadApp({ fetch: async () => ({ ok: false, status: 500 }) });
  a.toast = (msg, kind) => toasts.push([msg, kind]);
  assert.equal(await a.loadScreentime(), false);
  assert.deepEqual(toasts, [["Failed to load the activity report", "error"]]);
});

test("the poll refreshes the open period only while it holds today", () => {
  let tick = null;
  const { a, seen } = actWithFetch(WEEK, {
    setInterval: (fn) => { tick = fn; return 1; },
    clearInterval: () => {},
    document: {
      hidden: false,
      addEventListener() {},
      documentElement: { setAttribute() {}, removeAttribute() {}, lang: "" },
    },
  });
  a.authed = true;
  a.loadToday = () => {};
  a.loadTimeRequests = () => {};
  a.startEvents = () => {};
  a.startPolling();

  tick();
  assert.equal(seen.length, 0, "nothing loaded yet: the report is fetched when the card opens");
  a.screentime = { ...WEEK, includes_today: false };
  tick();
  assert.equal(seen.length, 0, "a finished week does not change");
  a.screentime = { ...WEEK, includes_today: true };
  tick();
  assert.equal(seen.length, 1, "today's period grows while it is open");
});

// --- Display names and durations ----------------------------------------------------------------

test("known executables get a name a parent recognises", () => {
  const a = loadApp();
  assert.equal(a.appLabel("RobloxPlayerBeta.exe"), "Roblox", "case-insensitive, and the big one");
  assert.equal(a.appLabel("chrome.exe"), "Google Chrome");
  assert.equal(a.appLabel("javaw.exe"), "Minecraft (Java)");
});

test("unknown executables lose the extension rather than the name", () => {
  const a = loadApp();
  assert.equal(a.appLabel("SomeGame.exe"), "SomeGame");
  assert.equal(a.appLabel("weird-thing"), "weird-thing", "no extension is left alone");
  assert.equal(a.appLabel(""), "", "and nothing stays nothing rather than becoming undefined");
});

test("durations read as time once they pass an hour", () => {
  const a = loadApp();
  assert.equal(a.fmtDuration(0), "0 min");
  assert.equal(a.fmtDuration(59), "59 min");
  assert.equal(a.fmtDuration(60), "1 h", "an exact hour drops the empty minutes");
  assert.equal(a.fmtDuration(90), "1 h 30 min");
  assert.equal(a.fmtDuration(1847), "30 h 47 min", "the four-digit case this exists for");
});

// --- The tab title is the only alert this product can offer ------------------------------------
//
// Web Push needs an external service; the Badging API needs an installed app, which MOBILE-APP.md
// rules out because a home-screen app does not inherit the certificate exception; the Notifications
// API needs a secure context and whether an accepted self-signed cert on a private IP counts is
// unverified. The title needs no permission and no external anything.

test("the title carries a pending count and drops it at zero", () => {
  const a = loadApp();
  assert.equal(a.titleFor(0), "Nestwatch");
  assert.equal(a.titleFor(1), "(1) Nestwatch");
  assert.equal(a.titleFor(7), "(7) Nestwatch");
});

test("an unknown count is not titled as zero", () => {
  const a = loadApp();
  assert.equal(
    a.titleFor(null),
    "Nestwatch",
    "a service we could not reach must not be advertised as quiet...",
  );
  assert.notEqual(a.titleFor(null), "(0) Nestwatch", "...nor as a confident zero");
  assert.equal(a.titleFor(undefined), "Nestwatch", "before the first load, same");
});

test("syncTitle is a no-op without a document rather than a crash", () => {
  const a = loadApp();
  a.timeRequests = [{ id: "r1" }];
  assert.doesNotThrow(() => a.syncTitle(), "the component is evaluated where no document exists");
});

// --- At a glance --------------------------------------------------------------------------------
//
// Three answers, each with an *unknown* state distinct from its good and bad ones. That third state
// is what every earlier version of this page got wrong: an unreachable service rendered as a healthy
// enforcer, as zero minutes used, and as nothing waiting.

// --- Curfew window labels -----------------------------------------------------------------------
//
// The label is the only thing that tells a parent which NIGHT a window covers, and that mattered:
// the enforcer used to apply the day selector to whatever day it was evaluating, so "Friday
// 22:00-07:00" shut the machine down on Friday morning and left Saturday's small hours alone.
// Fixed server-side; this is what makes the corrected meaning visible where it is chosen.

test("a window that crosses midnight names the morning it ends on", () => {
  const a = loadApp();
  const w = { start: "22:00", end: "07:00", days: { fri: true } };
  assert.equal(a.windowCrossesMidnight(w), true);
  assert.match(a.windowDayLabel(w), /Fri night/);
  assert.match(a.windowDayLabel(w), /Sat morning/, "the parent must be told which night it is");
});

test("the week wraps, so a Sunday window ends on Monday morning", () => {
  const a = loadApp();
  const w = { start: "23:00", end: "06:00", days: { sun: true } };
  assert.match(a.windowDayLabel(w), /Sun night/);
  assert.match(a.windowDayLabel(w), /Mon morning/, "the day list must wrap round the week");
});

test("a same-day window says nothing about a next morning", () => {
  const a = loadApp();
  const w = { start: "09:00", end: "17:00", days: { fri: true } };
  assert.equal(a.windowCrossesMidnight(w), false);
  assert.equal(a.windowDayLabel(w), "Applies: Fri");
});

test("an equal pair is an empty window, not a 24-hour one", () => {
  const a = loadApp();
  assert.equal(
    a.windowCrossesMidnight({ start: "22:00", end: "22:00", days: {} }),
    false,
    "start === end is empty on the server too, and must not read as crossing midnight",
  );
});

test("several days that each cross midnight are summarised rather than listed", () => {
  const a = loadApp();
  const w = { start: "22:00", end: "07:00", days: { fri: true, sat: true } };
  assert.match(a.windowDayLabel(w), /Fri, Sat/);
  assert.match(a.windowDayLabel(w), /each ending the next morning/);
});

test("every day still reads as every day, and says where it ends", () => {
  const a = loadApp();
  assert.equal(
    a.windowDayLabel({ start: "22:00", end: "07:00", days: {} }),
    "Applies: every day, ending the next morning",
    "clearing every box means every day — the opposite of what it looks like",
  );
  assert.equal(a.windowDayLabel({ start: "09:00", end: "17:00", days: {} }), "Applies: every day");
});

// The certificate line is a fourth answer, and unlike the other three it is usually ABSENT.
// Nothing renews the certificate, so an install left alone reaches 825 days and the browser then
// hard-fails — this page is what breaks. The notice has to land before that, here, because
// afterwards there is no page left to put it on.

test("the certificate line is absent while the certificate is fine", () => {
  const a = loadApp();
  a.today = { cert_days_left: 700, cert_expiring: false };
  assert.equal(a.certExpiring, false, "795 of 825 days must not carry a permanent warning");
});

test("the certificate line is absent before the first answer, rather than reassuring", () => {
  const a = loadApp();
  assert.equal(a.certExpiring, false, "no reading yet is not a verdict either way");
});

test("the certificate line names the days left and what to do about them", () => {
  const a = loadApp();
  a.today = { cert_days_left: 12, cert_expiring: true };
  assert.equal(a.certExpiring, true);
  assert.equal(a.glanceCert().tone, "warn");
  assert.match(a.glanceCert().text, /12 days/);
  assert.match(a.glanceCert().text, /re-run install/, "a warning with no action is just alarm");
});

test("one day left is singular, because '1 days' reads as a bug in the tool", () => {
  const a = loadApp();
  a.today = { cert_days_left: 1, cert_expiring: true };
  assert.match(a.glanceCert().text, /1 day\b/);
  assert.doesNotMatch(a.glanceCert().text, /1 days/);
});

test("an already-expired certificate reads as broken, not as nearly-due", () => {
  const a = loadApp();
  a.today = { cert_days_left: 0, cert_expiring: true };
  assert.equal(a.glanceCert().tone, "bad");
  assert.match(a.glanceCert().text, /expired/);
});

// The `null`-is-not-zero rule, applied to the one place it would be most alarming to get wrong.
test("an unreadable certificate never renders as a countdown that hit zero", () => {
  const a = loadApp();
  a.today = { cert_days_left: null, cert_expiring: true };
  assert.doesNotMatch(
    a.glanceCert().text,
    /0 days|expired/,
    "'nobody could measure it' and 'it has expired' are different claims, and only one of them " +
      "should make a parent stop what they are doing",
  );
  assert.match(a.glanceCert().text, /re-run install/);
});

// The threshold lives on the server. A `30` appearing in this file would be a fifth copy of
// RENEW_WARN_DAYS, in the one place nobody thinks to grep (the phone app, reading limits.json, is
// the fourth).
test("the client owns no renewal threshold of its own", () => {
  const a = loadApp();
  a.today = { cert_days_left: 31, cert_expiring: false };
  assert.equal(a.certExpiring, false);
  a.today = { cert_days_left: 31, cert_expiring: true };
  assert.equal(a.certExpiring, true, "the server's verdict decides, not the number beside it");
});

test("enforcement reads as unknown before the first check, not as healthy", () => {
  const a = loadApp();
  assert.equal(a.glanceEnforcement().tone, "muted");
  assert.match(a.glanceEnforcement().text, /checking/);
});

test("enforcement reads as broken when the service cannot be reached", () => {
  const a = loadApp();
  a.todayAsked = true;
  a.today = null; // the fetch failed, so no age came back
  assert.equal(a.glanceEnforcement().tone, "bad");
  assert.match(a.glanceEnforcement().text, /may not be running/);
});

test("a paused enforcer is called paused, not broken and not healthy", () => {
  const a = loadApp();
  a.todayAsked = true;
  a.today = { enabled: false, enforcer_age_secs: 5, budget_mins: 0, used_mins: 0 };
  assert.equal(a.glanceEnforcement().tone, "warn");
  assert.match(a.glanceEnforcement().text, /paused/);
});

test("a live enforcer reads as running", () => {
  const a = loadApp();
  a.todayAsked = true;
  a.today = { enabled: true, enforcer_age_secs: 5, budget_mins: 60, used_mins: 10 };
  assert.equal(a.glanceEnforcement().tone, "good");
});

test("today is not known before anything loads, rather than zero", () => {
  const a = loadApp();
  assert.equal(a.glanceToday().tone, "muted");
  assert.match(a.glanceToday().text, /not known/);
  assert.ok(!a.glanceToday().text.includes("0 min"), "must not assert a zero it does not have");
});

test("today warns as the budget runs down and turns bad when it is gone", () => {
  const a = loadApp();
  a.today = { budget_mins: 60, used_mins: 50, remaining_mins: 10 };
  assert.equal(a.glanceToday().tone, "warn");
  a.today = { budget_mins: 60, used_mins: 60, remaining_mins: 0 };
  assert.equal(a.glanceToday().tone, "bad");
  a.today = { budget_mins: 60, used_mins: 5, remaining_mins: 55 };
  assert.equal(a.glanceToday().tone, "good");
});

test("with no budget today reports use without pretending there is a limit", () => {
  const a = loadApp();
  a.today = { budget_mins: 0, used_mins: 125, remaining_mins: null };
  assert.match(a.glanceToday().text, /2 h 5 min used, no limit set/);
});

test("waiting requests are distinguished from none and from not knowing", () => {
  const a = loadApp();

  assert.match(a.glanceRequests().text, /checking/, "before the first attempt");

  a.requestsAsked = true;
  a.timeRequests = null;
  assert.equal(a.glanceRequests().tone, "warn");
  assert.match(a.glanceRequests().text, /not known/, "a failed check is not 'nothing waiting'");

  a.timeRequests = [];
  assert.match(a.glanceRequests().text, /Nothing waiting/);

  a.timeRequests = [{ id: "r1" }];
  assert.match(a.glanceRequests().text, /^1 request waiting$/);

  a.timeRequests = [{ id: "r1" }, { id: "r2" }];
  assert.match(a.glanceRequests().text, /^2 requests waiting$/);
});

// --- The curfew switch says what it is doing ----------------------------------------------------
//
// It was a bare toggle carrying only an `aria-label`. That satisfies the screen-reader guard and
// leaves a sighted parent guessing at the control that decides whether a child's PC powers itself
// off at night — a gap an automated name check cannot see, and did not.

test("the curfew switch reads Off when it is off", () => {
  const a = loadApp();
  a.curfew = { enabled: false, start: "22:00", end: "07:00", windows: [] };
  assert.equal(a.curfewStateLabel(), "Off");
});

test("the curfew switch reads On when there are hours that can fire", () => {
  const a = loadApp();
  a.curfew = { enabled: true, start: "22:00", end: "07:00", windows: [] };
  assert.equal(a.curfewStateLabel(), "On");
});

test("a curfew switched on with no usable hours says so rather than claiming to be on", () => {
  const a = loadApp();
  // start === end is never active — `is_within` treats it as an empty window.
  a.curfew = { enabled: true, start: "22:00", end: "22:00", windows: [] };
  assert.equal(a.curfewStateLabel(), "On — no hours set");
  assert.equal(a.curfewHasHours(), false);
});

test("per-day schedules decide it when they exist, not the simple pair", () => {
  const a = loadApp();
  // The simple pair is usable, but windows take over when present — and this one cannot fire.
  a.curfew = { enabled: true, start: "22:00", end: "07:00",
               windows: [{ start: "23:00", end: "23:00", days: {} }] };
  assert.equal(a.curfewStateLabel(), "On — no hours set");

  a.curfew.windows.push({ start: "21:00", end: "07:00", days: {} });
  assert.equal(a.curfewStateLabel(), "On", "one usable window is enough");
});

// --- Theme ---------------------------------------------------------------------------------------
//
// Three states, and "auto" is not a synonym for "light". The stylesheet ships light on :root and dim
// under prefers-color-scheme, so *no attribute* is what follows the device — setting one to any
// value pins a theme, which is the bug the daisyUI cleanup removed. That distinction is the whole
// reason this is three buttons and not a two-way toggle.

test("a fresh component follows the device", () => {
  const a = loadApp();
  assert.equal(a.theme, "auto", "no stored choice means follow the device");
});

test("choosing a theme records it without needing storage to work", () => {
  const a = loadApp();
  // The harness has no localStorage at all, which is also what a blocked private mode looks like.
  assert.doesNotThrow(() => a.setTheme("dark"));
  assert.equal(a.theme, "dark", "the choice still applies to this page");
  assert.doesNotThrow(() => a.setTheme("auto"));
  assert.equal(a.theme, "auto");
});

test("a stored choice is honoured, and anything unrecognised falls back to auto", () => {
  const store = {};
  const fake = {
    getItem: (k) => (k in store ? store[k] : null),
    setItem: (k, v) => { store[k] = v; },
    removeItem: (k) => { delete store[k]; },
  };

  store["nw-theme"] = "dark";
  assert.equal(loadApp({ localStorage: fake }).theme, "dark");

  store["nw-theme"] = "light";
  assert.equal(loadApp({ localStorage: fake }).theme, "light");

  // Anything else — a hand-edited value, a key from a future version — must not pin a theme.
  store["nw-theme"] = "dim";
  assert.equal(loadApp({ localStorage: fake }).theme, "auto", "unrecognised is not a theme");

  delete store["nw-theme"];
  assert.equal(loadApp({ localStorage: fake }).theme, "auto");
});

test("choosing auto clears the stored override rather than storing the word", () => {
  const store = { "nw-theme": "dark" };
  const fake = {
    getItem: (k) => (k in store ? store[k] : null),
    setItem: (k, v) => { store[k] = v; },
    removeItem: (k) => { delete store[k]; },
  };
  const a = loadApp({ localStorage: fake });
  assert.equal(a.theme, "dark");

  a.setTheme("auto");
  assert.equal("nw-theme" in store, false, "a stored 'auto' would pin light on a dark device");
});

test("every theme button carries a name, not only a glyph", () => {
  const a = loadApp();
  assert.equal(a.themeOptions.length, 3);
  // Joined, not `deepEqual`: the component is built inside a `vm` realm, so an array it creates
  // has that realm's prototype and `deepStrictEqual` rejects it as a different type. Documented on
  // the resetSessionData test above — and walked into again here, which is the argument for the
  // comment existing at all.
  assert.equal(a.themeOptions.map((t) => t.key).join(","), "auto,light,dark");
  for (const t of a.themeOptions) {
    assert.ok(t.label && t.label.length > 2, `${t.key} needs a readable label, got "${t.label}"`);
    assert.ok(t.glyph && t.glyph.length > 0, `${t.key} needs something to show`);
  }
  assert.equal(a.themeOptions[1].glyph, "☀️", "light is the sun");
  assert.equal(a.themeOptions[2].glyph, "🌙", "dark is the moon");
});

// --- the live view's tier, staleness and cancellation ----------------------
//
// The tier decides bandwidth, and getting it wrong is invisible: a live stream silently running at
// full resolution looks identical to one running correctly, just slower and far more expensive on
// the child's machine. Staleness is the opposite failure — visible only by its absence, because a
// frozen live view and a motionless child are the same picture.

/** An app whose fetch records the URLs asked for and returns a blob, so captures "succeed". */
// The <dialog> the screenshot overlay lives in, as much of one as `openShotFull`/`closeShotFull`
// actually touch: `open`, `showModal()`, `close()`.
//
// Real enough to hold the two rules that matter. `showModal()` on an already-open dialog throws
// `InvalidStateError` in a browser, so it throws here — a guard dropped from app.js fails the test
// rather than only failing on a parent's phone. `close()` on a closed dialog is a no-op in a
// browser, so it is one here, which is what makes `closeShotFull` safe to reach from the Close
// button, a backdrop click and the dialog's own `close` event.
function fakeDialog() {
  return {
    open: false,
    modalCalls: 0,
    closeCalls: 0,
    showModal() {
      if (this.open) throw new Error("InvalidStateError: showModal on an open dialog");
      this.open = true;
      this.modalCalls += 1;
    },
    close() {
      if (!this.open) return;
      this.open = false;
      this.closeCalls += 1;
    },
    // A <dialog> cannot go fullscreen: the Fullscreen API's element-ready check excludes it, and a
    // real browser rejects with "Dialog elements are invalid". Modelled here because handing this
    // element to the Fullscreen button is exactly the mistake that was made and shipped green —
    // `toggleBrowserFullscreen` swallows the rejection, so nothing else would ever say so.
    requestFullscreen() {
      return Promise.reject(new TypeError("Dialog elements are invalid"));
    },
  };
}

// The element inside the dialog that holds the layout, and the one that CAN go fullscreen.
function fakeSurface() {
  return {
    fullscreenCalls: 0,
    requestFullscreen() {
      this.fullscreenCalls += 1;
      return Promise.resolve();
    },
  };
}

function appRecordingShots(overrides = {}) {
  const calls = [];
  const dialog = fakeDialog();
  const surface = fakeSurface();
  const app = loadApp({
    fetch: async (url) => (calls.push(url), { ok: true, status: 200, blob: async () => ({}) }),
    URL: { createObjectURL: () => "blob:x", revokeObjectURL: () => {} },
    AbortController: function () {
      this.signal = {};
      this.abort = () => { this.aborted = true; };
    },
    // A fuller document than most tests need: supplying one at all makes app.js's
    // `typeof document !== "undefined"` guard true, which switches on the theme init that reaches
    // `document.documentElement`. A stub with only `hidden` throws there.
    document: {
      hidden: false,
      documentElement: { setAttribute() {}, removeAttribute() {} },
      addEventListener() {},
      getElementById: (id) =>
        id === "shot-full" ? dialog : id === "shot-surface" ? surface : null,
      fullscreenElement: null,
    },
    matchMedia: () => ({ matches: false, addEventListener() {} }),
    setInterval: () => 1,
    clearInterval: () => {},
    ...overrides,
  });
  app.toast = () => {};
  return { app, calls, dialog, surface };
}

test("a live frame asks for the preview tier and a human's click asks for full", async () => {
  const { app, calls } = appRecordingShots();

  await app.takeScreenshot();                    // the "Take screenshot" button
  await app.takeScreenshot(false, "full");       // the same request, asked for explicitly
  await app.takeScreenshot(true, "preview");     // the live timer

  assert.equal(calls.length, 3);
  assert.ok(calls[0].endsWith("tier=full"), `button asked for ${calls[0]}`);
  assert.ok(calls[1].endsWith("tier=full"), `refresh asked for ${calls[1]}`);
  assert.ok(calls[2].endsWith("tier=preview"), `live timer asked for ${calls[2]}`);
});

test("the tier is its own argument, not a synonym for how loud the failure is", async () => {
  const { app, calls } = appRecordingShots();

  // The two combinations no current call site uses. They are the whole point: `silent` says
  // whether a failure raises a toast, `tier` says how many pixels to ask for, and they are
  // independent. Written because the test above did NOT catch deriving the tier from `silent` —
  // all three of its cases happened to have the two agree, so a mutation that collapsed them
  // passed. A test whose cases are perfectly correlated cannot see the correlation being assumed.
  await app.takeScreenshot(true, "full");
  await app.takeScreenshot(false, "preview");

  assert.ok(
    calls[0].endsWith("tier=full"),
    `a silent capture must still be able to ask for full, got ${calls[0]}`,
  );
  assert.ok(
    calls[1].endsWith("tier=preview"),
    `a loud capture must still be able to ask for a preview, got ${calls[1]}`,
  );
});

test("switching Live on takes a full frame first, so a failure surfaces at once", async () => {
  const { app, calls } = appRecordingShots();
  app.startAutoRefresh();
  // startAutoRefresh kicks off an un-awaited capture; let it land.
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(calls.length, 1, "exactly one frame on switch-on");
  assert.ok(
    calls[0].endsWith("tier=full"),
    "the first frame must be full — mapping the tier onto `silent` would make it a preview and " +
      "the picture would visibly soften one tick later",
  );
});

test("a failed live frame marks the picture stale instead of silently keeping it", async () => {
  const { app } = appRecordingShots({ fetch: async () => ({ ok: false, status: 500 }) });
  app.shotAt = Date.now();

  await app.takeScreenshot(true, "preview");
  assert.equal(app.shotStale, true, "a silent failure must still be visible on the page");
  assert.match(app.shotAge(), /not updating/, `said: ${app.shotAge()}`);
});

test("a successful frame clears a stale marker", async () => {
  const { app } = appRecordingShots();
  app.shotStale = true;
  await app.takeScreenshot(true, "preview");
  assert.equal(app.shotStale, false);
  assert.match(app.shotAge(), /^updated /, `said: ${app.shotAge()}`);
});

test("turning Live off aborts the capture already in flight", () => {
  const { app } = appRecordingShots();
  let aborted = false;
  app._shotAbort = { abort: () => { aborted = true; } };
  app.autoRefresh = true;

  app.stopAutoRefresh();
  assert.equal(aborted, true, "a frame arriving after the parent said stop must be dropped");
  assert.equal(app._shotAbort, null);
  assert.equal(app.autoRefresh, false);
});

test("an aborted capture is not reported as a failure", async () => {
  const err = new Error("aborted");
  err.name = "AbortError";
  const { app } = appRecordingShots({ fetch: async () => { throw err; } });
  let toasted = 0;
  app.toast = () => { toasted += 1; };

  await app.takeScreenshot(true, "preview");
  assert.equal(app.shotStale, false, "the parent stopped it; nothing is stale");
  await app.takeScreenshot();
  assert.equal(toasted, 0, "cancelling must not look like a broken screenshot");
});

test("the age line reads plainly at every scale and never leaks a raw number", () => {
  const { app } = appRecordingShots();
  assert.equal(app.shotAge(), "", "nothing captured yet says nothing");

  const base = 1_700_000_000_000;
  app.shotAt = base;
  for (const [elapsed, want] of [[0, "updated 0s ago"], [4000, "updated 4s ago"],
                                 [65_000, "updated 1m 5s ago"]]) {
    app.now = base + elapsed;
    assert.equal(app.shotAge(), want);
  }
  assert.equal(app.shotAgeClass(), "opacity-70", "a live view's age is quiet, and still readable");
  app.shotStale = true;
  app.now = base + 4000;
  assert.equal(app.shotAge(), "not updating — last frame 4s ago");
  assert.equal(app.shotAgeClass(), "text-error", "a stalled view must be visible, not just legible");
});

test("every offered cadence is slower than the one that shipped, and the default is not the fastest", () => {
  const app = loadApp();
  const offered = app.refreshOptions.map((o) => o.ms);
  assert.equal(offered.join(","), "2000,5000,15000");
  assert.ok(
    offered.includes(app._refreshMs),
    `the default ${app._refreshMs} must be one of the offered cadences`,
  );
  assert.ok(
    app._refreshMs > Math.min(...offered),
    "defaulting to the fastest cadence would keep the most expensive setting as the only one a " +
      "parent ever sees",
  );
});

test("choosing a cadence re-arms the timer without buying another capture", async () => {
  const cleared = [];
  const { app, calls } = appRecordingShots({
    setInterval: () => cleared.length + 100,
    clearInterval: (id) => cleared.push(id),
  });
  app.startAutoRefresh();
  // Let the opening capture settle. Until it does, `_shotBusy` is still true and would swallow a
  // second capture on its own — which would make the assertion below pass for the wrong reason.
  for (let i = 0; i < 20 && app._shotBusy; i++) await Promise.resolve();
  assert.equal(app._shotBusy, false, "the opening capture must settle before the cadence click");

  const first = app._shotTimer;
  const afterStart = calls.length;
  app.setRefreshMs(15000);

  assert.equal(app._refreshMs, 15000);
  assert.ok(cleared.includes(first), "the previous interval must be cleared, not left running");
  assert.equal(app.autoRefresh, true, "changing cadence must not switch the live view off");
  assert.equal(
    calls.length,
    afterStart,
    "clicking a slower cadence to make the live view cheaper must not itself commission a " +
      "capture — and the one it used to commission was full tier, the most expensive of all",
  );
});

// The overlay is a native <dialog> opened with showModal(), which is where the focus trap, the
// inert background and Esc come from. It used to be a <div> asserting `role="dialog"` and
// `aria-modal="true"` with no focus management behind either, so Tab walked out of it into the
// Kill and Shut down buttons behind an opaque backdrop.
//
// `tests/markup_csp.rs` holds the markup half — that neither attribute is written out, since a
// <dialog> carries both implicitly and a <div> carrying them is lying. These three hold the half
// that lives in JavaScript: that the element is actually put into the modal state, and taken back
// out of it however the parent chose to leave.
test("expanding a frame opens the dialog modally, not merely visibly", () => {
  const { app, dialog } = appRecordingShots();

  assert.equal(dialog.open, false, "closed before anything is clicked");
  app.openShotFull();

  assert.equal(dialog.modalCalls, 1, "showModal() is what brings the focus trap; show() does not");
  assert.equal(dialog.open, true);
  assert.equal(app.shotFull, true, "the component state still follows, for liveTier()");
});

test("closing the overlay leaves the modal state however the parent got there", () => {
  const { app, dialog } = appRecordingShots();

  app.openShotFull();
  app.closeShotFull();
  assert.equal(dialog.open, false, "the Close button and the backdrop both route here");
  assert.equal(dialog.closeCalls, 1);

  // Esc is handled by the browser: it closes the dialog itself and then fires `close`, which the
  // markup routes back into this same method. Reaching it on an already-closed dialog must be a
  // no-op rather than a second close, or the handler recurses through its own event.
  app.closeShotFull();
  assert.equal(dialog.closeCalls, 1, "close() on a closed dialog fires no second close event");
  assert.equal(app.shotFull, false);
});

// The Fullscreen button must never be handed the <dialog> itself.
//
// This is the defect that made the whole dialog conversion worth testing in a browser. The button
// used to receive `$el.closest('[role=dialog]')`, which resolved to a <div> and worked. Turning
// that <div> into a real <dialog> silently broke it: the Fullscreen API's element-ready check
// excludes `dialog`, `requestFullscreen()` rejects with "Dialog elements are invalid", and
// `toggleBrowserFullscreen` swallows the rejection — so the button did nothing at all, and every
// test in this repository still passed.
//
// `fakeDialog` now rejects the way a browser does, so pointing this back at the dialog fails here
// rather than on a parent's phone.
test("the Fullscreen button targets the surface, not the dialog that cannot go fullscreen", async () => {
  const { app, dialog, surface } = appRecordingShots();

  app.openShotFull();
  app.toggleBrowserFullscreen();
  await Promise.resolve();

  assert.equal(surface.fullscreenCalls, 1, "the surface inside the dialog is the fullscreenable element");
  assert.equal(dialog.open, true, "going fullscreen must not close the overlay");
});

test("re-opening an overlay that is already open does not throw InvalidStateError", () => {
  const { app, dialog } = appRecordingShots();

  app.openShotFull();
  app.openShotFull(); // a second click on Expand, or a re-entrant call from the live timer
  assert.equal(dialog.modalCalls, 1, "showModal() on an open dialog throws in a real browser");
  assert.equal(dialog.open, true);
});

test("expanding a frame that is already full does not capture the desktop again", async () => {
  const { app, calls } = appRecordingShots();

  await app.takeScreenshot();                 // the "Take screenshot" button: full tier
  assert.equal(calls.length, 1);
  assert.ok(calls[0].endsWith("tier=full"));

  app.openShotFull();
  assert.equal(app.shotFull, true, "the overlay must still open");
  assert.equal(
    calls.length,
    1,
    "the browser already holds a full frame; expanding it must not spawn a second helper, " +
      "capture the whole desktop and encode it again for bytes it has",
  );
});

test("expanding a live preview still refetches, or the overlay stretches 960x540 to fill it", async () => {
  const { app, calls } = appRecordingShots();

  await app.takeScreenshot(true, "preview");  // a live timer frame
  assert.equal(calls.length, 1);

  app.openShotFull();
  assert.equal(calls.length, 2, "a preview must be replaced by a full frame when opened large");
  assert.ok(calls[1].endsWith("tier=full"), `expand asked for ${calls[1]}`);
});

test("the fifteen-minute auto-stop does not freeze the age line into a lie", async () => {
  const { app } = appRecordingShots();
  await app.takeScreenshot();
  assert.ok(app.shotAt, "a frame must have landed for there to be an age to show");
  assert.notEqual(app._clockTimer, null, "a frame on screen needs a clock to age it");

  // Exactly what the auto-stop does when `_liveUntil` passes.
  app.stopAutoRefresh();

  assert.equal(app.autoRefresh, false, "the live view really has stopped");
  assert.notEqual(
    app._clockTimer,
    null,
    "the picture is still on screen and still getting older. Freezing the line at 'updated 4s " +
      "ago' is not silence, it is a confident wrong answer — and it is the exact failure the age " +
      "line was added to prevent, arriving through the one stop path that is not an error",
  );

  app.now = app.shotAt + 3_600_000;
  assert.match(app.shotAge(), /updated 60m/, "the age must keep counting after the stop");
});

test("signing out forgets how old the picture was", () => {
  const { app } = appRecordingShots();
  app.shotAt = Date.now();
  app.shotStale = true;
  app.syncTitle = () => {};

  app.resetSessionData();
  assert.equal(app.shotAt, null, "'updated 3s ago' must not outlive the session it belonged to");
  assert.equal(app.shotStale, false);
  assert.equal(app.shotTier, null, "nor may the tier it was captured at");
  assert.equal(
    app._clockTimer,
    null,
    "the age clock outlives the Live toggle now, so signing out is the one place that must stop " +
      "it — otherwise it ticks forever against a frame that is gone",
  );
});

// --- the first-seen notice -------------------------------------------------
//
// Three states the UI must keep apart: `null` = the report could not tell, empty = it checked and
// nothing was new, non-empty = the notice. Merging the first two makes a working check look broken
// on the first day the watcher ran; merging the last two shows an empty panel every quiet day,
// and a notice that is always present stops being read.

// `loadApp()` already starts with `screentime: emptyScreentime()` — the real shape, from the one
// place that defines it. The hand-written stand-in that used to sit here was a third copy of that
// shape and was already a field behind: it omitted `first_seen`, which is the field these very
// tests are about, and only survived because `Object.assign` put it back.
function appWithFirstSeen(first_seen) {
  const a = loadApp();
  a.screentime.first_seen = first_seen;
  return a;
}

test("a report that cannot tell shows nothing at all", () => {
  const a = appWithFirstSeen(null);
  assert.equal(a.firstSeen, null);
  assert.equal(a.showFirstSeen, false, "'could not tell' must not render as 'nothing new'");
  assert.equal(a.showFirstSeenQuiet, false, "nor as a quiet day");
  assert.equal(a.showFirstSeenStopped, false);
});

// Three states were carried all the way from `screentime.rs` and two of them rendered as the same
// blank space, which is the failure the `Option` was introduced to prevent arriving one layer past
// where it is guarded. The quiet day now reaches the reader as words — plainly, not as the warning
// panel, since a warning that appears every day stops being read.
test("a quiet day says so, rather than looking like a check that never ran", () => {
  const a = appWithFirstSeen({
    apps: [], count: 0, baseline_days: 12, baseline_overflow: false,
  });
  assert.equal(a.showFirstSeen, false, "an empty notice is not worth the warning panel");
  assert.equal(a.showFirstSeenQuiet, true, "but it must reach the reader as words");
  assert.match(a.firstSeenQuietNote(), /nothing new/i);
  assert.match(a.firstSeenQuietNote(), /12 earlier days/, "carrying the strength of the claim");
});

// The one case the cap exists for. A child cycling executable names to keep every day looking new
// pushes the baseline past its limit, and the check abandons the answer — correctly, since a
// truncated baseline would name familiar programs as new. What was wrong is that giving up looked
// exactly like a fresh install, on the dashboard and in the log both.
test("a check that gave up says so, instead of looking like nothing happened", () => {
  const a = appWithFirstSeen({
    apps: [], count: 0, baseline_days: 3, baseline_overflow: true,
  });
  assert.equal(a.showFirstSeenStopped, true, "the parent has to learn the check stopped");
  assert.equal(a.showFirstSeenQuiet, false, "a stopped check is not a quiet day");
  assert.equal(a.showFirstSeen, false, "and it must name nothing, or it is a false alarm");
  assert.match(a.firstSeenStoppedNote(), /stopped/i);
});

test("a new app is announced with the strength of the claim beside it", () => {
  const a = appWithFirstSeen({
    apps: [{ name: "discord.exe", minutes: 42 }],
    count: 1, baseline_days: 12,
  });
  assert.equal(a.showFirstSeen, true);
  assert.match(a.firstSeenHeading(), /: 1 app$/);
  assert.match(a.firstSeenNote(), /12 earlier days/,
    "a parent cannot weigh 'new' without knowing what it is new against");
});

test("one day of history is described in the singular, not '1 earlier days'", () => {
  const a = appWithFirstSeen({ apps: [{ name: "x.exe", minutes: 1 }], count: 1, baseline_days: 1 });
  assert.match(a.firstSeenNote(), /1 earlier day\b/);
  assert.doesNotMatch(a.firstSeenNote(), /1 earlier days/);
});

test("a capped list says so, so the notice cannot understate what happened", () => {
  const apps = Array.from({ length: 8 }, (_, i) => ({ name: "n" + i + ".exe", minutes: 10 }));
  const a = appWithFirstSeen({ apps, count: 13, baseline_days: 30 });
  const h = a.firstSeenHeading();
  assert.match(h, /13 apps/, `must lead with the true total: ${h}`);
  assert.match(h, /showing the 8/, `must admit the list is capped: ${h}`);
});

test("the plural is right at every count", () => {
  const mk = (count, shown) => appWithFirstSeen({
    count, baseline_days: 5,
    apps: Array.from({ length: shown }, (_, i) => ({ name: i + ".exe", minutes: 1 })),
  });
  assert.match(mk(1, 1).firstSeenHeading(), /: 1 app$/);
  assert.match(mk(2, 2).firstSeenHeading(), /: 2 apps$/);
  assert.doesNotMatch(mk(1, 1).firstSeenHeading(), /apps/);
});

// "New" means new in the period on screen, so the notice has to say which period that is.
test("the notice names the period on screen", () => {
  const a = appWithFirstSeen({ apps: [], count: 0, baseline_days: 4, baseline_overflow: false });
  a.screentime.period = "week";
  assert.match(a.firstSeenHeading(), /this week/);
  assert.match(a.firstSeenQuietNote(), /this week/);
  a.screentime.period = "month";
  assert.match(a.firstSeenHeading(), /this month/);
  assert.match(a.firstSeenQuietNote(), /this month/);
  a.screentime.period = "day";
  assert.match(a.firstSeenHeading(), /^New on this day/);
  assert.match(a.firstSeenQuietNote(), /this day/);
});

test("a missing screentime object does not throw", () => {
  const a = loadApp();
  a.screentime = null;
  assert.equal(a.firstSeen, null);
  assert.equal(a.showFirstSeen, false);
  assert.equal(a.firstSeenNote(), "");
  assert.equal(a.firstSeenHeading(), "");
});

test("the text cue that screen readers rely on is still there", () => {
  const a = loadApp();
  // The texture is for sighted colour-blind readers; this is the channel that already worked and
  // must not regress while fixing the other one.
  a.screentime = WEEK;
  const day = (minutes_used, over_budget) => actDay("2026-12-01", minutes_used, [fa("x.exe", 1)], { budget: 120, over_budget });
  assert.match(a.actBarLabel(day(200, true)), /over the limit$/);
  assert.doesNotMatch(a.actBarLabel(day(100, false)), /over the limit/);
});

// --- game portals recognised from the page title -------------------------
//
// The product question is "an evening of Roblox or an evening of homework". Native Roblox is already
// exact, by process name. Browser portals were undifferentiated page titles until this.
test("game portals are recognised from the page title alone", () => {
  const a = loadApp();
  assert.equal(a.gamePortal("Poki - Free Online Games"), "Poki");
  assert.equal(a.gamePortal("CrazyGames - Free Online Games on CrazyGames"), "CrazyGames");
  assert.equal(a.gamePortal("Coolmath Games - Free Online Math Games"), "Coolmath Games");
  assert.equal(a.gamePortal("Roblox - now.gg"), "now.gg", "the cloud player, not the native game");
  assert.equal(a.gamePortal("POKI - FREE ONLINE GAMES"), "Poki", "case-insensitive");
});

// The whole feature is a *label* on data already collected. A false positive is worse than a miss,
// because the parent acts on it — so the table matches distinctive brand tokens, never the word
// "games", which appears in news headlines and shop pages that are nobody's business.
test("the portal table stays quiet on pages that merely mention games", () => {
  const a = loadApp();
  assert.equal(a.gamePortal("The 50 best games of 2026 | The Guardian"), "");
  assert.equal(a.gamePortal("Khan Academy | Free Online Courses"), "");
  assert.equal(a.gamePortal("Buy games - Microsoft Store"), "");
});

// Absence of a match means "nothing was recognised", never "no game sites were visited" — the same
// null-vs-zero rule the rest of this product keeps. Empty input must not become "undefined".
test("an unrecognised or absent title is not labelled anything", () => {
  const a = loadApp();
  assert.equal(a.gamePortal("Some Random Page"), "");
  assert.equal(a.gamePortal(""), "");
  assert.equal(a.gamePortal(null), "");
  assert.equal(a.gamePortal(undefined), "");
});

// --- capture concurrency ----------------------------------------------------
//
// One guard, `if (this._shotBusy) return;`, was written to stop the LIVE TIMER stacking captures:
// the helper can take ~15s while the timer fires every 2s. But it sits on the shared function, so
// it also dropped human clicks — Take screenshot, Expand and the modal's Refresh — whenever a
// silent preview happened to be in flight. `:disabled="loadingShot"` does not cover that, because
// `loadingShot` is only set for non-silent captures, so the buttons looked enabled, accepted the
// click and did nothing. With a 15s worst case against a 2s cadence that is the common case.
//
// The fix has to distinguish the two callers rather than delete the guard, and it has to survive
// the response that was already in flight: aborting a fetch closes the connection but the helper
// keeps capturing, so a superseded reply can still arrive and must not win.

/**
 * A capture-capable app whose fetches are resolved by hand.
 *
 * One factory for every capture test. They need the same six stubs and differ on only two axes —
 * whether the mock fetch honours the abort signal, and which tier the response names — so this
 * block stood in four copies while these tests were being written. A stub the app later needs
 * would have had to be added in four places, and could have drifted in one.
 *
 * `honourAbort: false` is not a shortcut, it is the whole point of one test. Aborting a fetch
 * closes the connection but cannot call the capture helper back, so a reply already on the wire
 * still resolves. Ignoring the signal is the only way to reach the generation guard and prove it
 * is not dead code that the abort path happens to hide.
 */
function captureHarness({ honourAbort = true, servedTier = null, hidden = null } = {}) {
  const calls = [];
  const pending = [];
  const revoked = [];
  let blobs = 0;
  const globals = {
    fetch: (url, opts) => {
      const signal = opts && opts.signal;
      calls.push({ url, signal });
      return new Promise((resolve, reject) => {
        pending.push(resolve);
        if (honourAbort && signal) {
          signal.addEventListener("abort", () => {
            const e = new Error("aborted");
            e.name = "AbortError";
            reject(e);
          });
        }
      });
    },
    AbortController,
    URL: {
      createObjectURL: () => "blob:" + ++blobs,
      revokeObjectURL: (u) => revoked.push(u),
    },
    Date,
    setInterval: () => 0,
    clearInterval: () => {},
  };
  // `hidden` left null supplies NO `document`, which is what every capture test wants:
  // `takeScreenshot` never touches it, and `applyTheme` guards on `typeof document === "undefined"`
  // at load time, so a *partial* stub defeats that guard and fails the whole file before a single
  // assertion runs. Passing a boolean supplies a FULL one instead — `applyTheme` reaches
  // `documentElement` and `matchMedia`, so both have to be there. Same set, and the same reason, as
  // `appRecordingShots` above.
  if (hidden !== null) {
    globals.document = {
      hidden,
      documentElement: { setAttribute() {}, removeAttribute() {} },
      addEventListener() {},
    };
    globals.matchMedia = () => ({ matches: false, addEventListener() {} });
  }
  const app = loadApp(globals);
  app.toast = () => {};
  app.startShotClock = () => {};
  /**
   * Resolve the i-th capture that reached the endpoint; a later request has the higher index.
   *
   * `status` covers the exits that are not a frame — 401 when the session ended mid-capture.
   */
  const settle = (i = 0, status = 200) => {
    pending[i]({
      status,
      ok: status === 200,
      blob: async () => ({}),
      headers: { get: (n) => (n.toLowerCase() === "x-shot-tier" ? servedTier : null) },
    });
    return new Promise((r) => setImmediate(r));
  };
  return { app, calls, revoked, settle };
}

test("a parent's click is not discarded while a live preview is in flight", async () => {
  const { app, calls } = captureHarness();
  app.takeScreenshot(true, "preview"); // the live timer, still in flight
  app.takeScreenshot(); // the parent presses Take screenshot
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, 2, "the human capture must reach the endpoint, not silently return");
});

test("the live timer still does not stack captures on itself", async () => {
  const { app, calls } = captureHarness();
  app.takeScreenshot(true, "preview");
  app.takeScreenshot(true, "preview");
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, 1, "a silent tick must skip while one is in flight — this is why the guard exists");
});

test("a superseded capture cannot overwrite the frame that replaced it", async () => {
  const { app, calls, settle } = captureHarness();
  app.takeScreenshot(true, "preview");
  app.takeScreenshot(false, "full");
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, 2);
  await settle(1); // the human frame lands
  const winner = app.shotUrl;
  await settle(0); // the superseded preview arrives late
  assert.equal(app.shotUrl, winner, "a late reply from a superseded capture must not replace a newer frame");
  assert.equal(app.shotTier, "full", "nor downgrade the recorded tier");
});

test("a superseded capture does not clear the loading state of the one that replaced it", async () => {
  const { app, settle } = captureHarness();
  app.takeScreenshot(true, "preview");
  app.takeScreenshot(false, "full");
  await new Promise((r) => setImmediate(r));
  await settle(0); // the superseded preview resolves first
  assert.equal(app.loadingShot, true, "the human capture is still running, so its spinner must stay");
  assert.equal(app._shotBusy, true, "and the busy flag must still belong to it");
});

// The abort covers the common path, but not the one the generation guard is actually for: a reply
// whose body was already on the wire when abort() landed still resolves. The helper had finished
// capturing either way — aborting cannot call it back. `honourAbort: false` ignores the signal on
// purpose, which is the only way to prove the guard is not dead code the abort path hides.

test("a reply that outlives its abort still cannot win", async () => {
  const { app, calls, settle } = captureHarness({ honourAbort: false });
  app.takeScreenshot(true, "preview");
  app.takeScreenshot(false, "full");
  await new Promise((r) => setImmediate(r));
  assert.equal(calls.length, 2);
  await settle(1); // the newer, human capture lands
  const winner = app.shotUrl;
  await settle(0); // the superseded preview resolves anyway, ignoring its abort
  assert.equal(app.shotUrl, winner, "the older frame must not replace the newer one");
  assert.equal(app.shotTier, "full", "nor relabel it as a preview");
  assert.equal(app._shotBusy, false, "and the current capture had already finished cleanly");
});

// --- which tier is actually on screen ---------------------------------------
//
// The client used to record the tier it *asked* for. `ShotTier::from_arg` maps unknown and absent
// alike to full, so a typo in the query string returns a full frame on a two-second timer while the
// client believes it is showing previews — and `openShotFull` skips its refetch when it thinks the
// frame is already full, so the mislabel decides whether the parent gets a sharp picture.


test("the recorded tier is the one the server served, not the one requested", async () => {
  const { app, settle } = captureHarness({ servedTier: "full" });
  app.takeScreenshot(true, "preview"); // asked for preview...
  await new Promise((r) => setImmediate(r));
  await settle(); // ...but the server says it served full
  assert.equal(app.shotTier, "full", "record what arrived, so a silent full-tier stream is visible");
});

test("a response that names no tier falls back to the one requested", async () => {
  const { app, settle } = captureHarness();
  app.takeScreenshot(true, "preview");
  await new Promise((r) => setImmediate(r));
  await settle();
  assert.equal(app.shotTier, "preview", "an older service without the header must still work");
});

// --- which tier a live frame should be -------------------------------------
//
// The two tiers were introduced on an explicit promise: a parent who wants to READ something can
// still get a full-resolution frame. That promise held only while Live was off. With it on, the
// timer overwrote the overlay's sharp frame within one refresh interval — and Live being on is
// precisely the state a parent is in when they press Expand, so the promise failed exactly where
// it was needed. The tier was decided by who asked for the frame; it should follow which surface
// is showing it.

test("live frames follow the surface being viewed, not whoever asked for the first one", () => {
  const a = loadApp();
  a.shotFull = false;
  assert.equal(a.liveTier(), "preview", "the thumbnail cannot show more than a preview holds");
  a.shotFull = true;
  assert.equal(a.liveTier(), "full", "the overlay exists so a parent can read what is on screen");
});

test("a live tick asks for the tier the visible surface needs", () => {
  const asked = [];
  const a = loadApp();
  a.takeScreenshot = (silent, tier) => asked.push([silent, tier]);
  a._liveUntil = Number.MAX_SAFE_INTEGER;

  a.shotFull = false;
  a._liveTick();
  a.shotFull = true;
  a._liveTick();

  assert.deepEqual(asked, [[true, "preview"], [true, "full"]], "silent both times, sharp only when the overlay is up");
});

test("a live tick past its own deadline stops instead of capturing", () => {
  const asked = [];
  const a = loadApp();
  a.takeScreenshot = (...x) => asked.push(x);
  let stopped = false;
  a.stopAutoRefresh = () => { stopped = true; };
  a._liveUntil = 0;
  a._liveTick();
  assert.equal(stopped, true, "the unattended-tab cap must still fire");
  assert.deepEqual(asked, [], "and it must not capture on the way out");
});

// A session that ends mid-capture is the one exit that never released the frame it was holding.
// Every other one does — superseded, replaced, signed out. It mattered little while a frame was
// ~25 KiB; with the full-size view open it is megabyte-scale, and the tab can live for hours on a
// login screen afterwards.
test("a session that ends mid-capture does not leak the frame it was holding", async () => {
  const { app, revoked, settle } = captureHarness();

  app.takeScreenshot();
  await new Promise((r) => setImmediate(r));
  await settle();
  const held = app.shotUrl;
  assert.ok(held, "a frame must be on screen before the session ends");

  // The next capture finds the session gone.
  app.takeScreenshot();
  await new Promise((r) => setImmediate(r));
  await settle(1, 401);

  assert.equal(app.authed, false, "a 401 must sign the dashboard out");
  assert.ok(
    revoked.includes(held),
    "the frame it was holding must be released — nothing will replace it once signed out",
  );
});

// A hidden tab is nobody watching, and every tick spawns a helper process in the child's session
// to capture and JPEG-encode their whole desktop — by `_armShotTimer`'s own account the most
// expensive thing this tool does. Without this guard a dashboard left open in a pocket keeps
// paying that cost on the child's machine all day.
//
// It had no test. `_liveTick` was extracted from an interval closure precisely so its decisions
// could be reached, and this decision was the one still left unreached: deleting the guard
// outright left every JS test passing. Reaching it needs a document, and a full one — see
// `captureHarness`.
test("a hidden tab stops the live timer capturing, a visible one does not", () => {
  const shown = captureHarness({ hidden: false });
  shown.app._liveUntil = Number.MAX_SAFE_INTEGER;
  shown.app._liveTick();
  assert.equal(shown.calls.length, 1, "a visible tab must still refresh the picture");

  const pocketed = captureHarness({ hidden: true });
  pocketed.app._liveUntil = Number.MAX_SAFE_INTEGER;
  pocketed.app._liveTick();
  assert.equal(
    pocketed.calls.length,
    0,
    "a hidden tab must not spawn a capture helper on the child's machine",
  );
});

// The audit keys on who asked, so the request has to say. Tier cannot carry it any more: the timer
// asks for `full` whenever the full-size view is open, and auditing those one-for-one would evict
// the whole security history to make room for a timer.
test("only the live timer marks its captures as timer-driven", async () => {
  const { app, calls } = captureHarness();
  app._liveUntil = Number.MAX_SAFE_INTEGER;

  app._liveTick();
  await new Promise((r) => setImmediate(r));
  app.takeScreenshot(); // a person, superseding the frame in flight
  await new Promise((r) => setImmediate(r));

  assert.equal(calls.length, 2);
  assert.ok(calls[0].url.includes("live=1"), `timer frame must be marked: ${calls[0].url}`);
  assert.ok(!calls[1].url.includes("live=1"), `a person's capture must not be: ${calls[1].url}`);
});

// --- rejection -------------------------------------------------------------
//
// Five `400` handlers used to name one cause and show it whatever the server had actually
// objected to. The worst read "Warning seconds must be ≤ 600" for any rules rejection — so a
// 5,000-minute daily budget sent the parent to a field they had not touched, and which could not
// have been the problem since it is the one input carrying a `max`. `src/error.rs` renders every
// `AppError` as `{"error": "..."}` and `Rules::validate` alone has five distinct reasons, so the
// correct answer was already on the wire and being discarded.
//
// The fallback is not a nicety: axum's `Json` extractor rejects a malformed body before any
// handler runs and answers in plain text, so "invalid type: string, expected u32 at line 1
// column 42" is a reachable string. It must never reach a toast.

const stubResponse = (body) => ({
  json: async () => {
    if (body instanceof Error) throw body;
    return body;
  },
});

test("rejection shows the reason the server gave, capitalised", async () => {
  const app = loadApp();
  const msg = await app.rejection(
    stubResponse({ error: "daily limit must be <= 10080 minutes" }),
    "Could not save rules",
  );
  assert.equal(msg, "Daily limit must be <= 10080 minutes");
});

test("rejection keeps a multi-line message whole rather than clipping it", async () => {
  // `change_password` reuses console-shaped messages whose second line carries the counted and
  // required totals. First-line-only would drop exactly the part worth reading.
  const app = loadApp();
  const msg = await app.rejection(
    stubResponse({ error: "that password is too short.\n  counted:  5 characters" }),
    "fallback",
  );
  assert.ok(msg.includes("counted:  5 characters"), `detail was dropped: ${msg}`);
});

test("rejection falls back when the body is not ours", async () => {
  const app = loadApp();
  // Axum's own extractor rejection: plain text, so `.json()` throws.
  assert.equal(
    await app.rejection(stubResponse(new SyntaxError("Unexpected token")), "Could not save rules"),
    "Could not save rules",
  );
  // Valid JSON, but not our envelope.
  assert.equal(
    await app.rejection(stubResponse({ detail: "nope" }), "Could not save curfew"),
    "Could not save curfew",
  );
  // Present but empty, which would otherwise toast an empty alert.
  assert.equal(
    await app.rejection(stubResponse({ error: "   " }), "Could not save routine"),
    "Could not save routine",
  );
  // Present but not a string.
  assert.equal(
    await app.rejection(stubResponse({ error: 400 }), "Could not save rules"),
    "Could not save rules",
  );
});

// --- the three handlers that stopped restating the server's limits ----------
//
// `grantExtra`, `issueCode` and `applyRoutine` each printed a sentence of their own on a 400. Two
// of them named a *number* -- "Minutes out of range (1-240)" -- copied from a constant living on
// the other side of the wire, and `src/web.rs` carried a loop asserting the copies still matched
// `MAX_REQUEST_MINUTES` and `MAX_CODE_MINUTES`. `api::require_minutes` and the active-code cap now
// send their bound with the refusal, so the copies are gone and the loop went with them.
//
// These tests are what replaced that loop, and they pin a strictly stronger property. The loop
// could only show that two literals still matched two constants; it could not show that either
// literal ever reached a parent, and it would have gone on passing if the toast had been deleted
// outright. What is asserted here is that whatever the server said is what gets shown -- so a
// limit raised server-side arrives at the toast with no client edit at all, which is the whole
// reason for the change.

/** An app whose fetch refuses with `error`, recording every toast instead of rendering it. */
function appRefusedWith(error) {
  const toasts = [];
  const app = loadApp({
    fetch: async () => ({ ok: false, status: 400, json: async () => ({ error }) }),
  });
  app.toast = (msg, tone) => toasts.push([msg, tone]);
  // The success paths refetch; none of them should run here, but stub them so a regression that
  // takes the wrong branch fails on the assertion rather than on a missing method.
  for (const reload of ["loadToday", "loadUsage", "loadCodes", "loadRules", "loadRoutines"]) {
    app[reload] = () => {};
  }
  return { app, toasts };
}

test("a refused grant shows the bound the server sent, not one copied from it", async () => {
  const { app, toasts } = appRefusedWith("minutes must be between 1 and 240");
  await app.grantExtra(9999);
  assert.deepEqual(toasts, [["Minutes must be between 1 and 240", "error"]]);
});

test("a refused code says which of its two limits fired", async () => {
  // The old string named both at once -- "Minutes 1-240, and at most 50 active codes" -- because
  // the client had no way to tell which had. That was a workaround, not duplication, so removing
  // it makes the message more accurate rather than merely shorter. Each cause now arrives named.
  for (const [sent, shown] of [
    ["minutes must be between 1 and 240", "Minutes must be between 1 and 240"],
    ["at most 50 codes can be active at once", "At most 50 codes can be active at once"],
  ]) {
    const { app, toasts } = appRefusedWith(sent);
    app.newCodeMins = 9999;
    await app.issueCode();
    assert.deepEqual(toasts, [[shown, "error"]], `server sent: ${sent}`);
  }
});

test("a routine that is gone says so, instead of that something could not be done", async () => {
  const { app, toasts } = appRefusedWith("no such routine");
  await app.applyRoutine("Homework");
  assert.deepEqual(toasts, [["No such routine", "error"]]);
});

test("a refusal carrying no message still falls back to the handler's own sentence", async () => {
  // The fallback is the half that matters most here: axum's `Json` extractor rejects a malformed
  // body in plain text *before* any handler runs, so a 400 with no `error` field is reachable and
  // "invalid type: string, expected u32 at line 1 column 42" must never reach a toast.
  for (const [method, arg, fallback] of [
    ["grantExtra", 30, "Could not grant time"],
    ["issueCode", undefined, "Could not generate a code"],
    ["applyRoutine", "Homework", "Could not apply routine"],
  ]) {
    const toasts = [];
    const app = loadApp({
      fetch: async () => ({
        ok: false,
        status: 400,
        json: async () => {
          throw new SyntaxError("Unexpected token");
        },
      }),
    });
    app.toast = (msg, tone) => toasts.push([msg, tone]);
    for (const reload of ["loadToday", "loadUsage", "loadCodes", "loadRules", "loadRoutines"]) {
      app[reload] = () => {};
    }
    await app[method](arg);
    assert.deepEqual(toasts, [[fallback, "error"]], `${method} lost its fallback`);
  }
});

// --- budgetTone ------------------------------------------------------------
//
// Extracted when the sticky summary strip needed the same thresholds the Today card's progress bar
// already had inline. The value of extracting it is that the two cannot drift: a strip showing
// amber above a bar showing green is worse than either being wrong alone, because the parent has
// to work out which one to believe.

test("budgetTone escalates at the thresholds, not around them", () => {
  const app = loadApp();
  assert.equal(app.budgetTone(0), "error", "no time left is the urgent case");
  assert.equal(app.budgetTone(1), "warning");
  assert.equal(app.budgetTone(15), "warning", "15 is the boundary and must be inclusive");
  assert.equal(app.budgetTone(16), "primary", "one past the boundary is not yet a warning");
  assert.equal(app.budgetTone(600), "primary");
});

test("budgetTone treats an unknown remaining as ordinary, never as urgent", () => {
  const app = loadApp();
  // `today` is null before the first load and after a failed one. Painting the bar red there would
  // tell a parent their child is out of time when nothing has been measured at all.
  assert.equal(app.budgetTone(null), "primary");
  assert.equal(app.budgetTone(undefined), "primary");
});

// --- noteOtherLimit at its call sites ---------------------------------------
//
// Screen time and bedtime are independent limits, so moving one leaves the other free to stop the
// child anyway. Both grant paths return a note saying so, and a note that exists and is not shown
// is worth exactly nothing — it is the same silent broken promise the notes were added to end.
//
// These test the *call sites*, not `noteOtherLimit` itself, and that distinction is the whole
// reason they exist. Removing `this.noteOtherLimit(j)` from `extendCurfew` was measured to leave
// all 148 tests passing: the helper was covered, the line calling it was not. That is the fifth
// instance of one shape found in this repo in two days — a pure helper is cheap to test and gets
// tested well, while the one line wiring it in is reachable only through an async method and gets
// nothing at all. The `web-mutants` job in `ci.yml` now catches the next one.

/** An app whose fetch always succeeds and returns `body`, recording the toasts raised. */
function appReturning(body) {
  const toasts = [];
  const app = loadApp({
    fetch: async () => ({ ok: true, status: 200, json: async () => body }),
  });
  app.toast = (msg, kind) => toasts.push([msg, kind]);
  // What still closes afterwards is asked in its own tests, near the end of this file.
  app.checkStillCloses = () => {};
  return { app, toasts };
}

test("extendCurfew shows the budget note when screen time will stop them anyway", async () => {
  const note = "Screen time is already used up, so the PC will still lock";
  const { app, toasts } = appReturning({ until: "23:30", budget_note: note });

  await app.extendCurfew(30);

  const warnings = toasts.filter(([, kind]) => kind === "warning").map(([msg]) => msg);
  assert.deepEqual(
    warnings,
    [note],
    `the parent must be told the extension will not help; toasts were ${JSON.stringify(toasts)}`,
  );
  // The success toast still stands on its own, so the confirmation reads as a confirmation.
  assert.ok(
    toasts.some(([, kind]) => kind === "success"),
    "the extension still succeeded and should still say so",
  );
});

test("grantExtra shows the curfew note when bedtime will stop them anyway", async () => {
  const note = "Bedtime is in force now, so the PC will still shut down";
  const { app, toasts } = appReturning({ curfew_note: note });

  await app.grantExtra(30);

  const warnings = toasts.filter(([, kind]) => kind === "warning").map(([msg]) => msg);
  assert.deepEqual(warnings, [note], `toasts were ${JSON.stringify(toasts)}`);
});

test("neither call site invents a warning when there is nothing to say", async () => {
  for (const [name, args] of [
    ["extendCurfew", [30]],
    ["grantExtra", [30]],
    ["grantAppExtra", ["app", "*roblox*", 30]],
  ]) {
    const { app, toasts } = appReturning({ until: "23:30" });
    await app[name](...args);
    const warnings = toasts.filter(([, kind]) => kind === "warning");
    assert.deepEqual(warnings, [], `${name} warned with no note present: ${JSON.stringify(toasts)}`);
  }
});

// ---------------------------------------------------------------------------
// What was refused today
// ---------------------------------------------------------------------------
//
// Like the certificate line, this card is ABSENT on almost every day — which is what makes it
// worth noticing on the day it is not. The counts arrive already summed from the server, so these
// tests are about presentation only: which rows are shown, and whether the wording states a fact
// about the tool rather than a guess about the child.

test("nothing refused renders no card at all", () => {
  const a = loadApp();
  a.today = { refused: { clock_changes: 0, day_resets: 0, shutdown_cancels: 0 }, refused_total: 0 };
  assert.equal(a.refusedAny, false, "a card reading '0, 0, 0' every evening stops being read");
  // Length, not `deepEqual` against a literal: app.js is evaluated in a `vm` realm, so an array
  // it creates has a different `Array.prototype` and strict deep-equality rejects it. Same
  // reason as `themeOptions` above.
  assert.equal(a.refusedRows().length, 0);
});

test("the card is absent before the first answer, rather than claiming a quiet day", () => {
  const a = loadApp();
  assert.equal(a.refusedAny, false, "no reading yet is not the same as nothing happened");
  assert.equal(a.refusedRows().length, 0, "and it must not throw reaching into an absent answer");
});

test("only the refusals that happened get a row", () => {
  const a = loadApp();
  a.today = { refused: { clock_changes: 3, day_resets: 0, shutdown_cancels: 1 }, refused_total: 4 };
  assert.equal(a.refusedAny, true);

  const rows = a.refusedRows();
  assert.equal(rows.length, 2, "a zero row inside the card answers a question nobody asked");
  assert.equal(rows.map((r) => r.key).join(","), "clock,shutdown");
  assert.equal(rows[0].count, 3);
  assert.equal(rows[1].count, 1);
});

test("each row is pluralised, because '1 clock changes' reads as a bug", () => {
  const a = loadApp();
  a.today = { refused: { clock_changes: 1, day_resets: 1, shutdown_cancels: 1 }, refused_total: 3 };
  const text = a.refusedRows().map((r) => r.text).join(" | ");
  assert.match(text, /clock change ignored/);
  assert.doesNotMatch(text, /clock changes ignored/);
  assert.match(text, /shutdown cancelled/);
  assert.doesNotMatch(text, /shutdowns cancelled/);

  a.today = { refused: { clock_changes: 2, day_resets: 2, shutdown_cancels: 2 }, refused_total: 6 };
  const many = a.refusedRows().map((r) => r.text).join(" | ");
  assert.match(many, /clock changes ignored/);
  assert.match(many, /shutdowns cancelled/);
});

// The wording is the feature, not decoration.
//
// A machine that genuinely crossed a time zone produces exactly the same count as one whose clock
// was moved on purpose, so the card must not claim to know which happened. It says what this
// service did — declined a change, refused a reset, re-issued a shutdown — and every one of those
// is checkable. This is also what makes the card safe to show the child, which the research on
// monitoring says is the arrangement that survives; an accusation is the arrangement that does not.
test("the rows state what the tool did, never what the child intended", () => {
  const a = loadApp();
  a.today = { refused: { clock_changes: 2, day_resets: 1, shutdown_cancels: 1 }, refused_total: 4 };
  const text = a.refusedRows().map((r) => r.text).join(" | ").toLowerCase();

  for (const accusation of ["tamper", "cheat", "bypass", "attempt to break", "caught", "suspicious"]) {
    assert.doesNotMatch(
      text,
      new RegExp(accusation),
      `"${accusation}" asserts intent this card cannot know — a family that really travelled ` +
        "produces the identical counts",
    );
  }
  // And it says what actually held, so the parent knows nothing needs doing.
  assert.match(text, /trusted time/);
  assert.match(text, /stood/);
  assert.match(text, /re-issued/);
});

// A wrong password was counted on the server before this card could show it; until then the only
// trace was a red row inside the collapsed access card, so guessing read as a quiet day from the
// top of the page. Same rules as the other rows: its own key, pluralised, and a statement of what
// the tool did — the person typing may be a parent on a phone keyboard.
test("a wrong password gets its own row, saying what held rather than who tried", () => {
  const a = loadApp();
  a.today = { refused: { wrong_passwords: 1 }, refused_total: 1 };
  const one = a.refusedRows();
  assert.equal(one.length, 1);
  assert.equal(one[0].key, "password");
  assert.equal(one[0].count, 1);
  assert.match(one[0].text, /^wrong password refused/);

  a.today = { refused: { wrong_passwords: 4 }, refused_total: 4 };
  const many = a.refusedRows()[0].text.toLowerCase();
  assert.match(many, /^wrong passwords refused/);
  assert.match(many, /nobody was let in/, "it says what held, so the parent knows nothing got in");
  for (const accusation of ["tamper", "cheat", "hack", "break-in", "intruder", "suspicious"]) {
    assert.doesNotMatch(many, new RegExp(accusation), `"${accusation}" claims to know who typed it`);
  }
});

// --- saving rules that put today over the limit ----------------------------------------------
//
// Cutting the limit below what has already been used puts today over the moment the save lands,
// and the enforcer then acts after its short grace — with none of the 15, 5 and 1-minute warnings,
// because there was never a moment when fifteen minutes were left. `POST /api/rules/preview` says
// so before the save; these pin what the dashboard does with the answer.

const OVER = { over: true, was_over: false, used_mins: 95, budget_mins: 60, action: "lock", warn_secs: 30 };

test("a save that puts today over the limit is described before it is made", () => {
  const a = loadApp();
  const lock = a.rulesConsequence(OVER);
  assert.match(lock, /95 minutes/);
  assert.match(lock, /limit is 60/);
  assert.match(lock, /locks the PC/);
  assert.match(lock, /30-second warning/);
  assert.match(lock, /15, 5 or 1-minute warning/, "it says which promise the save breaks");
  assert.match(a.rulesConsequence({ ...OVER, action: "shutdown" }), /shuts the PC down/);

  // Nothing to ask about: still inside the limit, already over before the change (the save is
  // not what does it), warn-only (nothing locks), or no answer at all.
  for (const quiet of [{ ...OVER, over: false }, { ...OVER, was_over: true }, { ...OVER, action: "warn" }, null, undefined]) {
    assert.equal(a.rulesConsequence(quiet), "", JSON.stringify(quiet));
  }
});

/** The component with `fetch` answering the preview with `preview` and recording every URL. */
function savingRules(preview, answer) {
  const urls = [];
  const asked = [];
  const app = loadApp({
    fetch: async (url) => {
      urls.push(url);
      if (url === "/api/rules/preview") {
        if (preview instanceof Error) throw preview;
        return { ok: true, status: 200, json: async () => preview };
      }
      return { ok: true, status: 200, json: async () => ({ ok: true }) };
    },
    confirm: (message) => {
      asked.push(message);
      return answer;
    },
  });
  app.toast = () => {};
  app.loadToday = () => {};
  app.collapseRules = () => {};
  app.rules = { enabled: true, daily_budget_mins: 60, blocklist: [], app_limits: {}, budget_action: "lock", warn_secs: 30 };
  return { app, urls, asked };
}

test("a parent who declines keeps the rules unsaved", async () => {
  const { app, urls, asked } = savingRules(OVER, false);
  await app.saveRules();
  assert.equal(asked.length, 1);
  assert.equal(urls.join(","), "/api/rules/preview", "declining must not send the save");
  assert.equal(app.savingRules, false);
});

test("a parent who confirms saves", async () => {
  const { app, urls } = savingRules(OVER, true);
  await app.saveRules();
  assert.equal(urls.join(","), "/api/rules/preview,/api/rules");
});

test("a save that changes nothing today is not interrupted", async () => {
  const { app, urls, asked } = savingRules({ ...OVER, over: false }, false);
  await app.saveRules();
  assert.equal(asked.length, 0, "no question when the answer is that nothing happens now");
  assert.equal(urls.join(","), "/api/rules/preview,/api/rules");
});

test("a preview that fails never stands between the parent and the save", async () => {
  const { app, urls, asked } = savingRules(new Error("offline"), false);
  await app.saveRules();
  assert.equal(asked.length, 0);
  assert.equal(urls.join(","), "/api/rules/preview,/api/rules", "the save is the authority, not the preview");
});

// --- routine schedules -----------------------------------------------------
//
// A routine that carries times applies itself while they are open, so these two functions decide
// what gets sent to the server and what the parent reads back. The half-filled case is the one
// worth pinning: a parent who types a start and then goes to find the end time must not have a
// window saved on their behalf.

test("routineScheduleToSave sends nothing until both times are set", () => {
  // Lengths, not `deepEqual` against a literal built here — `app.js` is evaluated in a `vm` realm,
  // so an array it creates has a different `Object` and strict deep-equality rejects it however
  // identical the contents. Same reason as the span tests further down.
  const win = (start, end) => ({ start, end, days: {} });
  assert.equal(withState({ newRoutineWindow: win("", "") }).routineScheduleToSave().length, 0);
  assert.equal(
    withState({ newRoutineWindow: win("16:00", "") }).routineScheduleToSave().length,
    0,
    "a start alone is a parent mid-typing, not a schedule",
  );
  assert.equal(
    withState({ newRoutineWindow: win("", "18:00") }).routineScheduleToSave().length,
    0,
    "and neither is an end alone",
  );
});

test("routineScheduleToSave sends one window when both times are set", () => {
  const app = withState({ newRoutineWindow: { start: "16:00", end: "18:00", days: { mon: true } } });
  const out = app.routineScheduleToSave();
  assert.equal(out.length, 1);
  // Spread across the realm boundary before comparing, as the span tests do.
  assert.deepEqual({ ...out[0], days: { ...out[0].days } }, {
    start: "16:00",
    end: "18:00",
    days: { mon: true },
  });
});

test("routineScheduleLabel is empty for a manual routine", () => {
  const app = withState({});
  assert.equal(app.routineScheduleLabel({ name: "Weekend" }), "");
  assert.equal(app.routineScheduleLabel({ name: "Weekend", schedule: [] }), "");
});

test("routineScheduleLabel names the times and the days", () => {
  const app = withState({});
  const label = app.routineScheduleLabel({
    name: "Homework",
    schedule: [{ start: "16:00", end: "18:00", days: { mon: true, tue: true } }],
  });
  assert.match(label, /16:00–18:00/, "the window is shown as typed");
  assert.match(label, /Mon, Tue/, "and the days it applies on");
  assert.doesNotMatch(label, /Applies:/, "the row is a summary, not the editor's sentence");
});

test("routineScheduleLabel says every day when no day is ticked", () => {
  // An empty selector means every day on the server (`Days::includes`), so the summary has to say
  // so — a blank list would read as "no days", which is the opposite of what it does.
  const app = withState({});
  const label = app.routineScheduleLabel({
    name: "Quiet",
    schedule: [{ start: "20:00", end: "21:00", days: {} }],
  });
  assert.match(label, /every day/);
});

test("routineScheduleLabel accounts for windows the editor cannot show", () => {
  // The card edits one window; a hand-written config may hold several, and `Config::rules_at`
  // honours all of them. Reporting only the first would understate what is enforced.
  const app = withState({});
  const label = app.routineScheduleLabel({
    name: "Split",
    schedule: [
      { start: "09:00", end: "10:00", days: {} },
      { start: "16:00", end: "18:00", days: {} },
    ],
  });
  assert.match(label, /\+1 more/);
});

// --- What a practice gate does to his day -----------------------------------------------------
//
// A gate is a CEILING on the day, never a replacement for the parent's daily limit — that
// distinction is the whole design, and it is invisible in the two numbers a parent types. So this
// line names the days those numbers produce. `earned_grant.rs` pins the same arithmetic on the
// server; these pin that the card says the same thing.

const gated = (over) =>
  Object.assign(
    {
      enabled: true,
      tiers: [],
      gate: { allowanceMins: 35, questions: 15, minutesPractised: 30 },
    },
    over,
  );

test("gateTotals says nothing for a provider with no gate", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  // Including one with a full ladder: a plain reward adds time and takes none, so a sentence
  // about "his day" would be describing a limit this integration has no part in.
  assert.equal(app.gateTotals({ enabled: true, tiers: [{ rewardMins: 85 }], gate: null }), "");
});

test("gateTotals names the days the gate's two numbers do not", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  assert.equal(
    app.gateTotals(gated({ tiers: [{ rewardMins: 16 }] })),
    "While he is short he has 35 min · part-way through, 51 min · once he has practised, his normal 120 min",
  );
});

test("gateTotals omits the middle number when there is no rung to reach", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  assert.equal(
    app.gateTotals(gated({})),
    "While he is short he has 35 min · once he has practised, his normal 120 min",
  );
});

test("gateTotals does not print a part-way total the child can never see", () => {
  // The ceiling stops binding at his limit, so a rung worth more than the whole day would name a
  // number nothing can produce — 35 + 200 on a 120-minute day is just 120.
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const line = app.gateTotals(gated({ tiers: [{ rewardMins: 200 }] }));
  assert.doesNotMatch(line, /235/, `got: ${line}`);
  assert.match(line, /^While he is short he has 35 min · once he has practised/);
});

test("gateTotals gates an unlimited day too, and has no number for the far side", () => {
  // A household that sets no daily limit but installs a gate has stated its rule exactly once.
  // `Rules::effective_budget_mins` honours it; this has to say so without inventing a total.
  const app = withState({ lang: "en", rules: { daily_budget_mins: 0, budget_by_weekday: null } });
  assert.equal(
    app.gateTotals(gated({})),
    "While he is short he has 35 min · once he has practised, his normal day",
  );
});

test("gateTotals reports the parent's own day once the gate is switched off", () => {
  // The property the whole ceiling model exists for: off means the ceiling is GONE, not satisfied,
  // and his day is the one his parent set. The shape this replaced left him on the short day.
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  assert.equal(
    app.gateTotals(gated({ enabled: false, tiers: [{ rewardMins: 16 }] })),
    "Gate off — his day is his normal 120 min",
  );
  const noLimit = withState({ lang: "en", rules: { daily_budget_mins: 0, budget_by_weekday: null } });
  assert.equal(noLimit.gateTotals(gated({ enabled: false })), "Gate off — his day is his normal day");
});

test("gateTotals treats a row with no enabled flag as off, not as gating", () => {
  // Fails toward the truth about what is reachable. A real row always carries the flag, so this
  // only fires on one that lost it — and of the two possible mistakes, showing a ceiling that is
  // not in force is the one that makes a parent tighten a rule the child is not under.
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  assert.match(app.gateTotals({ tiers: [], gate: { allowanceMins: 35 } }), /^Gate off/);
});

test("gateTotals reads the per-weekday budget Monday-first, like the server", () => {
  // `Date.getDay()` is Sunday-first and `Rules::budget_by_weekday` is Monday-first. Getting that
  // wrong misreports one day in seven rather than failing, which is why it is asserted against
  // today's actual weekday rather than a fixed index.
  const week = [10, 20, 30, 40, 50, 60, 70];
  const app = withState({ lang: "en", rules: { daily_budget_mins: 999, budget_by_weekday: week } });
  const todaysBase = week[(new Date().getDay() + 6) % 7];
  assert.match(app.gateTotals(gated({})), new RegExp(`his normal ${todaysBase} min$`));
});

test("gateTotals is translated, not assembled in English", () => {
  const app = withState({ lang: "nl", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const line = app.gateTotals(gated({}));
  assert.equal(line, app.tf("gateWhileShort", 35) + " · " + app.tf("gateOnceMet", 120));
  assert.doesNotMatch(line, /While he is short/);
});

// --- A gate nothing on this PC checks ----------------------------------------------------------
//
// With a probe, a check that cannot run lifts the gate — *"we cannot tell"* is not *"he has not
// practised"*. Without one there is nothing on this PC to see a failure: the phone's push is the
// only evidence, and a push that never comes looks exactly like a child who has not practised. So
// an outage holds him at the allowance, the opposite of what a probe-backed gate does, and this
// line is the only place a parent learns that before it happens. `probe::providers_not_checking`
// is where the server decides it.

test("gateUnchecked warns when only the reporting app can lift the gate", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const expected =
    "Only the app on your device can lift this gate — this PC checks nothing. If it stops " +
    "reporting, he stays at 35 min until you switch the app off or add bonus time.";
  assert.equal(app.gateUnchecked(gated({ probeExe: "" })), expected);
  // Absent and blank are the same answer as empty: `providerRows` writes "" for no probe, and
  // `saveProvider` trims what a parent typed before deciding whether one was named.
  assert.equal(app.gateUnchecked(gated({})), expected, "a row with no probe field at all");
  assert.equal(app.gateUnchecked(gated({ probeExe: "   " })), expected, "a probe name of spaces");
});

test("gateUnchecked says nothing where the warning would not be true", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  assert.equal(
    app.gateUnchecked(gated({ probeExe: "studygo-probe.exe" })),
    "",
    "a probe sees its own failure, and a failure lifts the gate — so an outage does not hold him",
  );
  assert.equal(
    app.gateUnchecked({ enabled: true, tiers: [], gate: null, probeExe: "" }),
    "",
    "no gate, nothing to be held under",
  );
  assert.equal(
    app.gateUnchecked(gated({ enabled: false, probeExe: "" })),
    "",
    "switched off, the gate is not in force, and gateTotals already says his day is his own",
  );
});

test("the app that does the checking is not assumed to be on a phone", () => {
  // Voortgang runs on a Mac as well as a phone, and the household this was built for uses the Mac
  // build — so "the app on your phone" told them where to look and was wrong. The intro may name
  // both; everything after it says "your device". Checked in every language, because a sentence
  // corrected only in English is still wrong on the page a Dutch or Turkish parent reads.
  const keys = ["gateUnchecked", "appsThatCanAddBonus", "probeExplained", "noSessionYet", "sessionToday", "sessionDaysAgo"];
  const phoneAlone = { en: /\bphone\b(?! or computer)/i, nl: /\btelefoon\b(?! of computer)/i, tr: /telefon(?!unuzdaki ya da bilgisayar)/i };
  for (const [lang, phone] of Object.entries(phoneAlone)) {
    const app = withState({ lang, rules: { daily_budget_mins: 120, budget_by_weekday: null } });
    for (const key of keys) {
      const text = app.t(key);
      assert.ok(text && text !== key, `${lang}.${key} must exist`);
      assert.doesNotMatch(text, phone, `${lang}.${key} still assumes a phone: ${text}`);
    }
  }
});

test("gateUnchecked is translated, not assembled in English", () => {
  for (const lang of ["nl", "tr"]) {
    const app = withState({ lang, rules: { daily_budget_mins: 120, budget_by_weekday: null } });
    const line = app.gateUnchecked(gated({ probeExe: "" }));
    assert.equal(line, app.tf("gateUnchecked", 35));
    assert.match(line, /35/, `${lang} must carry the allowance: ${line}`);
    assert.doesNotMatch(line, /Only the app/, `${lang} fell back to English: ${line}`);
  }
});

// --- What a check that cannot run does to a gate, said on the line that reports it ----------------
//
// The household chose that a check which cannot run LIFTS the gate — *"we cannot tell"* is not *"he
// has not practised"* — and `probe::providers_not_checking` does exactly that when the loop has gone
// quiet past `PROBE_STALE_SECS` or the last check failed. This line used to answer both with
// "Limits still apply; only earning has stopped", which is true for a plain reward and false for a
// gate: the parent read a 35-minute ceiling the server had already stopped applying.

const probed = (over) =>
  gated(
    Object.assign(
      {
        probeExe: "studygo-probe.exe",
        probeSchedulerAge: 30,
        probeStatus: null,
        secretAt: null,
      },
      over,
    ),
  );
const LIFTED = "Until a check works again the gate is lifted — his normal limits apply, not the 35 min.";
const failed = { at: new Date().toISOString(), error: "no network" };

test("probeSummary says the gate is lifted once this PC has stopped checking", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const line = app.probeSummary(probed({ probeSchedulerAge: 600 }));
  assert.match(line, /^This PC has stopped checking — last look 10 min ago\. · /, line);
  assert.ok(line.includes(LIFTED), `the lift must be said: ${line}`);
  assert.doesNotMatch(line, /Limits still apply/, `a lifted gate is not a limit that applies: ${line}`);
});

test("probeSummary says the gate is lifted when the last check failed", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const line = app.probeSummary(probed({ probeStatus: failed }));
  assert.ok(line.includes("Check failed: no network"), line);
  assert.ok(line.includes(LIFTED), `the lift must be said: ${line}`);
  assert.doesNotMatch(line, /stopped checking/, `the loop is alive; only the check failed: ${line}`);
});

test("probeSummary says the lift once when both causes are true", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const line = app.probeSummary(probed({ probeSchedulerAge: 600, probeStatus: failed }));
  assert.equal(line.split(LIFTED).length - 1, 1, line);
});

test("probeSummary keeps 'limits still apply' where no gate is in force", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const stopped = "This PC has stopped checking — last look 10 min ago. Limits still apply; only earning has stopped.";
  // A plain reward: a stopped check costs minutes not earned, and nothing else.
  const plain = app.probeSummary(probed({ gate: null, probeSchedulerAge: 600, probeStatus: failed }));
  assert.ok(plain.startsWith(stopped), plain);
  assert.doesNotMatch(plain, /gate is lifted/, plain);
  // A gate on a provider that is switched off is not in force, so there is nothing to lift.
  const off = app.probeSummary(probed({ enabled: false, probeSchedulerAge: 600, probeStatus: failed }));
  assert.ok(off.startsWith(stopped), off);
  assert.doesNotMatch(off, /gate is lifted/, off);
});

test("probeSummary calls the loop stopped at the server's own boundary, not one tick early", () => {
  // `probe::scheduler_stale` is `age > SCHEDULER_STALE_SECS`: at exactly 180 the server still keeps
  // the gate, and one second later it lifts it. Both sides, because a `>=` here would tell a parent
  // his gate was lifted for a second in which the server was still enforcing it.
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  const at = app.probeSummary(probed({ probeSchedulerAge: 180 }));
  assert.doesNotMatch(at, /stopped checking|gate is lifted/, `at the boundary: ${at}`);
  const past = app.probeSummary(probed({ probeSchedulerAge: 181 }));
  assert.ok(past.startsWith("This PC has stopped checking — last look 3 min ago. · "), past);
  assert.ok(past.includes(LIFTED), past);
});

test("probeSummary claims no lift the server does not make", () => {
  const app = withState({ lang: "en", rules: { daily_budget_mins: 120, budget_by_weekday: null } });
  // Never ticked: the server reads a heartbeat that was never stamped as a process that has not
  // started its loop yet, not as one that died, and keeps the gate. The line must agree with it.
  const fresh = app.probeSummary(probed({ probeSchedulerAge: null }));
  assert.ok(fresh.startsWith("This PC is not checking. Limits still apply"), fresh);
  assert.doesNotMatch(fresh, /gate is lifted/, fresh);
  // Healthy, and a check that worked: nothing to say about the gate at all.
  const ok = app.probeSummary(probed({ probeStatus: { at: new Date().toISOString(), granted: 16 } }));
  assert.ok(ok.includes("+16 min"), ok);
  assert.doesNotMatch(ok, /gate is lifted|Limits still apply/, ok);
});

test("probeSummary's lifted gate is translated, not assembled in English", () => {
  for (const lang of ["nl", "tr"]) {
    const app = withState({ lang, rules: { daily_budget_mins: 120, budget_by_weekday: null } });
    const line = app.probeSummary(probed({ probeSchedulerAge: 600 }));
    assert.ok(line.startsWith(app.tf("probeChecksStoppedGated", 10) + " · "), `${lang}: ${line}`);
    assert.ok(line.includes(app.tf("probeGateLifted", 35)), `${lang}: ${line}`);
    assert.doesNotMatch(line, /gate is lifted|stopped checking/, `${lang} fell back to English: ${line}`);
  }
});

// --- The settling period, across the two edges that rename it --------------------------------
//
// `first_check_after_mins` on the wire, `probeSettle` in the row, and nothing but these two
// methods in between. The field is `skip_serializing_if` on the server, so **absent is the common
// case** and reading it as `undefined` would put `NaN` into the save body of every provider that
// never set one.

test("providerRows reads the settling period, and its absence as none", async () => {
  const listing = {
    settles: { enabled: true, minutes: 30, probe: { exe: "p", every_mins: 8, first_check_after_mins: 3 } },
    straightaway: { enabled: true, minutes: 20, probe: { exe: "q", every_mins: 8 } },
    noProbe: { enabled: true, minutes: 10 },
  };
  const app = loadApp({ fetch: async () => ({ ok: true, json: async () => listing }) });
  app.toast = () => {};
  await app.loadProviders();
  const byName = Object.fromEntries(app.providerRows.map((r) => [r.name, r]));
  assert.equal(byName.settles.probeSettle, 3);
  assert.equal(byName.straightaway.probeSettle, 0, "the server omits the field at zero, and zero is a real answer");
  assert.equal(byName.noProbe.probeSettle, 0, "and a provider with no probe at all still reads as a number");
});

test("saveProvider sends the settling period, zero included", async () => {
  const bodies = [];
  const app = loadApp({
    fetch: async (_url, opts) => {
      bodies.push(JSON.parse(opts.body));
      return { ok: true, json: async () => ({}) };
    },
  });
  app.toast = () => {};
  app.loadProviders = async () => {};
  const row = (probeSettle) => ({
    name: "studygo",
    enabled: true,
    minutes: 30,
    cap: "",
    tiers: [],
    probeExe: "studygo-probe.exe",
    probeEvery: 8,
    probeSettle,
    remindEveryCheck: true,
  });
  await app.saveProvider(row(3));
  await app.saveProvider(row(0));
  assert.deepEqual(
    bodies.map((b) => b.probe.first_check_after_mins),
    [3, 0],
    "zero must be sent, not dropped: the parent clearing the box is how a settling period is removed",
  );
});

test("saveProvider refuses a settling period outside the box's own range", async () => {
  const toasts = [];
  const app = loadApp({
    fetch: async () => {
      throw new Error("must not reach the server");
    },
  });
  app.toast = (msg) => toasts.push(msg);
  app.loadProviders = async () => {};
  for (const bad of [-1, 241, 1.5]) {
    await app.saveProvider({
      name: "studygo",
      enabled: true,
      minutes: 30,
      cap: "",
      tiers: [],
      probeExe: "studygo-probe.exe",
      probeEvery: 8,
      probeSettle: bad,
      remindEveryCheck: false,
    });
  }
  assert.equal(toasts.length, 3, `each bad value must be refused here: ${JSON.stringify(toasts)}`);
});

// --- The Integrations/Devices join (F6) -------------------------------------------------------

test("pairingSummary says nothing until the device list has actually been fetched", () => {
  // The trap this exists for: `sessions` starts `[]`, so a summary derived from length alone
  // reports "not paired to any device yet" about a perfectly good pairing, purely because the
  // Integrations card rendered before anything fetched `/api/sessions`. Absent is not empty.
  const app = withState({ sessions: [], sessionsLoaded: false });
  assert.equal(app.pairingSummary("studygo"), "");
});

test("pairingSummary reports an installed integration nothing has ever paired to", () => {
  // A real state, and one a parent cannot otherwise see: the entry exists, so the card lists it,
  // and no credential was ever minted for it, so nothing will ever grant.
  const app = withState({ sessions: [], sessionsLoaded: true });
  assert.equal(app.pairingSummary("studygo"), "Not paired to any device yet");
});

test("pairingSummary names the devices paired to this integration and no others", () => {
  const app = withState({
    sessionsLoaded: true,
    sessions: [
      { scope: { kind: "integration", source: "studygo" }, user_agent: "Mozilla/5.0 (Android)" },
      { scope: { kind: "integration", source: "chores" }, user_agent: "Mozilla/5.0 (iPhone)" },
      { scope: { kind: "dashboard" }, user_agent: "Mozilla/5.0 (Macintosh) Safari/605" },
      // A session from before scopes existed. `scopeLabel` renders it as "sign in again"; here it
      // must simply not be counted, and reading `.kind` off null would throw instead.
      { scope: null, user_agent: "Mozilla/5.0 (Windows)" },
    ],
  });
  const label = app.pairingSummary("studygo");
  assert.match(label, /^Paired to /);
  assert.match(label, /Android/);
  assert.doesNotMatch(label, /iPhone/, "another integration's device is not this one's");
  assert.doesNotMatch(label, /Mac/, "and neither is the parent's own browser");
});

test("loadList reports whether it got an answer, so a caller can tell empty from unfetched", async () => {
  // `sessionsLoaded` is only trustworthy if this is. Before it returned anything, a fetch that
  // failed and a list that is genuinely empty were the same value to every caller — which is the
  // bug `pairingSummary` above would otherwise reintroduce in the Integrations card.
  const ok = loadApp({ fetch: async () => ({ ok: true, status: 200, json: async () => [] }) });
  assert.equal(await ok.loadList("/api/sessions", "sessions"), true);

  const bad = loadApp({ fetch: async () => ({ ok: false, status: 500 }) });
  bad.toast = () => {};
  assert.equal(await bad.loadList("/api/sessions", "sessions"), false);

  // A 401 is the session ending, not an answer about devices — and it must not mark the list
  // loaded, or the card would state "not paired to any device" on the way to the login screen.
  const gone = loadApp({ fetch: async () => ({ ok: false, status: 401 }) });
  assert.equal(await gone.loadList("/api/sessions", "sessions"), false);
});

// --- Minting a pairing from the card (F7) -----------------------------------------------------

test("qrDataUri produces an img source, not markup", () => {
  // The server sends SVG source and the obvious way to show it is x-html. This app has no markup
  // sinks and a QR is a poor reason to add the first one, so the picture goes through a data URI
  // the CSP already permits (`img-src 'self' blob: data:`).
  const app = withState({});
  const uri = app.qrDataUri('<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0h1v1z"/></svg>');
  assert.match(uri, /^data:image\/svg\+xml;charset=utf-8,/);
  assert.doesNotMatch(uri, /</, "every angle bracket must be percent-encoded, or it is markup again");
});

test("qrDataUri yields nothing rather than a broken image when there is no QR", () => {
  // `qr_svg` is null when a URL will not fit in a code, and the server still returns a usable
  // link. An <img> pointed at "data:image/svg+xml;charset=utf-8," renders as broken.
  const app = withState({});
  assert.equal(app.qrDataUri(null), "");
  assert.equal(app.qrDataUri(undefined), "");
});

test("pairExpiryLabel reads the server's number instead of restating fifteen", () => {
  // The client must not own this threshold. A hard-coded "15 minutes" here would keep saying so
  // after TTL_SECS changed, which is the same class of bug the phone app's copy of RENEW_WARN_DAYS
  // was until `limits.json` published it (O72).
  const app = withState({});
  assert.equal(app.pairExpiryLabel(900), "15 minutes");
  assert.equal(app.pairExpiryLabel(60), "1 minute", "singular, not '1 minutes'");
  assert.equal(app.pairExpiryLabel(undefined), "", "say nothing rather than invent a window");
  assert.equal(app.pairExpiryLabel(0), "");
});

test("confirmPairing clears the password on every path out, including failure", async () => {
  // Re-asking for the password is pointless if the field then holds it for as long as the tab is
  // open. Checked on the refusal path specifically: the success path is the one you would think
  // to clear.
  const app = loadApp({ fetch: async () => ({ ok: false, status: 401, json: async () => ({}) }) });
  app.toast = () => {};
  app.pairingFor = "studygo";
  app.pairPassword = "hunter2";

  await app.confirmPairing();

  assert.equal(app.pairPassword, "", "a refused attempt must not leave the password in memory");
  assert.equal(app.pairResult, null, "and must not show a link it never received");
});

test("confirmPairing keeps what the server minted", async () => {
  const app = loadApp({
    fetch: async () => ({
      ok: true,
      status: 200,
      json: async () => ({ token: "abc", url: "https://10.0.0.5:9443/p/abc", expires_in_secs: 900 }),
    }),
  });
  app.pairingFor = "studygo";
  app.pairPassword = "correct-horse";

  await app.confirmPairing();

  assert.equal(app.pairPassword, "");
  assert.equal(app.pairResult.url, "https://10.0.0.5:9443/p/abc");
  assert.equal(app.pairingBusy, false, "the button must not stay disabled after it finished");
});


// --- Dashboard language ------------------------------------------------------------------------
//
// The same guarantee `ask-i18n.test.js` holds the child's page to, for the parent's. Tables are
// discovered rather than named, so a fourth language is covered by existing.

test("tf fills one placeholder as it always did, and several in order", () => {
  const app = loadApp();
  assert.equal(app.tf("tGrantedMinutes", 30), "Granted +30 min");
  // Two values, two holes, in the order given — the sentence the redeem toast was gluing from
  // three English fragments.
  assert.equal(app.tf("tCodeWorth", "ABCD", 25), "Code ABCD = 25 min");
});

/** The `UI` object literal from app.js, as `{tag: Set(keys)}`. Read as text: app.js is a browser
 *  script and standing up a DOM to check a data table is a larger decision than the check needs. */
function uiTables() {
  const src = asset("app.js");
  const start = src.indexOf("const UI = {");
  assert.notEqual(start, -1, "could not find the UI table in app.js");
  let depth = 0, end = start;
  for (let i = src.indexOf("{", start); i < src.length; i += 1) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}") { depth -= 1; if (depth === 0) { end = i; break; } }
  }
  const block = src.slice(start, end + 1);
  const tables = {};
  for (const m of block.matchAll(/^ {2}([a-z]{2}): \{/gm)) {
    let d = 0, from = block.indexOf("{", m.index), to = from;
    for (let i = from; i < block.length; i += 1) {
      if (block[i] === "{") d += 1;
      else if (block[i] === "}") { d -= 1; if (d === 0) { to = i; break; } }
    }
    tables[m[1]] = new Set(
      [...block.slice(from, to).matchAll(/^ {4}([A-Za-z][A-Za-z0-9]*):/gm)].map((x) => x[1]),
    );
  }
  return tables;
}

test("every dashboard string exists in every language the selector offers", READS_SOURCE, () => {
  const tables = uiTables();
  const tags = Object.keys(tables);
  assert.ok(tags.length >= 3, `expected en/nl/tr at minimum, found ${tags}`);
  assert.ok(tables.en.size > 100, `expected a real English table, found ${tables.en.size}`);

  for (const tag of tags) {
    if (tag === "en") continue;
    const missing = [...tables.en].filter((k) => !tables[tag].has(k));
    assert.deepEqual(
      missing,
      [],
      `${tag} is missing ${missing.length} dashboard string(s); t() would fall back to English ` +
        `for each, leaving them in the wrong language on a page the parent chose: ` +
        `${missing.join(", ")}`,
    );
  }
});

// Every method the markup calls has to exist on the component.
//
// Alpine resolves a bare `foo()` in a binding against the component object. When it is not there
// the CSP build resolves it to `undefined` and the binding renders **nothing** — no exception, no
// console message, an empty card that looks exactly like a card with nothing to report. That is
// the same silent-failure shape `tests/markup_csp.rs` was written for, and this codebase spends
// more effort avoiding it than almost anything else ("measured" vs absent, `focus_missing`, a
// session marker drawn with no width).
//
// Renaming a method in `app.js` and missing one of its callers in `index.html` is the whole
// failure, and there are 116 call sites.
//
// **Resolved against the real component, not a regex over `app.js`.** The harness already
// evaluates the file exactly as a `<script src>` would, so `typeof app[name] === "function"` is
// the same question Alpine asks at runtime. A first attempt matched method definitions with a
// regex and reported 29 false positives, because `async` shorthand methods do not look like
// `name(`. A scanner that needs a whitelist of things to ignore is one nobody trusts; this one
// needs none.
//
// Adopted while already green — all 116 resolve today — which is the bargain `Cargo.toml`'s
// `[lints]` block makes and states: a rule adopted green costs one commit, and the same rule
// adopted red costs an argument about whether to keep it.
test("every method the markup calls exists on the component", () => {
  const html = asset("index.html");
  // Comments first: this tree is dense with prose naming methods that were removed or renamed,
  // and a guard that reads its own documentation as a call site cries wolf. The dashboard's own
  // stripper, for the reason the import above gives — this had a second copy of that regex.
  const stripped = stripHtml(html).text;

  // Alpine's three attribute spellings: the directive (`x-show`), the `x-on` shorthand (`@click`)
  // and the `x-bind` shorthand (`:class`). Modifiers ride on the name and need no handling.
  // Both quote styles: `src/web.rs`'s `alpine_directives` documents matching only `="` as the
  // flaw that "would go on 'working' in silence the day someone writes `x-text='…'`".
  const ATTR = /(?:x-[a-z:.-]+|@[a-z:.-]+|:[a-z-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
  // An identifier followed by `(`, excluding member calls (`Math.round(`) and Alpine magics
  // (`$el`, `$event`) — neither resolves against the component, so neither is this guard's
  // business. That exclusion is what removes the need for a builtin allow-list.
  const CALL = /(?<![.$\w])([A-Za-z_][\w$]*)\s*\(/g;

  const called = new Set();
  for (const attr of stripped.matchAll(ATTR)) {
    for (const call of (attr[1] ?? attr[2]).matchAll(CALL)) called.add(call[1]);
  }

  // A broken extractor must not be able to pass by finding nothing.
  assert.ok(
    called.size > 80,
    `only ${called.size} bound calls found; the extractor is broken, not the markup`,
  );

  const app = loadApp();
  const missing = [...called].filter((name) => typeof app[name] !== "function").sort();
  assert.deepEqual(
    missing,
    [],
    `index.html binds to ${missing.length} name(s) that are not methods on the component. Alpine ` +
      `resolves each to undefined and renders nothing at all — no error, no console message, an ` +
      `empty element indistinguishable from one with nothing to say: ${missing.join(", ")}`,
  );
});

test("every key the markup calls t() with is answered by the English table", READS_SOURCE, () => {
  const html = asset("index.html");
  const used = [...html.matchAll(T_IN_MARKUP)].map((m) => m[1]);
  assert.ok(used.length > 100, `expected the markup to call t() throughout, found ${used.length}`);
  const en = uiTables().en;
  const missing = [...new Set(used)].filter((k) => !en.has(k));
  assert.deepEqual(
    missing,
    [],
    `index.html calls t() with keys no table answers, which renders the raw key on the page: ` +
      `${missing.join(", ")}`,
  );
});

// A string the parent reads is never a literal at the call site.
//
// The Rust half enforces the same rule with `tests/translated_strings.rs`, and for the same reason
// it gives: the two strings in that crate that were never translated were exactly the two built as
// bare literals instead of going through a function taking the language. A literal cannot be
// translated by a table it never reaches, and nothing about it looks wrong in review.
//
// Scoped to the calls that put text in front of a person. A broad "no capitalised literals"
// rule would flag URLs, event names and CSS classes, and a guard that cries wolf gets deleted.
//
// `confirm()` is a sink too, and a template literal is a literal: four confirmation dialogs and
// one toast shipped in English on a Dutch dashboard while this guard looked only for `toast("`.
// A browser dialog is the one place the page cannot style around a wrong language, and these
// are the destructive actions — signing a device out, removing an integration, replacing the
// settings — where a parent most needs to read what they are agreeing to.
test("no dashboard string reaches a person as a literal at the call site", READS_SOURCE, () => {
  const src = asset("app.js");
  // `toast("...")`, `confirm(`...`)`, `rejection(r, "...")` — a literal in the message position,
  // whichever quote it uses and whether or not it starts on the same line.
  const offenders = [
    ...src.matchAll(/\b(toast|confirm)\(\s*"([^"]{2,})"/g),
    ...src.matchAll(/\b(toast|confirm)\(\s*`([^`]{2,})`/g),
    ...src.matchAll(/\b(rejection)\([A-Za-z_$][\w$]*,\s*"([^"]{2,})"/g),
  ].map((m) => `${m[1]}(): ${JSON.stringify(m[2].slice(0, 60))}`);

  assert.deepEqual(
    offenders,
    [],
    `these reach a parent in English whatever language they chose — move each into the UI table ` +
      `and call t()/tf():\n  ${offenders.join("\n  ")}`,
  );
});

// The dashboard's *labels* are translated; the sentences it assembles are not.
//
// The guard above covers `toast()` and `rejection()`, which were the two shapes that put text in
// front of a person when it was written. There is a third and it is the largest: a method bound
// into the markup with `x-text`, building its answer from English literals. `refusedRows()` was one
// — four English sentences rendered under a heading that went through `t()` — and fixing it only
// found the rest.
//
// This does not demand they be fixed. It demands the list not grow, and not rot: the set is
// asserted **exactly**, so a new bound method building English fails here, and so does leaving a
// method listed after it has been translated. The debt is `O96`; the reason it is being pinned
// rather than paid is written there — the 378 strings already in the tables are machine-produced
// and unreviewed, and doubling that before anyone has read it is the more expensive mistake.
const BUILDS_ENGLISH = [
  "curfewStateLabel", "curfewUntilLabel", "deviceLabel", "enforcementDetail",
  "glanceCert", "glanceEnforcement", "glanceRequests", "glanceToday",
  "pairingSummary", "scopeLabel", "shotAge",
  "todayBarLabel", "windowDayLabel",
];

// `appLabel` maps an executable name to the name its makers use — "chrome.exe" to "Google Chrome".
// Those are proper nouns and translating them would be the defect, not the fix. It is named here
// rather than left to the prose heuristic because the heuristic cannot tell a product name from a
// sentence, and a guard that quietly reclassifies data as untranslated copy teaches people to
// ignore it.
const NOT_COPY = ["appLabel"];

test("no bound method starts building English that no table can translate", READS_SOURCE, () => {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const html = readFileSync(join(root, "assets", "index.html"), "utf8");
  const parsed = stripJs(readFileSync(join(root, "assets", "app.js"), "utf8"));
  assert.ok(!parsed.unterminated, "stripJs mis-parsed app.js, so this scan read nothing reliable");
  const src = parsed.text;

  // Derived from the markup, so a method bound tomorrow is in scope without anyone adding it.
  const bound = [
    ...new Set([
      ...[...html.matchAll(/x-text="([A-Za-z_$][\w$]*)\(/g)].map((m) => m[1]),
      ...[...html.matchAll(/:(?:title|aria-label)="([A-Za-z_$][\w$]*)\(/g)].map((m) => m[1]),
      // `x-for="r in rows()"` reaches text through a property (`x-text="r.text"`), so the method
      // building it is invisible to the two patterns above. That is not hypothetical: it is
      // exactly how `refusedRows()` shipped four English sentences under a translated heading,
      // and a guard that could not have caught the case that prompted it is worth very little.
      ...[...html.matchAll(/x-for="[^"]*\bin\s+([A-Za-z_$][\w$]*)\(/g)].map((m) => m[1]),
    ]),
  ]
    .filter((n) => n !== "t" && n !== "tf" && !NOT_COPY.includes(n))
    .sort();

  assert.ok(
    bound.length > 20,
    `found ${bound.length} bound methods in index.html; the scan is broken, not the markup`,
  );

  const offenders = bound.filter((name) => buildsEnglish(src, name)).sort();
  assert.deepEqual(
    offenders,
    [...BUILDS_ENGLISH].sort(),
    `the set of dashboard methods building English has changed.\n` +
      `  newly building English: ${offenders.filter((n) => !BUILDS_ENGLISH.includes(n)).join(", ") || "(none)"}\n` +
      `  listed but now clean:   ${BUILDS_ENGLISH.filter((n) => !offenders.includes(n)).join(", ") || "(none)"}\n` +
      `A new one means a parent reading Dutch or Turkish gets an English sentence there. ` +
      `A clean one still listed means this list is out of date — remove it.`,
  );
});

// Every English string written straight into the dashboard's markup instead of reached through
// `t()` — visible text, the labels a screen reader speaks, placeholders, and literals inside a
// bound expression. Each is shown as its first forty characters, so a copy edit further along a
// sentence does not fail this.
//
// **Neither guard above sees any of these**, and `O96` said they did ("between them they cover the
// markup"). One scans `app.js` for two call shapes; the other judges methods the markup *calls*.
// Text the markup simply *contains* passes both, so on 2026-10-05 a Dutch or Turkish dashboard
// still had 115 English strings in its markup — every Save, Restore and Terminate button, most
// headings in the screen-time report, all of the help text and every `aria-label`. Twenty of them
// had a translated key already and now use it: nine "Refresh" buttons beside two that were
// translated, and "min" written out eleven times beside seven `t('min')`.
//
// Pinned exactly, like `BUILDS_ENGLISH`, for the same reason `O96` gives for not translating
// them in one sweep: the strings in the tables are machine-produced and unreviewed. So the list
// cannot grow — a new English string in the markup fails here — and cannot rot, because
// translating one without removing it here fails too.
const MARKUP_ENGLISH = [
  "(PID", ")? Unsaved work may be lost.", ", newer than the latest release (", "Active",
  "Apps in this group, comma separated", "At a glance", "Choose a settings file to restore", "Colour theme",
  "Connect", "Copy the child's page link", "Create a pairing link", "Create link",
  "Daily limit in minutes", "Dashboard language",
  "Dashboard password", "Dashboard password",
  "Download your curfew, limits, rules and", "Enforcing",
  "Enter your dashboard password once more.", "Expand to fill the window (Esc to close)",
  "First seen", "Games", "Generate code", "Give it times and it runs", "Group name", "Homework",
  "How often the live view refreshes",
  "Language for the child's page", "Limits and curfew may not be applied rig",
  "Live view stopped updating.", "More-time requests",
  "Name for this routine", "No daily limit set — tracking only. Set",
  "No times set — this routine stays manual", "Nothing set up yet", "Pairing QR code", "Remove app",
  "Remove group", "Remove limit", "Remove window", "Restore", "Routine", "Save", "Save",
  "Save current as routine", "Scan this with the phone that has the ap",
  "Screen time and the curfew are anchored", "Screenshot, full size",
  "Shared daily limit in minutes", "Sign in", "Sign in", "Take screenshot", "Terminate",
  "This PC is running", "This PC never contacts the internet. The",
  "Today's screen time", "Update", "What was refused today",
  "at any time.", "at least 8 characters", "browser, on the device you are reading t",
  "check for a newer version",
  "is available — this PC has",
  "is running now — these are its settings,",
  "min left", "min left", "min used",
  "min used today", "of", "on the PC.", "on this PC ·", "reports which zone is anchored.",
  "screen of the monitored PC", "screen of the monitored PC — click to en", "to a phone",
  "to start enforcing.", "while that window is open — \"no games 16",
];

// What reads as English but is not copy. The sign-in heading is the product's deliberately bland
// name on the child's PC, which the `<title>` shares; "Nestwatch" and `nestwatch doctor` are a
// name and a command; the rest are file names, and one group word, shown as examples of what to
// type.
const MARKUP_NOT_COPY = [
  "🩺 Host Health", "🪺 Nestwatch", "Nestwatch", "nestwatch doctor",
  "game.exe", "chrome.exe", "Minecraft.exe, RobloxPlayerBeta.exe", "roblox", "studygo-probe.exe",
];

test("no English is written into the markup outside the language tables", () => {
  const html = stripHtml(asset("index.html")).text;
  const hasWord = (s) => /[A-Za-z]{2,}/.test(s);
  const found = [];
  // Text between tags, unless the element replaces it at runtime with `x-text`/`x-html`.
  for (const [, tag, raw] of html.matchAll(/(<[a-zA-Z][^<>]*>|<\/[a-zA-Z]+>)([^<>]+)(?=<)/g)) {
    const s = raw.replace(/\s+/g, " ").trim();
    if (!hasWord(s) || /^<(style|script|title)\b/.test(tag)) continue;
    if (!tag.startsWith("</") && /\sx-(text|html)=/.test(tag)) continue;
    found.push(s);
  }
  // What a person reads or hears from an attribute.
  for (const [, value] of html.matchAll(/\s(?:aria-label|title|placeholder|alt)="([^"]*)"/g)) {
    if (hasWord(value)) found.push(value);
  }
  // Literals inside a bound expression; a lone lower-camel word there is a `t()` key, not copy.
  for (const [, expr] of html.matchAll(/\s(?:x-text|:title|:aria-label|:placeholder)="([^"]*)"/g)) {
    for (const [, lit] of expr.matchAll(/'([^']*)'/g)) {
      if (hasWord(lit) && !/^[a-z][A-Za-z0-9]*$/.test(lit)) found.push(lit.trim());
    }
  }
  const english = found
    .filter((s) => !MARKUP_NOT_COPY.includes(s))
    .map((s) => s.slice(0, 40).trimEnd())
    .sort();

  assert.ok(english.length > 50, `found only ${english.length}; the scan is broken, not the markup`);
  const pinned = [...MARKUP_ENGLISH].sort();
  const extra = english.filter((s, i, all) => all.indexOf(s) === i)
    .filter((s) => english.filter((x) => x === s).length > pinned.filter((x) => x === s).length);
  const gone = pinned.filter((s, i, all) => all.indexOf(s) === i)
    .filter((s) => pinned.filter((x) => x === s).length > english.filter((x) => x === s).length);
  assert.deepEqual(
    [...english],
    pinned,
    `the English written into index.html has changed.\n` +
      `  new English in the markup: ${extra.join(" | ") || "(none)"}\n` +
      `  pinned but no longer there: ${gone.join(" | ") || "(none)"}\n` +
      `New copy belongs in the UI tables behind t(). A string translated away must leave this list.`,
  );
});

/** Does `name`'s method body contain an English sentence that never reaches a language table? */
function buildsEnglish(src, name) {
  const body = methodBody(src, name);
  assert.ok(body !== null, `no method body found for ${name}() — the scan cannot judge it`);
  // Blank out the key argument of `this.t("…")` / `this.tf("…")`: those ARE translated, and their
  // keys are lowercase words that would otherwise read as prose.
  const outside = body.replace(/this\.tf?\(\s*"(?:[^"\\]|\\.)*"/g, "this.t(K");
  const literals = outside.match(/"(?:[^"\\]|\\.)*"|`(?:[^`\\]|\\.)*`/g) || [];
  return literals.some(isProse);
}

/** The `{ … }` body of a component method, matched by brace depth. */
function methodBody(src, name) {
  const at = new RegExp(`^    ${name}\\(`, "m").exec(src);
  if (!at) return null;
  const open = src.indexOf("{", at.index);
  let depth = 0;
  for (let i = open; i < src.length; i++) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}" && (depth -= 1) === 0) return src.slice(open, i + 1);
  }
  return null;
}

/**
 * Two plain words in a row is a sentence; anything else is data.
 *
 * Deliberately crude, and tuned against the real file rather than invented: `${…}` holes are
 * removed first so an interpolated sentence still reads as one, and a token carrying a hyphen, a
 * digit or a dot is not a word — which is what keeps CSS class lists ("bg-success ring-2") and
 * executable names ("chrome.exe") out without an allowlist per case.
 */
function isProse(literal) {
  const words = literal
    .slice(1, -1)
    .replace(/\$\{[^}]*\}/g, " ")
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.replace(/[.,:;!?—–-]+$/, ""));
  return words.some((w, i) => /^[A-Za-z]{2,}$/.test(w) && /^[A-Za-z]{2,}$/.test(words[i + 1] ?? ""));
}

test("every UI key is used, and every used key exists", READS_SOURCE, () => {
  const js = asset("app.js");
  const html = asset("index.html");
  const en = uiTables().en;

  // `LOCAL_EVENT_KEYS` names the keys for the PC's own audit rows, which `auditLabel` reaches
  // through the map rather than a literal call. Read from the map itself, and required to be found,
  // so renaming the map cannot quietly turn its keys dead — and a key it names wrongly is "missing".
  const localEvents = js.match(/\nconst LOCAL_EVENT_KEYS = \{([^}]*)\}/);
  assert.ok(localEvents, "LOCAL_EVENT_KEYS must exist for this scan to read it");
  const used = new Set([
    ...[...html.matchAll(T_IN_MARKUP)].map((m) => m[1]),
    ...[...js.matchAll(/\bthis\.tf?\("([A-Za-z0-9]+)"/g)].map((m) => m[1]),
    ...[...localEvents[1].matchAll(/:\s*"([A-Za-z0-9]+)"/g)].map((m) => m[1]),
  ]);

  const missing = [...used].filter((k) => !en.has(k));
  assert.deepEqual(missing, [], `called but absent from the table: ${missing.join(", ")}`);

  // A dead key is not a bug, but it is a translation someone paid for and nobody reads, and it is
  // the shape a renamed key leaves behind.
  const dead = [...en].filter((k) => !used.has(k));
  assert.deepEqual(dead, [], `in the table but never used: ${dead.join(", ")}`);
});

// --- names in the blocklist and the per-app limits ------------------------------------------
//
// A parent set a 45-minute limit on "Roblox" and the game kept running: limits name programs
// exactly, and Roblox runs as RobloxPlayerBeta.exe. A name without a * is still one program; a * at
// an end reaches every match. These pin what the dashboard shows about that before it bites.

test("a save that leaves limits already used up names them, and asks once", () => {
  const a = loadApp();
  const closes = [
    { name: "*roblox*", used_mins: 200, limit_mins: 45 },
    { name: "Games", used_mins: 61, limit_mins: 60 },
  ];
  const quiet = { over: false, was_over: false, closes_now: closes };
  const alone = a.rulesConsequence(quiet);
  assert.match(alone, /\*roblox\* \(200 of 45 min\), Games \(61 of 60 min\)/);
  assert.match(alone, /closed with no warning first\.\n\nSave anyway\?$/);
  // With a lock as well, both are said, and the question is asked once.
  const both = a.rulesConsequence({ ...OVER, closes_now: closes });
  assert.match(both, /^Saving closes \*roblox\*/);
  assert.match(both, /locks the PC/);
  assert.equal(both.split("Save anyway?").length - 1, 1, both);
  // Nothing closes and nothing locks: no question.
  assert.equal(a.rulesConsequence({ over: false, was_over: false, closes_now: [] }), "");
});

/** The component with `fetch` answering the names preview from `answers`, in order. */
function previewing(answers) {
  const asked = [];
  const app = loadApp({
    fetch: async (url, init) => {
      asked.push({ url, body: JSON.parse(init.body) });
      const answer = answers.shift();
      if (answer instanceof Error) throw answer;
      return { ok: answer.ok !== false, status: 200, json: async () => answer };
    },
  });
  return { app, asked };
}

test("the line under a name says what it reaches, and only once there is an answer", async () => {
  const { app, asked } = previewing([
    { programs: ["RobloxPlayerBeta.exe", "YellowRoblox.exe"] },
    { programs: [] },
  ]);
  assert.equal(app.nameMatchText("*roblox*"), "", "no answer yet is not 'nothing'");
  await app.previewName(" *roblox* ");
  assert.deepEqual(asked[0], { url: "/api/rules/words-preview", body: { names: ["*roblox*"] } });
  const reaches = "Reaches now: RobloxPlayerBeta.exe, YellowRoblox.exe";
  assert.equal(app.nameMatchText("*roblox*"), reaches);
  assert.equal(app.nameMatchText(" *roblox* "), reaches, "read back as it is kept, without spaces");
  await app.previewName("*roblox*");
  assert.equal(asked.length, 1, "a name already answered is not asked again");
  await app.previewName("Roblox");
  assert.equal(app.nameMatchText("Roblox"), "Reaches nothing running now.");
  for (const blank of ["", "   ", undefined, null]) {
    await app.previewName(blank);
    assert.equal(app.nameMatchText(blank), "", String(blank));
  }
  assert.equal(asked.length, 2, "a blank name is not asked about");
});

test("a failed answer leaves the line blank and is asked again", async () => {
  // A refusal is not an answer, even one that carries a list.
  const refused = { ok: false, programs: ["refused.exe"] };
  const { app, asked } = previewing([new Error("offline"), refused, { programs: null }, { programs: ["a.exe"] }]);
  for (let i = 0; i < 3; i += 1) {
    await app.previewName("*game*");
    assert.equal(app.nameMatchText("*game*"), "", `attempt ${i + 1}`);
  }
  await app.previewName("*game*");
  assert.equal(asked.length, 4);
  assert.equal(app.nameMatchText("*game*"), "Reaches now: a.exe");
});

// A <progress> with no value attribute is indeterminate, which daisyUI draws as a bar sliding back
// and forth. Alpine skips writing a value equal to the one the element reports, and an
// indeterminate bar reports 0, so a bar bound to exactly 0 never got the attribute and slid instead
// of standing empty — a parent read it as something happening. Each bound bar starts at 0.
// "Which apps he used wasn't recorded" is decided twice: by the server for the Today card
// (`FOCUS_EVIDENCE_SECS` in src/rules.rs) and here for the Activity card's days. Changing one
// alone would let the two cards disagree about the same day.
test("the Activity card's 'apps not recorded' cutoff is the server's", READS_SOURCE, () => {
  const rs = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "..", "..", "src", "rules.rs"), "utf8");
  const secs = rs.match(/^const FOCUS_EVIDENCE_SECS: u64 = (\d+);$/m);
  const mins = asset("app.js").match(/^const ACT_FOCUS_EVIDENCE_MINS = (\d+);$/m);
  assert.ok(secs && mins, "one of the two constants has moved or been renamed; find it before relaxing this");
  assert.equal(Number(mins[1]) * 60, Number(secs[1]));
});

// `btn-active` is a faint fill in these themes. A chosen button reads as chosen only because its
// neighbours carry no button chrome, which `btn-ghost` removes; against plain `btn` neighbours it
// measured 1.04:1. The comment above the refresh cadence says so, and the Activity tabs shipped
// with `: ''` anyway, so it is a test now.
test("a button that can be the chosen one leaves its neighbours without chrome", READS_SOURCE, () => {
  const toggles = asset("index.html").match(/'btn-active'\s*:\s*'[^']*'/g) || [];
  assert.ok(toggles.length >= 4, `found ${toggles.length} toggles; the scan is broken, not the markup`);
  assert.deepEqual(toggles.filter((t) => !t.endsWith("'btn-ghost'")), []);
});

test("every bound progress bar starts determinate", READS_SOURCE, () => {
  const bars = [...asset("index.html").matchAll(/<progress\b[^>]*>/g)].map((m) => m[0]);
  assert.ok(bars.length > 0);
  for (const bar of bars.filter((b) => /:value=/.test(b))) {
    assert.match(bar, /\svalue="0"/, bar);
  }
});

// ---------------------------------------------------------------------------
// Extra time today on one app limit or group
// ---------------------------------------------------------------------------
//
// The server keeps the raise beside the saved limit with today's date, so nothing here changes a
// rule. These pin what the dashboard sends, what it says back, and that it shows the server's own
// reason when one is given — the same contract `grantExtra` keeps.

/**
 * An app whose fetch answers every call with `response`, recording each call's URL and body and
 * each refresh of the Today and history cards. `confirm` answers any question asked, and records it.
 */
function appAnswering(response, confirmAnswer = true) {
  const calls = [];
  const toasts = [];
  const asked = [];
  const app = loadApp({
    fetch: async (url, init) => {
      calls.push([url, JSON.parse(init.body)]);
      if (response instanceof Error) throw response;
      return response;
    },
    confirm: (message) => {
      asked.push(message);
      return confirmAnswer;
    },
  });
  app.toast = (msg, kind) => toasts.push([msg, kind]);
  const reloaded = [];
  app.loadToday = () => reloaded.push("today");
  app.loadUsage = () => reloaded.push("usage");
  app.checkStillCloses = () => {}; // asked in its own tests, near the end of this file
  return { app, calls, toasts, asked, reloaded };
}

const okWith = (body) => ({ ok: true, status: 200, json: async () => body });
const refusedWith = (status, error) => ({ ok: false, status, json: async () => ({ error }) });

test("grantAppExtra asks for today's raise on that one limit, and says so", async () => {
  const { app, calls, toasts, reloaded } = appAnswering(okWith({ ok: true, minutes: 30 }));

  await app.grantAppExtra("group", "Games", 30);

  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], "/api/app-extra");
  assert.deepEqual(calls[0][1], { kind: "group", name: "Games", minutes: 30 });
  assert.deepEqual(toasts, [["Games: +30 min today", "success"]]);
  assert.equal(reloaded.join(","), "today,usage", "the Today card and the history both move");
  assert.equal(app.grantingAppExtra, false, "the buttons come back");
});

test("grantAppExtra passes on the note when the daily limit ends the day first", async () => {
  const note = "Screen time for today ends in 5 min at the daily limit";
  const { app, toasts } = appReturning({ ok: true, minutes: 30, budget_note: note });

  await app.grantAppExtra("app", "*roblox*", 30);

  const warnings = toasts.filter(([, kind]) => kind === "warning").map(([msg]) => msg);
  assert.deepEqual(warnings, [note]);
});

test("a refused raise shows the server's reason, for an unknown limit as for a bad amount", async () => {
  for (const [status, sent, shown] of [
    [404, 'no limit named "notepad.exe" is in force', 'No limit named "notepad.exe" is in force'],
    [400, "one limit can be given at most 1440 extra minutes in a day", "One limit can be given at most 1440 extra minutes in a day"],
  ]) {
    const { app, toasts, reloaded } = appAnswering(refusedWith(status, sent));
    await app.grantAppExtra("app", "notepad.exe", 30);
    assert.deepEqual(toasts, [[shown, "error"]], `${status}`);
    assert.equal(reloaded.length, 0, "nothing changed, so nothing to reload");
    assert.equal(app.grantingAppExtra, false);
  }
});

test("a raise that fails some other way falls back to the handler's own sentence", async () => {
  for (const [answer, shown] of [
    [refusedWith(500, "internal"), "Could not grant time"],
    [new TypeError("Failed to fetch"), "Request failed"],
  ]) {
    const { app, toasts } = appAnswering(answer);
    await app.grantAppExtra("app", "*roblox*", 15);
    assert.deepEqual(toasts, [[shown, "error"]]);
    assert.equal(app.grantingAppExtra, false, "the buttons come back after a failure too");
  }
});

// A row as the Today card holds it: 40 minutes used, a usual limit of 60 raised by 30 today.
const raisedRow = (used) => ({ name: "Games", used_mins: used, limit_mins: 90, extra_mins: 30 });

test("undoAppExtra takes today's raise back off that limit", async () => {
  const { app, calls, toasts, reloaded, asked } = appAnswering(okWith({ ok: true }));

  await app.undoAppExtra("group", raisedRow(40));

  assert.equal(asked.length, 0, "under the usual limit, nothing closes, so nothing is asked");
  assert.equal(calls[0][0], "/api/app-extra/undo");
  assert.deepEqual(calls[0][1], { kind: "group", name: "Games" });
  assert.deepEqual(toasts, [["Games: back to the usual limit", "success"]]);
  assert.equal(reloaded.join(","), "today,usage");
  assert.equal(app.grantingAppExtra, false);
});

test("taking back a raise that would close the program now asks first", async () => {
  for (const used of [60, 75]) {
    const declined = appAnswering(okWith({ ok: true }), false);
    await declined.app.undoAppExtra("group", raisedRow(used));
    assert.deepEqual(declined.asked, [
      `Taking back today's extra time closes Games now: ${used} min used today, against its usual 60 min. Take it back?`,
    ]);
    assert.equal(declined.calls.length, 0, `declining at ${used} min sends nothing`);

    const confirmed = appAnswering(okWith({ ok: true }), true);
    await confirmed.app.undoAppExtra("group", raisedRow(used));
    assert.equal(confirmed.calls.length, 1, `confirming at ${used} min takes it back`);
  }
  const under = appAnswering(okWith({ ok: true }), false);
  await under.app.undoAppExtra("group", raisedRow(59));
  assert.equal(under.asked.length, 0, "a minute under the usual limit closes nothing");
  assert.equal(under.calls.length, 1);
});

test("a failed undo says why, or falls back to its own sentence", async () => {
  for (const [answer, shown] of [
    [refusedWith(404, '"Games" has no extra time today'), '"Games" has no extra time today'],
    [refusedWith(500, "internal"), "Could not take back the extra time"],
    [new TypeError("Failed to fetch"), "Request failed"],
  ]) {
    const { app, toasts, reloaded } = appAnswering(answer);
    await app.undoAppExtra("group", raisedRow(40));
    assert.deepEqual(toasts, [[shown, "error"]]);
    assert.equal(reloaded.length, 0);
    assert.equal(app.grantingAppExtra, false);
  }
});

test("the history names the limit a raise was given to, and the one set back", () => {
  const app = loadApp();
  assert.equal(
    app.usageDetail({ event: "app_extra_granted", kind: "app", name: "chrome.exe", minutes: 30, today_mins: 45 }),
    "Google Chrome: +30 min",
  );
  assert.equal(app.usageDetail({ event: "app_extra_undone", kind: "group", name: "Games" }), "Games");
  assert.equal(
    app.usageDetail({ event: "extra_time_granted", minutes: 30, source: "parent" }),
    "30 min",
    "other rows read as they always did",
  );
});

// A countdown row used to read "app_limit", or "—" for the PC's and bedtime's: the history said a
// warning went out but not which limit it was for, nor how much time it promised.
test("a countdown row says what it counted down and how much was left", () => {
  const app = loadApp();
  const group = {
    event: "app_countdown", limit: "Games", reason: "group_pool",
    minutes_remaining: 5, limit_mins: 60, closes: ["Minecraft.exe"],
  };
  assert.equal(app.usageDetail(group), "Games: 5 min left");
  assert.equal(
    app.usageDetail({
      event: "app_countdown", limit: "chrome.exe", reason: "app_limit",
      minutes_remaining: 15, limit_mins: 60, closes: ["chrome.exe"],
    }),
    "chrome.exe: 15 min left",
    "by the name the popup used, not the reason tag",
  );
  assert.equal(
    app.usageDetail({ event: "budget_countdown", minutes_remaining: 1, minutes_used: 119, budget: 120 }),
    "1 min left",
  );
  assert.equal(app.usageDetail({ event: "curfew_countdown", minutes_remaining: 15 }), "15 min left");
  app.lang = "nl";
  assert.equal(app.usageDetail(group), "Games: nog 5 min");
  assert.equal(app.usageDetail({ event: "curfew_countdown", minutes_remaining: 15 }), "nog 15 min");
  app.lang = "tr";
  assert.equal(app.usageDetail(group), "Games: 5 dk kaldı");
  assert.equal(app.usageDetail({ event: "budget_countdown", minutes_remaining: 1 }), "1 dk kaldı");
});

// What a parent opens the page to do comes before what they set up once. On a phone every card is a
// screen's height or more, so the order is the distance: the bonus-time buttons were two screens
// down, and a child's waiting request further still.
test("requests and today's time come before everything else on the page", READS_SOURCE, () => {
  const html = stripHtml(asset("index.html")).text;
  const at = (needle) => {
    const i = html.indexOf(needle);
    assert.ok(i >= 0, `the page no longer has ${needle}`);
    return i;
  };
  const order = [
    'aria-label="At a glance"',
    'x-show="showRequests()">',
    "grantExtra(15)",
    'x-text="t(\'refusedToday\')"',
    'x-text="t(\'screen\')"',
  ].map(at);
  assert.deepEqual(order, [...order].sort((a, b) => a - b), "summary, requests, today, then the rest");
});

test("the note on how app names match is given once, before both lists it covers", READS_SOURCE, () => {
  const html = stripHtml(asset("index.html")).text;
  assert.equal(html.split("t('appNamesHint')").length - 1, 1, "the same paragraph twice is a scroll");
  const hint = html.indexOf("t('appNamesHint')");
  assert.ok(hint < html.indexOf("t('blockedAppsKilledOnSight')"), "before the blocked apps");
  assert.ok(html.indexOf("t('blockedAppsKilledOnSight')") < html.indexOf("t('perAppDailyLimits')"));
});

test("the screenshot box is small on a phone until there is a picture to show", READS_SOURCE, () => {
  const box = asset("index.html").match(/<div class="([^"]*)"\s+:class="shotUrl \|\| loadingShot \? '([^']*)' : '([^']*)'">/);
  assert.ok(box, "the box no longer sizes itself by whether there is a picture");
  const [, always, filled, empty] = box;
  assert.doesNotMatch(always, /\bmin-h-/, "a fixed height would win over both");
  assert.match(filled, /(^|\s)min-h-48\b/);
  // From `md` up it stands beside another card, which sets the row's height anyway.
  assert.match(empty, /(^|\s)min-h-16\b.*\bmd:min-h-48\b/);
});

// +15, +30 and +60 stand next to each other and Kill ends a program, so a miss costs something.
test("small buttons grow under a finger", READS_SOURCE, () => {
  const css = asset("app.css");
  const coarse = [...css.matchAll(/@media \(pointer:\s*coarse\)\{((?:[^{}]*\{[^{}]*\})*)\}/g)].map((m) => m[1]).join("");
  const size = coarse.match(/\.btn-xs,\.btn-sm,\.select-sm\{--size:([\d.]+)rem/);
  assert.ok(size && Number(size[1]) >= 2.25, `small buttons are ${size?.[1] ?? "not resized"} on a touch screen`);
  assert.match(coarse, /\.select-sm\{--font-size:1rem\}/, "an iPhone zooms in on smaller text than this");
  assert.match(coarse, /\.btn-xs:not\(\.join-item\)\{min-width:2\.75rem\}/, "wide enough to tell +15 from +30");
});

// An app's warning ends with a link to the child's page, and the request it leads to, approved, adds
// to the whole PC's day: the app still closes at its own limit. The panel where the parent decides
// says so, and points at the raise that does give one app more.
test("the requests panel says an approval adds time to the whole PC, not to one app", READS_SOURCE, () => {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const html = readFileSync(join(root, "assets", "index.html"), "utf8");
  const panel = html.slice(html.indexOf("More-time requests"), html.indexOf("Today's screen time"));
  assert.match(panel, /x-text="t\('approveAddsPcTime'\)"/, "the sentence sits in the requests panel");
  const app = loadApp();
  for (const [lang, raise] of [["en", "More today"], ["nl", "Meer vandaag"], ["tr", "Bugün daha fazla"]]) {
    app.lang = lang;
    const said = app.t("approveAddsPcTime");
    assert.ok(said.includes(raise), `${lang}: names the raise as its label reads: ${said}`);
  }
});

test("the raise buttons start enabled, and are held while a raise is on its way", async () => {
  assert.equal(loadApp().grantingAppExtra, false, "a fresh page can be pressed");
  let during;
  const app = loadApp({
    fetch: async () => {
      during = app.grantingAppExtra;
      return okWith({ ok: true });
    },
  });
  app.toast = () => {};
  app.loadToday = () => {};
  app.loadUsage = () => {};
  app.checkStillCloses = () => {};
  await app.grantAppExtra("app", "*roblox*", 15);
  assert.equal(during, true, "a second press cannot land while the first is in flight");
  assert.equal(app.grantingAppExtra, false);
});

test("a raise whose answer does not parse still reads as done", async () => {
  const { app, toasts, reloaded } = appAnswering({
    ok: true,
    status: 200,
    json: async () => {
      throw new SyntaxError("Unexpected end of JSON input");
    },
  });
  await app.grantAppExtra("group", "Games", 15);
  assert.deepEqual(toasts, [["Games: +15 min today", "success"]], "not a failure: the raise landed");
  assert.equal(reloaded.join(","), "today,usage");
});

test("each raise button names the limit it raises", () => {
  const app = loadApp();
  assert.equal(app.moreTodayLabel("group", "Games", 15), "Games: +15 min today");
  assert.equal(app.moreTodayLabel("app", "chrome.exe", 60), "Google Chrome: +60 min today");
});

test("a row raised today says by how much and until when; any other row says nothing", () => {
  const app = loadApp();
  assert.equal(app.appExtraLabel({ name: "*roblox*", extra_mins: 30 }), "+30 min today, until midnight");
  assert.equal(app.appExtraLabel({ name: "*roblox*" }), "", "a row with no raise");
  assert.equal(app.appExtraLabel({ name: "*roblox*", extra_mins: 0 }), "");
});

test("a limit is named as the Today card names it: an app by its friendly name, a group as given", () => {
  const app = loadApp();
  assert.equal(app.limitName("app", "chrome.exe"), "Google Chrome");
  assert.equal(app.limitName("group", "chrome.exe"), "chrome.exe", "a group's name is the parent's own");
  assert.equal(app.takeBackLabel("group", "Games"), "Take back today's extra time for Games");
});

// Recent access lists audit rows by their tag. The five the PC itself writes — the password gate,
// the recovery code, a reset, `unlock`, and the lock the service put back — carry no address, so
// the tag alone said nothing a parent could act on and the source column read "—" as if unknown.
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
  for (const lang of ["nl", "tr"]) {
    const app = withState({ lang });
    assert.notEqual(app.auditSource({ event: "lock_restored" }), "This PC", lang);
    assert.notEqual(app.auditLabel({ event: "protection_unlocked" }), "Service unlocked at the PC", lang);
  }
});

// ---------------------------------------------------------------------------
// What still closes after more time was given
// ---------------------------------------------------------------------------
//
// Reported by the owner: they gave more time, saw it saved, and the game closed seconds later. The
// time had arrived; a different limit, one they had not touched, closed the game, and the dashboard
// had said only "Granted". These pin which limits are named, when, and that every way of giving
// time asks.

/**
 * A signed-in app whose Today card holds these rows, with every reload answering `later` if given.
 * The wait before the check is skipped.
 */
function appWithLimits(per_app, groups = [], later = undefined) {
  const card = { enabled: true, per_app, groups };
  const app = loadApp({
    fetch: async (url) => {
      assert.equal(url, "/api/usage/today");
      if (later instanceof Error) throw later;
      return { ok: true, status: 200, json: async () => later ?? card };
    },
  });
  app.pause = async () => {};
  app.toast = () => {};
  app.authed = true;
  app.today = card;
  return app;
}
const limitRow = (name, used_mins, limit_mins, open) => ({ name, used_mins, limit_mins, ...(open && { open }) });
const named = (app) => app.stillCloses().map((c) => c.name).join(",");

test("a limit is named when it closes an open app before the given minutes are used", async () => {
  const app = appWithLimits(
    [
      limitRow("ends.exe", 40, 45, ["ends.exe"]), // 5 min left
      limitRow("almost.exe", 31, 45, ["almost.exe"]), // 14 left
      limitRow("lasts.exe", 30, 45, ["lasts.exe"]), // exactly the 15 given
      limitRow("notopen.exe", 40, 45), // 5 left, but nothing to close
      limitRow("spent.exe", 45, 45), // already closed, and stays so
      limitRow("over.exe", 50, 45),
    ],
    [limitRow("Games", 89, 90, ["ends.exe"]), limitRow("School", 10, 90, ["word.exe"])],
  );

  await app.checkStillCloses(15);

  assert.equal(named(app), "ends.exe,almost.exe,spent.exe,over.exe,Games");
});

test("nothing is named until more time is given", () => {
  assert.equal(appWithLimits([limitRow("a.exe", 45, 45)]).stillCloses().length, 0);
  assert.equal(loadApp().stillCloses().length, 0, "nor before the first figures arrive");
});

test("each limit is named in words, with the button that raises it by the same minutes", async () => {
  const app = appWithLimits(
    [
      limitRow("RobloxPlayerBeta.exe", 44, 45, ["RobloxPlayerBeta.exe"]),
      limitRow("*craft*", 40, 45, ["Minecraft.exe", "javaw.exe"]),
      limitRow("notepad.exe", 45, 45),
    ],
    [limitRow("Games", 85, 90, ["RobloxPlayerBeta.exe"]), limitRow("Video", 60, 60)],
  );

  await app.checkStillCloses(30);

  const said = app.stillCloses().map((c) => [c.kind, c.name, c.mins, c.text].join("|"));
  assert.equal(
    said.join("\n"),
    [
      "app|RobloxPlayerBeta.exe|30|Roblox still closes within 1 min. It has its own limit.",
      "app|*craft*|30|*craft* (Minecraft, Minecraft (Java)) still closes within 5 min. It has its own limit.",
      "app|notepad.exe|30|Notepad stays closed today. Its own limit is used up.",
      "group|Games|30|Games (Roblox) still closes within 5 min. It has its own limit.",
      "group|Video|30|Video stays closed today. Its own limit is used up.",
    ].join("\n"),
  );
});

test("the figures are read again before anything is named, after the PC has had time to look", async () => {
  // The row on screen is from before the raise. Judged by it, the app just given 15 more minutes
  // would be named as still closing.
  const before = [limitRow("game.exe", 44, 45, ["game.exe"])];
  const after = { enabled: true, per_app: [limitRow("game.exe", 44, 60, ["game.exe"])], groups: [] };
  const app = appWithLimits(before, [], after);
  const order = [];
  app.pause = async (ms) => order.push(ms);
  const load = app.loadToday.bind(app);
  app.loadToday = () => (order.push("read"), load());

  await app.checkStillCloses(15);

  assert.equal(order.join(","), "500,read");
  assert.equal(named(app), "");
});

test("the Today card's Refresh is held while the figures are read", async () => {
  let during;
  const app = loadApp({
    fetch: async () => {
      during = app.loadingToday;
      return okWith({ per_app: [], groups: [] });
    },
  });
  assert.equal(await app.loadToday(), true, "and it says that they arrived");
  assert.equal(during, true);
  assert.equal(app.loadingToday, false);
});

test("figures that could not be read again name nothing", async () => {
  const app = appWithLimits([limitRow("game.exe", 44, 45, ["game.exe"])], [], new TypeError("offline"));
  await app.checkStillCloses(15);
  assert.equal(named(app), "");
});

test("a named limit goes when it is raised, and one that qualifies later is not added", async () => {
  const app = appWithLimits([
    limitRow("game.exe", 44, 45, ["game.exe"]),
    limitRow("later.exe", 10, 20),
  ]);
  await app.checkStillCloses(15);
  assert.equal(named(app), "game.exe");

  // Raised, and an hour on another limited app is opened. Nobody has just given it time, so it is
  // not this message's to announce.
  app.today = {
    enabled: true,
    per_app: [limitRow("game.exe", 44, 60, ["game.exe"]), limitRow("later.exe", 10, 20, ["later.exe"])],
    groups: [],
  };
  assert.equal(named(app), "");
});

test("nothing is named while enforcing is paused, or once signed out", async () => {
  const app = appWithLimits([limitRow("game.exe", 44, 45, ["game.exe"])]);
  await app.checkStillCloses(15);
  assert.equal(named(app), "game.exe");
  app.authed = false;
  assert.equal(named(app), "", "a sign-in page must not say what the child has open");
  app.authed = true;
  app.today.enabled = false;
  assert.equal(named(app), "", "nothing closes while paused");
  app.today.enabled = true;
  app.resetSessionData();
  assert.equal(app.closing, null, "and the next session does not inherit the question");
});

test("every way of giving more time asks what still closes, for the minutes given", async () => {
  const each = [
    ["grantExtra", [30], {}, 30],
    ["extendCurfew", [60], {}, 60],
    ["grantAppExtra", ["app", "game.exe", 15], {}, 15],
    ["resolveTimeRequest", ["r1", "approve", 20], { minutes: 20 }, 20],
    ["saveRules", [], { gained_mins: 25 }, 25],
    // Sixty at most for a save: a limit switched off gains the whole day, and neither "closes
    // within 1440 min" nor a button for a day more is any use.
    ["saveRules", [], { gained_mins: 1440 }, 60],
  ];
  for (const [name, args, reply, mins] of each) {
    const asked = [];
    const { app } = appReturning(reply);
    app.checkStillCloses = (m) => asked.push(m);
    app.rulesSaveConfirmed = async () => true;
    await app[name](...args);
    assert.deepEqual(asked, [mins], name);
  }
});

test("nothing is asked when no time was given", async () => {
  const each = [
    ["resolveTimeRequest", ["r1", "deny"], { ok: true }, true],
    ["undoAppExtra", ["app", { name: "a.exe", used_mins: 1, limit_mins: 60, extra_mins: 15 }], { ok: true }, true],
    ["saveRules", [], { gained_mins: 0 }, true],
    ["saveRules", [], {}, true],
    ["grantExtra", [30], { error: "no" }, false],
    ["extendCurfew", [30], { error: "no" }, false],
    ["grantAppExtra", ["app", "a.exe", 30], { error: "no" }, false],
    ["resolveTimeRequest", ["r1", "approve", 30], { error: "no" }, false],
    ["saveRules", [], { error: "no" }, false],
  ];
  for (const [name, args, body, ok] of each) {
    const asked = [];
    const app = loadApp({
      fetch: async () => ({ ok, status: ok ? 200 : 400, json: async () => body }),
      confirm: () => true,
    });
    app.toast = () => {};
    app.checkStillCloses = (m) => asked.push(m);
    app.rulesSaveConfirmed = async () => true;
    await app[name](...args);
    assert.deepEqual(asked, [], `${name} ${JSON.stringify(body)}`);
  }
});

test("a save while a routine is running says the limits wait for it to end", async () => {
  // The routine's limits apply, so these are not in force yet and there is nothing to check.
  const { app, toasts } = appReturning({ ok: true, routine: "Homework", gained_mins: 30 });
  const asked = [];
  app.checkStillCloses = (m) => asked.push(m);
  app.rulesSaveConfirmed = async () => true;

  await app.saveRules();

  assert.deepEqual(toasts, [
    ["Rules saved", "success"],
    [
      "The routine “Homework” is running now, so these limits start when it ends. To give more time now, use “Add bonus time today”.",
      "warning",
    ],
  ]);
  assert.deepEqual(asked, []);
});

test("a save whose answer does not parse still reads as saved", async () => {
  const toasts = [];
  const app = loadApp({
    fetch: async () => ({ ok: true, status: 200, json: async () => { throw new SyntaxError("x"); } }),
  });
  app.toast = (msg, kind) => toasts.push([msg, kind]);
  app.rulesSaveConfirmed = async () => true;
  await app.saveRules();
  assert.deepEqual(toasts, [["Rules saved", "success"]]);
});

test("pause waits the time it is given", async () => {
  const waits = [];
  const app = loadApp({ setTimeout: (done, ms) => { waits.push(ms); done(); } });
  await app.pause(500);
  assert.deepEqual(waits, [500]);
});
