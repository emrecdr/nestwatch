//! "Request more time" queue: the child asks for extra minutes from a small unauthenticated
//! page on the LAN; the parent approves/denies in the dashboard.
//!
//! Storage is **event-sourced JSON-Lines** on top of [`crate::jsonl::JsonlLog`]: every state
//! change appends a line (`requested` / `approved` / `denied`), and [`TimeRequests::pending`]
//! folds by `id` to the latest status. This reuses the proven append-only store and, unlike an
//! in-memory queue, survives the auto-restarting service so a pending request isn't lost on a
//! reboot.
//!
//! **A request is for the day it was made on.** Approving one pays into today's budget and extra
//! minutes end at midnight, so an unanswered request has nothing left to ask for once its day is
//! over. Two layers hold that, and the first does not depend on the second: every reader here
//! ignores a request from another day, and [`run_cleanup`] deletes the rows of earlier ones, the
//! child's own words with them.

use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, FixedOffset};
use serde::Serialize;
use serde_json::json;

use crate::error::AppError;
use crate::jsonl::JsonlLog;

/// Largest single request we accept (a child can't ask for an absurd grant).
pub const MAX_REQUEST_MINUTES: u32 = 240;
/// Cap on outstanding requests, so a spammy child can't flood the parent's queue.
const MAX_PENDING: usize = 5;
/// Reason text is truncated to this many characters.
///
/// `pub` so `web.rs` can hold the child's box to it. Truncation rather than rejection is what
/// makes that guard worth having: a `maxlength` larger than this would cut his sentence off
/// mid-word with nothing said, which is the one failure mode a person cannot diagnose from the
/// screen.
pub const MAX_REASON_CHARS: usize = 200;

/// A pending request as surfaced to the parent UI (never leaks internal event history).
#[derive(Debug, Serialize)]
pub struct PendingRequest {
    pub id: String,
    pub ts: String,
    pub minutes: u32,
    pub reason: String,
}

/// The state of the child's newest request, as shown on their own page.
///
/// Deliberately thinner than [`PendingRequest`]: no id (the child has nothing to do with one) and
/// no timestamp or reason (they wrote it, and it is their own page). Just the two facts that answer
/// "what happened to what I asked for".
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct LatestRequest {
    /// `pending` · `approved` · `denied`.
    pub state: String,
    /// How many minutes were given once it is approved, and how many were asked for until then.
    pub minutes: u32,
}

/// The persisted request queue.
pub struct TimeRequests {
    log: JsonlLog,
    /// Monotonic component of the id, so ids are unique within a run.
    counter: AtomicU64,
    /// Serializes each read → decide → append (`submit`'s cap check, an answer's consume), the
    /// same gate [`crate::timecode::TimeCodes`] uses for the same reason.
    ///
    /// Without it both are check-then-append races. Measured: six concurrent approvals of one
    /// request all returned `Some` — so a parent double-tapping Approve on a phone granted the
    /// minutes twice — and twenty concurrent submits all landed against a cap of five.
    gate: Mutex<()>,
}

impl TimeRequests {
    pub fn new(path: PathBuf) -> Self {
        Self {
            log: JsonlLog::new(path),
            counter: AtomicU64::new(0),
            gate: Mutex::new(()),
        }
    }

    /// A no-op queue (tests): submit returns an id but nothing persists, so `pending` is empty.
    pub fn disabled() -> Self {
        Self {
            log: JsonlLog::disabled(),
            counter: AtomicU64::new(0),
            gate: Mutex::new(()),
        }
    }

