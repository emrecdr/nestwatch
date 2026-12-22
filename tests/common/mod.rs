//! Shared test plumbing for the integration-test binaries. Included via `mod common;`.
//!
//! Each binary uses only a subset, so `dead_code` is allowed module-wide.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;

use nestwatch::audit::AuditLog;
use nestwatch::auth::hash_password;
use nestwatch::config::Config;
use nestwatch::control::FakeControl;
use nestwatch::screentime::ScreentimeLog;
use nestwatch::server::build_router;
use nestwatch::sessionstore::FileSessionStore;
use nestwatch::state::AppState;
use nestwatch::timecode::TimeCodes;
use nestwatch::timereq::TimeRequests;
use nestwatch::usage::UsageLog;

pub const PASSWORD: &str = "test-password";

/// A curfew whose window opens `mins` minutes from the trusted clock's now and lasts an hour.
///
/// Bedtime is moved rather than the clock: a test writes one of these and wakes the loop, the way
/// a parent's edit does. Negative `mins` gives a window already open.
pub fn bedtime_in(mins: i64) -> nestwatch::curfew::Curfew {
    clear_of_the_minute();
    let start = nestwatch::clock::now() + chrono::Duration::minutes(mins);
    let hm = |t: chrono::DateTime<chrono::FixedOffset>| t.format("%H:%M").to_string();
    nestwatch::curfew::Curfew {
        enabled: true,
        start: hm(start),
        end: hm(start + chrono::Duration::hours(1)),
        ..Default::default()
    }
}

/// A default [`Config`] carrying the test password.
pub fn test_config() -> Config {
    Config {
        port: 8443,
        password_hash: hash_password(PASSWORD).unwrap(),
        ..Default::default()
    }
}

/// [`AppState`] from `config` with every on-disk log disabled. (`config.save()` still writes to
/// the data dir, so persistence tests redirect it via `NESTWATCH_DATA_DIR` before calling.)
pub fn state_with(config: Config) -> AppState {
    let mut state = AppState::new(Arc::new(FakeControl::new()), config);
    state.audit = Arc::new(AuditLog::disabled());
    state.usage = Arc::new(UsageLog::disabled());
    state.time_requests = Arc::new(TimeRequests::disabled());
    state.time_codes = Arc::new(TimeCodes::disabled());
    state.screentime = Arc::new(ScreentimeLog::disabled());
    // In-memory sessions, so the suite never writes sessions.json into a real data dir.
    state.sessions = FileSessionStore::ephemeral();
    state
}

/// Disabled-log state carrying the test password (no data dir needed).
pub fn test_state() -> AppState {
    state_with(test_config())
}

/// Wrap a state in the router with a mock loopback peer, so the LAN-scope gate admits the
/// `oneshot` requests (which carry no real socket).
pub fn app_with(state: AppState) -> Router {
    build_router(state).layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))))
}

/// The common case: a router over a fresh disabled-log state.
pub fn test_app() -> Router {
    app_with(test_state())
}