    /// Lock the gate, recovering from poison rather than panicking (the critical sections can't
    /// panic, and the release build aborts on panic anyway).
    fn gate(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Append a new request. Returns its id, or `None` if the pending cap is reached (so the
    /// caller can tell the child it was not sent).
    pub fn submit(&self, minutes: u32, reason: &str, now: DateTime<FixedOffset>) -> Option<String> {
        // Held across the cap check and the append, so concurrent submits can't all observe the
        // queue as under the cap and all land.
        let _gate = self.gate();
        if self.pending(now).len() >= MAX_PENDING {
            return None;
        }
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let id = format!("{:x}-{:x}", chrono::Utc::now().timestamp_millis(), n);
        let reason: String = reason.trim().chars().take(MAX_REASON_CHARS).collect();
        self.log.record(
            "requested",
            json!({ "id": id, "minutes": minutes, "reason": reason }),
        );
        Some(id)
    }

    /// Today's still-pending requests, newest first. Folds the event log by `id`: since events come
    /// back newest-first, the first one seen for an id is its latest status.
    pub fn pending(&self, now: DateTime<FixedOffset>) -> Vec<PendingRequest> {
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for e in self.log.recent(usize::MAX) {
            let Some(id) = e.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            if !seen.insert(id.to_string()) {
                continue; // already have this id's latest status
            }
            if made_today(&e, now) {
                out.push(PendingRequest {
                    id: id.to_string(),
                    ts: e
                        .get("ts")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    minutes: minutes_in(&e).unwrap_or(0),
                    reason: e
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
        out
    }

    /// What became of the most recently submitted request — for the child's own page.
    ///
    /// [`Self::pending`] answers the parent's question ("what is waiting for me?") and deliberately
    /// drops anything already decided. That left the child with no answer at all: they pressed
    /// *Send request*, read "waiting for a parent to reply", and the page never said another word. A
    /// denial was indistinguishable from silence, and an approval showed up only as a number that
    /// changed by itself up to a minute later. The likely outcome is the child walking off to ask
    /// out loud — which is the exact interaction `/ask` exists to replace.
    ///
    /// Returns the *latest status* of the *newest submission*, which are two different lookups over
    /// one newest-first pass: the first `requested` event encountered is the newest submission
    /// (nothing submitted later can appear further down a newest-first list), and the first event
    /// carrying that id is its current status.
    ///
    /// `None` once the day is over, answered or not: yesterday's *no* says nothing about today.
    pub fn latest(&self, now: DateTime<FixedOffset>) -> Option<LatestRequest> {
        let events = self.log.recent(usize::MAX);
        let newest_submission = events
            .iter()
            .find(|e| made_today(e, now) && e.get("id").and_then(|v| v.as_str()).is_some())?;
        let id = newest_submission.get("id")?.as_str()?;
        let asked = minutes_in(newest_submission).unwrap_or(0);

        let status = events
            .iter()
            .find(|e| e.get("id").and_then(|v| v.as_str()) == Some(id))?;
        let (state, minutes) = match status.get("event").and_then(|v| v.as_str()) {
            // A row from before the amount was written down gave what was asked for.
            Some("approved") => ("approved", minutes_in(status).unwrap_or(asked)),
            Some("denied") => ("denied", asked),
            // Anything else is still waiting. Unknown event names resolve to "pending" rather than
            // to an outcome, because telling a child their request was refused when it was not is
            // the one wrong answer here.
            _ => ("pending", asked),
        };
        Some(LatestRequest {
            state: state.to_string(),
            minutes,
        })
    }

    /// Approve a pending request, giving `minutes`, or what was asked for when that is `None`.
    /// Returns how many to grant, or `None` if the id isn't currently pending — which a request from
    /// another day never is.
    pub fn approve(
        &self,
        id: &str,
        minutes: Option<u32>,
        now: DateTime<FixedOffset>,
    ) -> Option<u32> {
        // Held across find → append so one request resolves exactly once. Otherwise every
        // concurrent approval sees it as pending and the caller grants the minutes each time.
        let _gate = self.gate();
        let asked = self.waiting(id, now)?.minutes;
        let given = minutes.unwrap_or(asked);
        self.log
            .record("approved", json!({ "id": id, "minutes": given }));
        Some(given)
    }

    /// Deny a pending request. `false` if the id isn't currently pending.
    pub fn deny(&self, id: &str, now: DateTime<FixedOffset>) -> bool {
        let _gate = self.gate();
        let waiting = self.waiting(id, now).is_some();
        if waiting {
            self.log.record("denied", json!({ "id": id }));
        }
        waiting
    }

    /// The pending request with this id. Called with the gate held.
    fn waiting(&self, id: &str, now: DateTime<FixedOffset>) -> Option<PendingRequest> {
        self.pending(now).into_iter().find(|r| r.id == id)
    }

    /// Delete every row from before today, answered or not. Returns how many went.
    ///
    /// Rows dated *after* today stay. A PC whose clock starts years behind believes in a day long
    /// gone until it has been set, and must not delete what the child asked this afternoon.
    pub fn forget_before_today(&self, now: DateTime<FixedOffset>) -> std::io::Result<usize> {
        let _gate = self.gate();
        let today = now.date_naive();
        self.log
            .retain(|e| crate::jsonl::day_of(e, *now.offset()).is_some_and(|day| day >= today))
    }
}

/// The minutes a row carries, if it carries any.
fn minutes_in(event: &serde_json::Value) -> Option<u32> {
    event.get("minutes")?.as_u64()?.try_into().ok()
}

/// Whether `event` is a request made on the day `now` falls on.
fn made_today(event: &serde_json::Value, now: DateTime<FixedOffset>) -> bool {
    event.get("event").and_then(|v| v.as_str()) == Some("requested")
        && crate::jsonl::day_of(event, *now.offset()) == Some(now.date_naive())
}

/// How often [`run_cleanup`] looks whether the day has turned.
const CLEANUP_TICK: Duration = Duration::from_secs(60);

/// Delete earlier days' requests: once when the service starts, then once after each midnight.
///
/// Its own loop because the two that already watch the day are the enforcers, and neither has any
/// other reason to know this queue exists. Between midnights a tick is one comparison. A day counts
/// as done only once the delete has succeeded, so a file that could not be written is tried again a
/// minute later; meanwhile the readers above already ignore what is in it.
pub async fn run_cleanup(state: crate::state::AppState) {
    let mut ticker = tokio::time::interval(CLEANUP_TICK);
    // See the note in `rules`: without this a resume from sleep replays every missed tick.
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut done = None;
    loop {
        ticker.tick().await;
        let now = crate::clock::now();
        let today = Some(now.date_naive());
        if done == today {
            continue;
        }
        let requests = state.time_requests.clone();
        match tokio::task::spawn_blocking(move || requests.forget_before_today(now)).await {
            Ok(Ok(dropped)) => {
                done = today;
                if dropped > 0 {
                    // An open dashboard may still be showing one of them.
                    crate::api::notify(&state, "requests");
                }
            }
            Ok(Err(e)) => tracing::warn!(error = %e, "could not delete old time requests"),
            Err(e) => tracing::warn!(error = %e, "deleting old time requests panicked"),
        }
    }
}

/// A per-IP submission throttle that counts **every** call (unlike [`crate::auth::LoginLimiter`],
/// which only counts failures) — so a child can't spam the request endpoint.
pub struct SubmitLimiter {
    inner: Mutex<std::collections::HashMap<IpAddr, Vec<Instant>>>,
    max_per_window: usize,
    window: Duration,
}

impl SubmitLimiter {
    pub fn new(max_per_window: usize, window: Duration) -> Self {
        Self {
            inner: Mutex::new(std::collections::HashMap::new()),
            max_per_window,
            window,
        }
    }

    /// Record a call from `ip` and return `Err(TooManyAttempts)` if it exceeds the window quota.
    /// `now` is injected (callers pass `Instant::now()`) so the window logic is unit-testable.
    ///
    /// Counted against [`crate::security::throttle_key`], so every loopback address is the one PC
    /// it is — applied here, once, for all three child endpoints that hold one of these.
    pub fn count_and_check(&self, ip: IpAddr, now: Instant) -> Result<(), AppError> {
        let ip = crate::security::throttle_key(ip);
        let mut map = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        // Drop timestamps outside the window, everywhere, so the map stays bounded.
        map.retain(|_, times| {
            times.retain(|t| now.duration_since(*t) < self.window);
            !times.is_empty()
        });
        let times = map.entry(ip).or_default();
        if times.len() >= self.max_per_window {
            return Err(AppError::TooManyAttempts);
        }
        times.push(now);
        Ok(())
    }
}

impl Default for SubmitLimiter {
    fn default() -> Self {
        // 5 requests per minute per IP.
        Self::new(5, Duration::from_secs(60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::now;

    fn scratch(tag: &str) -> (TimeRequests, crate::testutil::ScratchDir) {
        let dir = crate::testutil::ScratchDir::new(&format!("timereq-{tag}"));
        (TimeRequests::new(dir.join("time_requests.jsonl")), dir)
    }

    /// A moment on the wall clock of a home one hour ahead of UTC, as `clock::now` gives it.
    fn at(local: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(&format!("{local}+01:00")).unwrap()
    }

    /// A queue whose file already holds these rows: `(utc, event, id, reason)`.
    fn holding(
        tag: &str,
        rows: &[(&str, &str, &str, &str)],
    ) -> (TimeRequests, PathBuf, crate::testutil::ScratchDir) {
        let dir = crate::testutil::ScratchDir::new(&format!("timereq-{tag}"));
        let path = dir.join("time_requests.jsonl");
        let lines: String = rows
            .iter()
            .map(|(ts, event, id, reason)| {
                let row = json!({
                    "ts": ts, "event": event, "id": id, "minutes": 30, "reason": reason,
                });
                format!("{row}\n")
            })
            .collect();
        std::fs::write(&path, lines).unwrap();
        (TimeRequests::new(path.clone()), path, dir)
    }

    fn ids(requests: &[PendingRequest]) -> Vec<&str> {
        requests.iter().map(|r| r.id.as_str()).collect()
    }

    /// A request waits until the end of the day it was made on, by the home's clock and not UTC's:
    /// both rows below are the 24th in UTC, and the second is already Christmas Day at home.
    #[test]
    fn a_request_waits_until_midnight_at_home_and_no_longer() {
        let (q, _path, _dir) = holding(
            "midnight",
            &[
                ("2026-12-24T22:59:59.999Z", "requested", "late", ""),
                ("2026-12-24T23:00:00.000Z", "requested", "early", ""),
            ],
        );
        assert_eq!(ids(&q.pending(at("2026-12-24T23:59:59"))), ["late"]);
        assert_eq!(ids(&q.pending(at("2026-12-25T00:00:00"))), ["early"]);
        assert_eq!(ids(&q.pending(at("2026-12-25T23:59:59"))), ["early"]);
        assert!(q.pending(at("2026-12-26T00:00:00")).is_empty());
    }

    /// Approving pays into *today*, so a request from another day must not be there to approve.
    #[test]
    fn yesterdays_request_cannot_be_answered_today() {
        let (q, _path, _dir) = holding(
            "answer-late",
            &[("2026-12-24T18:00:00.000Z", "requested", "old", "")],
        );
        let today = at("2026-12-25T10:00:00");
        assert_eq!(q.approve("old", None, today), None, "no minutes to pay");
        assert!(!q.deny("old", today));
        assert!(
            q.approve("old", None, at("2026-12-24T20:00:00")).is_some(),
            "on its own day it is an ordinary request"
        );
    }

    /// Unanswered requests used to fill the queue for good, and every later one was dropped.
    #[test]
    fn yesterdays_requests_do_not_take_up_todays_places() {
        let rows: Vec<_> = ["a", "b", "c", "d", "e"]
            .map(|id| ("2025-12-24T18:00:00.000Z", "requested", id, ""))
            .to_vec();
        assert_eq!(rows.len(), MAX_PENDING, "the queue starts full of old ones");
        let (q, _path, _dir) = holding("full-of-old", &rows);
        let id = q.submit(20, "today", now()).expect("room for today's");
        assert_eq!(ids(&q.pending(now())), [id.as_str()]);
    }

    /// The child's page answers for today. Yesterday's no is not an answer to anything any more.
    #[test]
    fn the_childs_page_forgets_yesterdays_answer() {
        let (q, _path, _dir) = holding(
            "old-answer",
            &[
                ("2026-12-24T18:00:00.000Z", "requested", "old", ""),
                ("2026-12-24T18:05:00.000Z", "denied", "old", ""),
            ],
        );
        assert_eq!(
            q.latest(at("2026-12-24T23:00:00")).map(|r| r.state),
            Some("denied".into())
        );
        assert_eq!(q.latest(at("2026-12-25T00:00:00")), None);
    }

    /// Deleted, not only hidden: the words a child typed do not stay on the disk, in the live file
    /// or in the copy rotation kept.
    #[test]
    fn earlier_days_are_deleted_with_what_the_child_wrote() {
        let (q, path, _dir) = holding(
            "forget",
            &[
                ("2025-12-24T18:00:00.000Z", "requested", "old", "a year ago"),
                ("2025-12-24T18:05:00.000Z", "denied", "old", ""),
                (
                    "2026-12-25T09:00:00.000Z",
                    "requested",
                    "new",
                    "this morning",
                ),
            ],
        );
        let rotated = path.with_extension("jsonl.1");
        std::fs::write(&rotated, "{\"reason\":\"older still\"}\n").unwrap();

        let dropped = q.forget_before_today(at("2026-12-25T12:00:00")).unwrap();

        assert_eq!(dropped, 2);
        let left = std::fs::read_to_string(&path).unwrap();
        assert!(!left.contains("a year ago"), "{left}");
        assert!(left.contains("this morning"), "{left}");
        assert!(!rotated.exists(), "the rotated copy holds only older rows");
        assert_eq!(ids(&q.pending(at("2026-12-25T12:00:00"))), ["new"]);
        assert_eq!(
            q.forget_before_today(at("2026-12-25T12:01:00")).unwrap(),
            0,
            "nothing left to delete"
        );
    }

    /// A PC that starts with its clock years behind must not delete what was asked today: only rows
    /// from *before* the day it believes in go.
    #[test]
    fn a_clock_running_behind_deletes_nothing() {
        let (q, path, _dir) = holding(
            "clock-behind",
            &[("2026-12-25T09:00:00.000Z", "requested", "new", "today")],
        );
        assert_eq!(q.forget_before_today(at("2020-01-01T00:05:00")).unwrap(), 0);
        assert!(std::fs::read_to_string(&path).unwrap().contains("today"));
        assert_eq!(ids(&q.pending(at("2026-12-25T10:00:00"))), ["new"]);
    }

    /// Regression: a parent double-tapping Approve must grant the minutes once.
    ///
    /// Before the gate this failed every round — all six concurrent approvals returned `Some`,
    /// and `api::approve_time_request` adds the minutes for each. Repeated rounds because the
    /// race is timing-dependent.
    #[test]
    fn concurrent_approvals_resolve_a_request_only_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (q, _dir) = scratch("approve");
        let q = Arc::new(q);
        for round in 0..30 {
            let id = q.submit(30, "homework", now()).unwrap();
            let wins = Arc::new(AtomicUsize::new(0));
            let start = Arc::new(std::sync::Barrier::new(6));
            std::thread::scope(|s| {
                for _ in 0..6 {
                    let (q, id) = (q.clone(), id.clone());
                    let (w, b) = (wins.clone(), start.clone());
                    s.spawn(move || {
                        b.wait(); // maximize overlap
                        if q.approve(&id, None, now()).is_some() {
                            w.fetch_add(1, Ordering::SeqCst);
                        }
                    });
                }
            });
            assert_eq!(
                wins.load(Ordering::SeqCst),
                1,
                "round {round}: one request granted minutes more than once"
            );
        }
    }

    /// Regression: the pending cap must hold under concurrent submits (it admitted 20 of 20).
    #[test]
    fn concurrent_submits_respect_the_pending_cap() {
        use std::sync::Arc;

        let (q, _dir) = scratch("cap");
        let q = Arc::new(q);
        let start = Arc::new(std::sync::Barrier::new(20));
        std::thread::scope(|s| {
            for _ in 0..20 {
                let (q, b) = (q.clone(), start.clone());
                s.spawn(move || {
                    b.wait();
                    let _ = q.submit(10, "x", now());
                });
            }
        });
        assert_eq!(q.pending(now()).len(), MAX_PENDING, "pending cap bypassed");
    }

    #[test]
    fn submit_pending_resolve_roundtrip() {
        let dir = crate::testutil::ScratchDir::new("timereq-roundtrip");
        let q = TimeRequests::new(dir.join("time_requests.jsonl"));

        let id = q.submit(30, "homework done", now()).unwrap();
        let pending = q.pending(now());
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].minutes, 30);
        assert_eq!(pending[0].id, id);

        assert_eq!(q.approve(&id, None, now()), Some(30), "what was asked for");
        assert!(
            q.pending(now()).is_empty(),
            "approved request no longer pending"
        );

        assert_eq!(q.approve(&id, None, now()), None, "already resolved");
        assert!(!q.deny(&id, now()), "nor can it be taken back");
    }

    /// The child's page answers "what happened to what I asked for", so every state it can show
    /// is pinned — including the one that used to be unreachable from that page at all.
    #[test]
    fn latest_reports_each_outcome_to_the_child() {
        let (q, _dir) = scratch("latest-outcomes");
        assert_eq!(q.latest(now()), None, "nothing asked for yet");

        let id = q.submit(20, "homework done", now()).expect("submit");
        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "pending".into(),
                minutes: 20
            })
        );

        assert!(q.deny(&id, now()));
        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "denied".into(),
                minutes: 20
            }),
            "a denial must be visible; before this it reached the child through no channel at all"
        );

        let id2 = q.submit(15, "", now()).expect("submit again");
        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "pending".into(),
                minutes: 15
            }),
            "a new request supersedes the old outcome"
        );

        q.approve(&id2, None, now()).expect("approve");
        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "approved".into(),
                minutes: 15
            })
        );
    }

    /// The amount is the parent's to choose, and the child is told what was given rather than what was
    /// asked: the page would otherwise promise minutes that never came.
    #[test]
    fn a_parent_can_give_another_amount_than_was_asked_for() {
        let (q, _dir) = scratch("other-amount");
        for given in [15, 45] {
            let id = q.submit(30, "homework done", now()).expect("submit");
            assert_eq!(q.approve(&id, Some(given), now()), Some(given));
            assert_eq!(
                q.latest(now()),
                Some(LatestRequest {
                    state: "approved".into(),
                    minutes: given
                })
            );
        }
    }

    /// An approval written before the amount was part of the row gave what was asked for, and the
    /// child's page has to go on saying so for the rest of that day.
    #[test]
    fn an_approval_without_an_amount_gave_what_was_asked_for() {
        let (q, _dir) = scratch("no-amount");
        let id = q.submit(30, "", now()).expect("submit");
        q.log.record("approved", json!({ "id": id }));
        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "approved".into(),
                minutes: 30
            })
        );
    }

    /// `latest` reports the newest *submission*, not the newest *event*. Deciding an older request
    /// after a newer one arrived must not make the page describe the older one.
    #[test]
    fn latest_follows_the_newest_submission_not_the_newest_decision() {
        let (q, _dir) = scratch("latest-ordering");
        let older = q.submit(10, "first", now()).expect("submit");
        let _newer = q.submit(45, "second", now()).expect("submit");

        q.approve(&older, None, now())
            .expect("approve the older one");

        assert_eq!(
            q.latest(now()),
            Some(LatestRequest {
                state: "pending".into(),
                minutes: 45
            }),
            "the child is still waiting on their newest request, whatever happened to the older"
        );
    }

    #[test]
    fn pending_cap_is_enforced() {
        let dir = crate::testutil::ScratchDir::new("timereq-cap-enforced");
        let q = TimeRequests::new(dir.join("time_requests.jsonl"));
        for _ in 0..MAX_PENDING {
            assert!(q.submit(10, "", now()).is_some());
        }
        assert!(q.submit(10, "", now()).is_none(), "over the pending cap");
    }

    #[test]
    fn disabled_submit_is_noop() {
        let q = TimeRequests::disabled();
        assert!(q.submit(10, "x", now()).is_some(), "returns an id");
        assert!(q.pending(now()).is_empty(), "but nothing persisted");
    }

    #[test]
    fn submit_limiter_trips_after_quota() {
        let ip: IpAddr = "192.168.1.5".parse().unwrap();
        let now = Instant::now();
        let lim = SubmitLimiter::new(2, Duration::from_secs(60));
        assert!(lim.count_and_check(ip, now).is_ok());
        assert!(lim.count_and_check(ip, now).is_ok());
        assert!(
            lim.count_and_check(ip, now).is_err(),
            "3rd exceeds the quota of 2"
        );
        // A different IP is unaffected.
        let other: IpAddr = "192.168.1.6".parse().unwrap();
        assert!(lim.count_and_check(other, now).is_ok());
    }

    #[test]
    fn submit_limiter_window_expires() {
        let ip: IpAddr = "192.168.1.5".parse().unwrap();
        let base = Instant::now();
        let window = Duration::from_secs(60);
        let lim = SubmitLimiter::new(2, window);
        // Fill the quota at t=0.
        assert!(lim.count_and_check(ip, base).is_ok());
        assert!(lim.count_and_check(ip, base).is_ok());
        assert!(lim.count_and_check(ip, base).is_err());
        // Still inside the window a moment later → still blocked.
        assert!(
            lim.count_and_check(ip, base + Duration::from_secs(59))
                .is_err()
        );
        // Past the window the old timestamps age out → allowed again.
        assert!(
            lim.count_and_check(ip, base + window + Duration::from_secs(1))
                .is_ok()
        );
    }

    /// A request exactly one window old no longer counts against the quota. Every test above asks
    /// within a single instant (`O109`), so a window that held on to its own edge passed.
    #[test]
    fn a_request_a_full_window_old_no_longer_counts() {
        let ip: IpAddr = "192.168.1.5".parse().unwrap();
        let start = Instant::now();
        let lim = SubmitLimiter::new(1, Duration::from_secs(60));
        assert!(lim.count_and_check(ip, start).is_ok());
        assert!(
            lim.count_and_check(ip, start + Duration::from_secs(59))
                .is_err(),
            "inside the minute"
        );
        assert!(
            lim.count_and_check(ip, start + Duration::from_secs(60))
                .is_ok(),
            "a minute on, the first request has aged out"
        );
    }
}