/// A temporary directory that removes itself however the test ends.
///
/// Manual cleanup on the last line of a test body only runs when the test *reaches* that line. An
/// assertion failure is a panic, so the run that most wants its scratch data kept is also the only
/// one that leaks it, and the next run starts against a directory it believes it created fresh.
///
/// This was the argument already written above `AuditFileApp`, which grew a `Drop` for exactly
/// this reason — but the reasoning stayed welded to the audit log, so the same hand-rolled
/// `temp_dir().join(...)` / `remove_dir_all` / `create_dir_all` dance was written out again for
/// the screen-time log, the time-request log and the time-code queue, each ending in the manual
/// cleanup line the guard exists to make unnecessary. The directory is the thing that needs the
/// guard; which log happens to be written inside it is not part of the problem.
///
/// **Bind it to a name, never to `_`.** `let _ = ScratchDir::new(..)` drops the value immediately
/// and deletes the directory before the test uses it; `let _dir = ..` keeps it to end of scope,
/// which is the whole point.
pub struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    /// `tag` separates tests running concurrently inside one binary; the process id already
    /// separates the binaries from each other.
    pub fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("nw-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    /// A path inside the directory. The file need not exist.
    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// The directory itself, for tests that hand the whole path to something else -- the four
    /// that point `NESTWATCH_DATA_DIR` here rather than writing a named file inside it.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// A router whose audit log writes to a real file, with the path to read it back.
///
/// Every other helper here disables the on-disk logs; a handful of tests need the opposite,
/// because the property under test is what actually lands in `audit.jsonl`.
pub struct AuditFileApp {
    pub app: Router,
    /// The `audit.jsonl` this router appends to.
    pub path: PathBuf,
    /// Held, not read: this is what deletes the directory when the test ends.
    _dir: ScratchDir,
}

/// `tag` names the scratch directory; see [`ScratchDir::new`] for how tests are kept apart.
pub fn app_with_audit_file(tag: &str) -> AuditFileApp {
    let dir = ScratchDir::new(tag);
    let path = dir.join("audit.jsonl");

    let mut state = test_state();
    state.audit = Arc::new(AuditLog::new(path.clone()));
    AuditFileApp {
        app: app_with(state),
        path,
        _dir: dir,
    }
}

/// `GET uri`, optionally carrying a session cookie.
pub async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> axum::response::Response {
    let mut b = Request::builder().uri(uri);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    app.clone()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

/// `POST uri` with a JSON body, optionally carrying a session cookie.
pub async fn post_json(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
    body: Value,
) -> axum::response::Response {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    app.clone()
        .oneshot(b.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap()
}

/// Send one request and read both halves of the answer: status *and* decoded body.
///
/// `get`/`post_json` hand back the `Response` because most callers want only the status. The
/// tests that assert on a *payload* all then repeat the same four lines, and two binaries had
/// grown a private copy under two different names. Method-dispatched here rather than at each
/// call site so a section reads as the sequence of requests it is.
pub async fn send_json(
    app: &Router,
    cookie: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let res = if method == "GET" {
        get(app, uri, Some(cookie)).await
    } else {
        post_json(app, uri, Some(cookie), body).await
    };
    let status = res.status();
    (status, body_json(res).await)
}

/// Pair against a freshly minted token of `scope`, returning the session cookie it produced.
///
/// Through the real `pairing::mint`, so the scope has to survive disk to mean anything: a test
/// that constructed a session directly would prove nothing about the file the installer writes.
///
/// Here rather than per-binary because three test files had grown their own copy. The separate
/// binaries are deliberate — each needs the process-wide `NESTWATCH_DATA_DIR` override — but that
/// argues for separate *binaries*, not for separate copies of a function they all already import
/// this module into.
pub async fn pair_with(
    app: &Router,
    scope: nestwatch::pairing::Scope,
    user_agent: Option<&str>,
) -> Option<String> {
    let token = nestwatch::pairing::mint(&nestwatch::config::data_paths().pairing, scope)
        .expect("minting a pairing token");
    redeem_token(app, &token, user_agent).await
}

/// Redeem `token` the way a phone does, returning the session cookie it produced.
///
/// Split out of [`pair_with`] rather than living inside it, because a token does not always come
/// from a local `mint`. `provider_pairing.rs` redeems one that arrived over HTTP from
/// `POST /api/providers/{name}/pair` — so it cannot call `pair_with`, and had grown its own copy
/// of exactly these five lines. That made it the *fourth* copy of a header dance `pair_with`'s own
/// doc says it was consolidated to end, which is a good sign the seam was in the wrong place
/// rather than that anyone was careless.
///
/// `None` when no cookie came back, which is what a refused redemption looks like — callers assert
/// on that rather than on a status, because the cookie is the thing that decides whether the
/// caller is signed in.
pub async fn redeem_token(app: &Router, token: &str, user_agent: Option<&str>) -> Option<String> {
    use axum::http::{Request, header};
    use tower::ServiceExt;
    let mut req = Request::builder().uri(format!("/p/{token}"));
    if let Some(agent) = user_agent {
        req = req.header(header::USER_AGENT, agent);
    }
    let res = app
        .clone()
        .oneshot(req.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    res.headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|c| c.split(';').next())
        .map(str::to_owned)
}

/// Install or reconfigure an integration, returning the status.
///
/// Since `O92` a pairing scoped to an integration is only a usable credential while that
/// integration is installed and enabled, so this is fixture setup for any test that pairs one —
/// not merely a convenience.
pub async fn configure_provider(
    app: &Router,
    cookie: &str,
    name: &str,
    enabled: bool,
    minutes: u32,
) -> axum::http::StatusCode {
    post_json(
        app,
        &format!("/api/providers/{name}"),
        Some(cookie),
        serde_json::json!({ "enabled": enabled, "minutes": minutes }),
    )
    .await
    .status()
}

/// `POST /login`, returning the session cookie (`name=value`) on success, `None` otherwise.
pub async fn login(app: &Router, password: &str) -> Option<String> {
    let res = post_json(app, "/login", None, json!({ "password": password })).await;
    if res.status() != StatusCode::OK {
        return None;
    }
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)?
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    Some(cookie)
}

/// Deserialize a response body as JSON.
pub async fn body_json(res: axum::response::Response) -> Value {
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

// ---------------------------------------------------------------------------
// Driving the enforcement loops
// ---------------------------------------------------------------------------
//
// Three binaries spawn a real enforcer against a `FakeControl` and wait for it to do something:
// `enforcer_loop` (what a tick writes to the tally), `enforcer_shutdown` (the bytes the child sees
// when screen time runs out) and `curfew_enforcer` (the same at bedtime). They had a copy each of
// the three pieces below, comments included — which is how `idle_waker`'s reasoning came to be
// written out three times in three slightly different wordings, none of them the obvious place to
// look.

/// Longest we wait for a tick's observable before calling it absent.
///
/// Generously above the milliseconds a first tick actually takes — a slow CI box must not turn
/// these red.
pub const SETTLE: std::time::Duration = std::time::Duration::from_secs(5);

/// Poll `cond` until it holds or [`SETTLE`] elapses.
///
/// Condition-based rather than a fixed sleep, so a pass is a real signal and not a guess about how
/// fast the machine is — and a failure costs `SETTLE` only when the thing genuinely never happens.
pub async fn wait_for(mut cond: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + SETTLE;
    while std::time::Instant::now() < deadline {
        if cond() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    false
}

/// A wake channel nothing ever sends on, so the loop under test drives its **timer** path.
///
/// **The sender is leaked, and that is the whole point of having this as a function.** Dropping it
/// makes `changed()` return `Err` immediately and forever, which is a different arm of
/// `heartbeat::tick` — the spin-guard arm that `a_dropped_waker_falls_back_to_the_timer_rather_than_spinning`
/// covers deliberately. A test that means "no wake ever arrives" and accidentally writes "the
/// waker is gone" is still green while measuring the wrong path, and nothing about the shape of
/// the code says so. Written out inline three times, that is three chances to tidy the leak away
/// as if it were an oversight.
///
/// **The obvious alternative — return the sender and let the test hold it — was considered and
/// rejected.** It trades one leaked `watch::Sender` per test process, freed at exit, for a binding
/// the caller must get right: `let _tx = ..` keeps it alive, `let _ = ..` drops it immediately and
/// silently puts the loop back on the `Err` arm. That is the same footgun [`ScratchDir`] above
/// carries a paragraph of warning about, because it already caught someone here. One leak that
/// cannot be misused beats a second guard that can.
pub fn idle_waker() -> nestwatch::heartbeat::Wake {
    let (tx, rx) = tokio::sync::watch::channel(0);
    Box::leak(Box::new(tx));
    rx
}

/// How much of the local day a test that reads `today()` once needs left when it starts. The
/// longest of them runs about 17 s on a Windows runner; two minutes is seven times that.
pub const DAY_LEFT_NEEDED: std::time::Duration = std::time::Duration::from_secs(120);

/// How long to wait at `now` until at least `needed` of the local day is left, or `None` when it
/// already is. The wait ends one second past midnight, so the new day has begun when it is over.
pub fn wait_for_room(
    now: chrono::DateTime<chrono::FixedOffset>,
    needed: std::time::Duration,
) -> Option<std::time::Duration> {
    let midnight = now
        .date_naive()
        .succ_opt()?
        .and_time(chrono::NaiveTime::MIN);
    let left = (midnight - now.naive_local()).to_std().ok()?;
    (left < needed).then(|| left + std::time::Duration::from_secs(1))
}

/// Wait out the end of the local day when less than [`DAY_LEFT_NEEDED`] of it is left.
///
/// A test that reads `today()` once and then drives code that reads it again per request fails
/// when it straddles midnight: the server has moved on to a day the test never seeded. One did, on
/// a Windows runner at 00:00:00 UTC (`earned_grants_latch_replay_and_validate`, 2026-10-19). Call
/// this first, before the test reads the date.
pub fn clear_of_midnight() {
    clear_of_midnight_by(DAY_LEFT_NEEDED);
}

/// [`clear_of_midnight`] for a test that needs more of the day than [`DAY_LEFT_NEEDED`]: one that
/// schedules something minutes ahead and relies on it still falling today.
///
/// `a_routine_that_will_start_below_todays_use_is_counted_down_to` sets a routine 16 minutes out,
/// and failed on three pull requests between 23:55 and 23:58 UTC (2026-11-22): the routine's start
/// had passed midnight, so the enforcer rightly said nothing about a limit that only begins after
/// the day's use resets. Two minutes of room did not cover a 16-minute lead.
pub fn clear_of_midnight_by(needed: std::time::Duration) {
    while let Some(wait) = wait_for_room(nestwatch::clock::now(), needed) {
        std::thread::sleep(wait);
    }
}

/// Wait out the last seconds of a clock minute.
///
/// A window's start is written to the minute, so one set as this minute ends and read as the next
/// begins is a minute nearer than the test asked for. A warning says the minutes there are, so the
/// test would expect one number and hear another.
pub fn clear_of_the_minute() {
    let second = chrono::Timelike::second(&nestwatch::clock::now());
    if second >= 58 {
        std::thread::sleep(std::time::Duration::from_secs((60 - second).into()));
    }
}

/// Write the day's screen-time tally that the enforcer and the probe's settling period read.
///
/// Serialized from a real [`nestwatch::rules::Usage`] rather than hand-written JSON, because
/// `load_or_default` swallows a parse error and hands back a **zeroed** tally. A field gaining a
/// `serde` attribute would therefore turn a hand-written fixture into "no time used" silently —
/// which is the *refused* side of most assertions that read it, so the test would keep passing
/// while proving nothing.
///
/// Here rather than in each binary because this was a copy each in `probe_runner`,
/// `enforcer_shutdown` and `curfew_extend`, the hazard above explained in three wordings, and
/// nothing keeping the three in step.
pub fn seed_tally(day: chrono::NaiveDate, total_secs: u64) {
    seed_usage(&nestwatch::rules::Usage {
        day: Some(day),
        total_secs,
        ..Default::default()
    });
}

/// [`seed_tally`] for a test that needs more of the day than its total — a group's pool, say.
pub fn seed_usage(usage: &nestwatch::rules::Usage) {
    std::fs::write(
        nestwatch::config::data_paths().dir.join("usage_state.json"),
        serde_json::to_string(usage).expect("usage serializes"),
    )
    .expect("seeding the tally");
}

/// `FakeControl::new`'s fixed process list, by ID, for tests that script whose processes are whose.
pub const FAKE_CHROME: u32 = 1002;
pub const FAKE_MINECRAFT: u32 = 1003;
pub const FAKE_DISCORD: u32 = 1004;
pub const FAKE_NOTEPAD: u32 = 1005;

/// Configure `exe` as a check program on the Integrations card: a provider with a probe. It runs
/// as the child, and no app-group word may close it.
pub fn with_check_program(cfg: &mut Config, exe: &str) {
    cfg.providers.insert(
        "homework".into(),
        serde_json::from_value(json!({
            "enabled": true,
            "minutes": 10,
            "probe": { "exe": exe, "every_mins": 15 },
        }))
        .expect("a provider with a probe"),
    );
}

// ---------------------------------------------------------------------------
// Reading the crate's own source
// ---------------------------------------------------------------------------
//
// Three test binaries scan this repository's sources to defend a property — no program launched by
// bare name, no unauthenticated route outside a known list, no child-facing string written in
// place of a translation. All three had opened the tree themselves, with byte-identical recursion
// and two slightly different wrappers around it (`O80`).

/// Every `.rs` file under `dir`, recursively, appended to `out`.
pub fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        std::fs::read_dir(dir).unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Every `.rs` file under each of `dirs` (relative to the crate root), paired with its contents.
///
/// **Panics when a directory yields nothing**, deliberately. A scan whose input silently became
/// empty is the failure mode every guard in this repo has had at least once: it keeps reporting
/// success while reading nothing at all, and no assertion downstream can tell the difference.
pub fn crate_sources(dirs: &[&str]) -> Vec<(PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for d in dirs {
        let dir = root.join(d);
        let before = files.len();
        rust_files(&dir, &mut files);
        assert!(
            files.len() > before,
            "no .rs files under {} — this scan would pass forever while reading nothing",
            dir.display()
        );
    }
    files
        .into_iter()
        .map(|p| {
            let text = std::fs::read_to_string(&p)
                .unwrap_or_else(|e| panic!("reading {}: {e}", p.display()));
            (p, text)
        })
        .collect()
}
