//! The `/api/*` handlers. Each one offloads its blocking OS call to a `spawn_blocking`
//! worker so the async runtime stays responsive, then maps the result into a response.
//! All routes here sit behind the `require_auth` middleware.

use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::HeaderName;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use tower_sessions::Session;

use crate::timereq::{MAX_REQUEST_MINUTES, PendingRequest};

use crate::audit::{LIVE_VIEW_EVENT, SCREENSHOT_EVENT};
use crate::config::Config;
use crate::control::{ProcessInfo, SHOT_MIME, ShotTier, SystemControl};
use crate::curfew::Curfew;
use crate::error::AppError;
use crate::state::AppState;

/// Run a blocking `SystemControl` call on the blocking thread pool.
async fn blocking<T, F>(control: std::sync::Arc<dyn SystemControl>, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&dyn SystemControl) -> Result<T, crate::control::ControlError> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(control.as_ref()))
        .await?
        .map_err(AppError::from)
}

/// Offload a blocking closure (file I/O, password hashing, log reads) to the blocking pool.
/// Sibling of [`blocking`] for work that doesn't take a `SystemControl`; a `JoinError` maps to
/// `AppError` via its `From` impl.
async fn spawn<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(AppError::from)
}

/// Mutate the single-source [`Config`] and persist it off the async runtime.
///
/// SAFETY/ORDERING: the std `RwLock` write guard is dropped at the end of the inner block —
/// BEFORE any `.await` — so it never crosses an await point (which would trip clippy's
/// `await_holding_lock` and make the future `!Send`). We apply `mutate`, clone the whole
/// `Config` out under the guard, release the lock, then save the owned snapshot on a blocking
/// thread. Callers should `validate()` before calling.
///
/// That release is also why `config_save_lock` is held for the whole function. Dropping the
/// `RwLock` before the await is required, but it means two handlers can interleave as
/// mutate-A, mutate-B, save-B, save-A — and the last write wins on disk, so A's older snapshot
/// silently reverts B's change at the next restart while memory still shows both. Holding the
/// async mutex across mutate *and* save makes the pair atomic, so disk order matches the order
/// the parent actually made the changes in.
///
/// The two locks nest in one direction only: `config_save_lock` is taken first and the
/// `RwLock` inside it. No path takes them the other way round, so they cannot deadlock.
async fn update_config<F>(state: &AppState, mutate: F) -> Result<(), AppError>
where
    F: FnOnce(&mut Config),
{
    try_update_config(state, |c| {
        mutate(c);
        Ok(())
    })
    .await
}

/// [`update_config`] for a mutation that can reject the request (a cap, a validation that needs
/// to see the current config). This is the **only** place config is mutated and persisted, so a
/// handler cannot accidentally write config without taking `config_save_lock` — `save_routine`
/// previously hand-rolled this block because it needed a fallible mutation, which is exactly the
/// kind of second write path that makes serialization look done while leaving a hole.
///
/// `mutate` must leave the config unchanged when it returns `Err`: on that path the guard is
/// dropped without saving, so a partial change would live in memory and not on disk.
///
/// **A change that could not be saved is taken back out of memory**, and the error says so. It
/// used to stay: the handler answered 500, the change went on being enforced until the next
/// restart quietly removed it, and — the part that made it a defect rather than a wrinkle — the
/// parent's retry compared against memory that already held the change, found nothing to do, and
/// answered 200 without writing a byte. `tests/config_save_failure.rs` reproduces that sequence.
/// The rule is the one `rules::save_tally_if_changed` states for the tally: what counts as
/// "unchanged" is what reached disk, not what is in memory.
///
/// The rollback is safe because every in-service write comes through here under
/// `config_save_lock`, so nothing else can have changed the config between the mutation and the
/// failure. An enforcer may have *read* the change while the save was in flight; it reads the
/// restored value on its next tick. A handler that consumed something before calling — an
/// approved request, a redeemed code — loses the grant with the change, and its 500 is then the
/// truth: nothing was granted.
pub(crate) async fn try_update_config<F>(state: &AppState, mutate: F) -> Result<(), AppError>
where
    F: FnOnce(&mut Config) -> Result<(), AppError>,
{
    let _persist = state.config_save_lock.lock().await;
    let (previous, before, snapshot) = {
        let mut guard = crate::state::recover_write(&state.config);
        let previous = guard.clone();
        // Serialised before the mutation so the comparison below is of bytes rather than of
        // anybody's promise. See that comparison for why it is not a flag.
        let before = serde_json::to_string(&*guard).ok();
        mutate(&mut guard)?;
        (previous, before, guard.clone())
    };
    // **A mutation that changed nothing is not written and does not wake anyone.**
    //
    // `O84`: the refusal paths through here — the day latch, the daily ceiling, work below every
    // tier — all return `Ok` having touched nothing, and this used to save and wake regardless. A
    // handful of wasted writes a day while the only caller was a parent's phone; the probe
    // scheduler polls on a timer, which is the trigger that entry set for itself.
    //
    // **Compared on the serialised bytes, not on a flag out of the closure**, which is what `O84`
    // prescribed and is the weaker design: a flag is a claim a caller can get wrong, and getting it
    // wrong loses a change in memory that never reaches disk. Bytes cannot be got wrong by a
    // caller at all. `rules::save_tally_if_changed` already makes the same choice for the same
    // reason, and states it: "a flag would miss that; a content compare cannot."
    //
    // Skipping the wake alongside the save is sound rather than convenient. The enforcers read this
    // very `RwLock`, so a byte-identical config is one they have already seen — there is no pending
    // shutdown a no-op write could invalidate. That is the narrow claim; `O76` is the broader one
    // about writes that *do* change something irrelevant, and it is untouched here.
    if let Some(before) = &before
        && serde_json::to_string(&snapshot).ok().as_ref() == Some(before)
    {
        return Ok(());
    }
    let saved = spawn(move || snapshot.save())
        .await
        .and_then(|result| result.map_err(AppError::Internal));
    if let Err(e) = saved {
        *crate::state::recover_write(&state.config) = previous;
        return Err(e);
    }
    // After the save, so a woken enforcer reads the same config that reached disk. Every parent
    // action that can invalidate a pending shutdown flows through here, which is why the wake
    // lives at this choke point rather than in the four handlers that need it.
    crate::heartbeat::wake(&state.enforcement_wake);
    Ok(())
}

/// Query for [`screenshot`]. Absent means [`ShotTier::Full`] — see `ShotTier::from_arg`.
#[derive(Deserialize)]
pub struct ShotQuery {
    tier: Option<String>,
    /// Present when the **live timer** asked, absent when a person did.
    ///
    /// Separate from `tier` because they answer different questions, and conflating them is what
    /// broke: the audit used tier as a proxy for "who asked", which held only while the timer
    /// always requested previews. It no longer does — live frames follow the surface on screen, so
    /// the timer requests `full` whenever the full-size view is open.
    live: Option<String>,
}

/// `GET /api/screenshot?tier=preview|full` → JPEG image of the primary monitor.
///
/// The tier is chosen by **which surface is showing the frame**, not by a control the parent sets:
/// the thumbnail cannot use more than a preview holds, while the full-size view exists so a parent
/// can read what is on screen. Defaulting to `full` keeps this endpoint behaving as it always has
/// for anything that does not ask.
///
/// `live=1` is a separate question — *who* asked — and only the audit reads it. See below.
pub async fn screenshot(
    State(state): State<AppState>,
    Query(q): Query<ShotQuery>,
) -> Result<Response, AppError> {
    let tier = ShotTier::from_arg(q.tier.as_deref());
    let bytes = blocking(state.control.clone(), move |c| c.screenshot(tier)).await?;

    // Audited by **who asked**, never by tier.
    //
    // Captures a person asked for are few and each is bounded by a human action, so one line each
    // stays readable and cannot run away. Timer frames are coalesced into a periodic `live_view`
    // line carrying a count.
    //
    // This used to switch on `tier`, which worked only while the timer always asked for previews.
    // Once live frames began following the visible surface — full while the full-size view is open
    // — that proxy silently became ~1,800 one-for-one lines an hour at the fastest cadence a
    // parent can select. `audit.jsonl` rotates at 2 MiB
    // and keeps one backup, so it would evict every login, kill and password change to make room
    // for a timer: exactly the failure the coalescer exists to prevent, arriving through the other
    // tier.
    // Both names come from `audit`, which also reads them back to count how often the child was
    // looked at. Named constants rather than literals, because a rename here that missed the
    // reader would leave that count reading zero forever with nothing failing.
    if q.live.is_some() {
        if let Some(frames) = state.live_audit.observe(std::time::Instant::now()) {
            state
                .audit
                .record(LIVE_VIEW_EVENT, json!({ "frames": frames }));
        }
    } else {
        state.audit.record(SCREENSHOT_EVENT, json!({}));
    }

    // Name the tier actually served, so the client records what it *got* rather than what it
    // asked for. `ShotTier::from_arg` maps unknown and absent alike to `Full`, so a typo in the
    // query string returns a full frame on a two-second timer while the caller believes it is
    // getting previews — the failure `as_arg`'s doc describes as "no error, no failing test, just
    // the cost back". It is also what makes the overlay's "is the frame on screen already full?"
    // check an answer instead of an assumption.
    Ok((
        [
            (header::CONTENT_TYPE, SHOT_MIME),
            (HeaderName::from_static("x-shot-tier"), tier.as_arg()),
        ],
        bytes,
    )
        .into_response())
}

/// `GET /api/processes` → JSON array of running processes.
pub async fn list_processes(
    State(state): State<AppState>,
) -> Result<Json<Vec<ProcessInfo>>, AppError> {
    let list = blocking(state.control.clone(), |c| c.list_processes()).await?;
    Ok(Json(list))
}

/// `POST /api/processes/{pid}/kill` → terminate a process.
pub async fn kill_process(
    State(state): State<AppState>,
    Path(pid): Path<u32>,
) -> Result<Json<Value>, AppError> {
    blocking(state.control.clone(), move |c| c.kill_process(pid)).await?;
    state.audit.record("process_kill", json!({ "pid": pid }));
    Ok(Json(json!({ "ok": true, "pid": pid })))
}

/// `POST /api/shutdown` → begin machine shutdown (short delay so the response is sent).
pub async fn shutdown(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    blocking(state.control.clone(), |c| {
        c.shutdown(5, Some("Shutting down (remote request)".into()))
    })
    .await?;
    state.audit.record("shutdown_issued", json!({}));
    Ok(Json(json!({ "ok": true })))
}

/// Most characters a parent may put on the child's screen in one message.
///
/// Counted in characters rather than bytes, the same way `auth`'s password length is and for the
/// same household reason — a Dutch or Turkish sentence is not one byte per letter. Generous for a
/// note and bounded because it covers part of whatever he is doing, so a wall of text is a worse
/// interruption than a line.
pub const MAX_MESSAGE_CHARS: usize = 500;

#[derive(Deserialize)]
pub struct MessageBody {
    /// The parent's own words. Optional in the type so a body without it is answered with a
    /// sentence rather than serde's 422, which is the convention `ExtraTimeBody` follows.
    text: Option<String>,
}

/// `POST /api/message` → put the parent's own words on the child's screen.
///
/// **The one direction this service never had.** Everything the child reads is written by the
/// system — the countdown, bedtime, an app being closed, the practice notices — and everything the
/// parent hears from him arrives through the request page. Neither Microsoft Family Safety nor
/// Qustodio offers this: their parent-to-child path is entirely mediated by a screen-time request,
/// so there is no established design to copy and no established expectation that it exists.
///
/// **It reuses the notification path the enforcers already use**, which on Windows is a small
/// window in the corner of the child's screen (`crate::notice`), or a message box when that cannot
/// open. A toast in the Action Center would persist instead of vanishing, which is the better
/// answer to "he was away from the desk", but it takes a program registered with Windows as a
/// source of toasts at install time; that is a project, not a parameter, and it is recorded as such
/// rather than half-built here.
///
/// **The answer says whether it was shown.** `control::notify` reports whether the OS took the
/// message, and that is the difference between *he is ignoring me* and *he is not logged in* —
/// worth more to the parent typing it than a bare `ok`. An undelivered message is not an error:
/// nothing went wrong, there was simply nobody there.
///
/// The words are **not** translated. The household's language decides the heading, because that is
/// the system talking; what is inside is whatever the parent wrote.
pub async fn send_message(
    State(state): State<AppState>,
    Json(body): Json<MessageBody>,
) -> Result<Json<Value>, AppError> {
    let text = body.text.unwrap_or_default();
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::BadRequest(
            "a message needs something in it".into(),
        ));
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return Err(AppError::BadRequest(format!(
            "a message may be at most {MAX_MESSAGE_CHARS} characters"
        )));
    }
    let lang = crate::state::recover_read(&state.config).language;
    let delivered = crate::control::notify(
        &state.control,
        crate::control::parent_message_title(lang),
        text,
    )
    .await;
    // The text is recorded, not just the fact of it. These are the parent's own words in the
    // parent's own log, bounded above and written at the pace of somebody typing — and "what did I
    // say to him on Tuesday" is a question this log can now answer. `docs/SECURITY.md` says so
    // where it lists what the machine keeps.
    state.audit.record(
        "message_sent",
        json!({ "delivered": delivered, "text": text }),
    );
    Ok(Json(json!({ "ok": true, "delivered": delivered })))
}

/// `POST /api/lock` → lock the screen (softer than shutdown; password to resume).
pub async fn lock(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    blocking(state.control.clone(), |c| c.lock_workstation()).await?;
    state.audit.record("lock_issued", json!({}));
    Ok(Json(json!({ "ok": true })))
}

/// `GET /api/curfew` → the current curfew settings.
pub async fn get_curfew(State(state): State<AppState>) -> Json<Curfew> {
    Json(crate::state::recover_read(&state.config).curfew.clone())
}

/// `POST /api/curfew` → validate, persist, and hot-apply new curfew settings.
pub async fn set_curfew(
    State(state): State<AppState>,
    Json(new_curfew): Json<Curfew>,
) -> Result<Json<Value>, AppError> {
    new_curfew.validate().map_err(AppError::BadRequest)?;
    let audit_fields =
        json!({ "enabled": new_curfew.enabled, "start": new_curfew.start, "end": new_curfew.end });
    // Carry tonight's extension across the save. The dashboard's curfew form does not send
    // `extra_until` — it is transient state, not a setting — so it deserializes to `None`, and
    // assigning the whole struct would silently revoke an extension a parent granted minutes
    // earlier. The nearest existing precedent is `port` and `password_hash`, which no handler
    // writes; this one has to be actively preserved rather than merely not written.
    update_config(&state, |c| {
        let mut next = new_curfew;
        next.extra_until = c.curfew.extra_until;
        c.curfew = next;
    })
    .await?;
    state.audit.record("curfew_change", audit_fields);
    Ok(Json(json!({ "ok": true })))
}

/// `GET /api/audit` → the most recent security-audit events (newest first), so the parent can
/// see logins and their source IP. Read-only; behind `require_auth` like the rest of `/api`.
pub async fn audit(State(state): State<AppState>) -> Result<Json<Vec<Value>>, AppError> {
    let audit = state.audit.clone();
    let events =
        spawn(move || audit.recent(crate::audit::AUDIT_VIEW, crate::audit::ATTEMPT_VIEW)).await?;
    Ok(Json(events))
}

/// `GET /api/usage` → the most recent usage-history events (newest first): daily screen-time,
/// sessions, and enforcement actions. Read-only; behind `require_auth`.
pub async fn usage(State(state): State<AppState>) -> Result<Json<Vec<Value>>, AppError> {
    let usage = state.usage.clone();
    let events = spawn(move || usage.recent(200)).await?;
    Ok(Json(events))
}

/// Query for [`screentime`]. Both are optional, so `/api/screentime` alone is this week.
///
/// A value it cannot read — a period other than `day`, `week` or `month`, a date that is not a
/// `YYYY-MM-DD` date — is refused by the `Query` extractor with `400`, never read as the default:
/// a parent who asked for one thing must not be shown another under its name.
#[derive(Deserialize)]
pub struct ScreentimeQuery {
    period: Option<crate::screentime::PeriodKind>,
    date: Option<chrono::NaiveDate>,
}

/// `GET /api/screentime?period=day|week|month&date=YYYY-MM-DD` → the screen-time report for the
/// calendar day, Monday-to-Sunday week, or month holding `date`, with the same period just
/// before it for comparison. `period` defaults to `week` and `date` to today; a date after today
/// is read as today.
///
/// Any period still held can be asked for: the work is bounded by what the two logs hold, not by
/// the request, and a month is 31 rows. When the period holds today, its last row is today so
/// far, read from the enforcer's tally rather than the logs, which hold only finished days.
/// Read-only; behind `require_auth`.
pub async fn screentime(
    State(state): State<AppState>,
    Query(q): Query<ScreentimeQuery>,
) -> Result<Json<crate::screentime::Report>, AppError> {
    let today = crate::config::today();
    let kind = q.period.unwrap_or(crate::screentime::PeriodKind::Week);
    let period = crate::screentime::Period::containing(kind, q.date.unwrap_or(today), today)
        .ok_or_else(|| AppError::BadRequest("no such period".into()))?;
    // Today's budget as the enforcer records it, so today's row is judged against the limit the
    // finished rows were. Only needed when the period holds today.
    let budget = period.holds(today).then(|| {
        let cfg = crate::state::recover_read(&state.config);
        let (rules, adjustments) =
            rules_for_today(&cfg, &state.probe_status, crate::clock::now(), today);
        rules.effective_budget_mins(today, adjustments)
    });
    let screentime = state.screentime.clone();
    let usage = state.usage.clone();
    let report = spawn(move || {
        let rows = crate::screentime::history_rows(&screentime, &usage);
        let live = budget.and_then(|budget| crate::rules::load_live_row(today, budget));
        crate::screentime::build_report(&rows, live.as_ref(), today, &period)
    })
    .await?;
    Ok(Json(report))
}

/// The rules in force now and today's adjustments to them — extra time and a practice gate's
/// ceiling — from one config guard.
///
/// The Today card and the Activity card's today row both read this, so they cannot disagree about
/// the limit a day is held to. `rules_in_force`, not `rules`: while a scheduled routine is in force
/// it is that routine's budget the enforcer counts against, so showing the base one here would put
/// a number on the dashboard that nothing is enforcing. With today's per-app raises applied, as the
/// enforcer reads them.
fn rules_for_today(
    cfg: &Config,
    probe_status: &crate::probe::StatusMap,
    at: chrono::DateTime<chrono::FixedOffset>,
    today: chrono::NaiveDate,
) -> (crate::rules::Rules, crate::rules::Adjustments) {
    (
        cfg.rules_in_force(at, today).into_owned(),
        crate::rules::Adjustments::new(
            cfg.extra.for_day(today),
            // The ceiling a practice gate puts on today. A gated child's dashboard must show the
            // day he actually has, not the one his daily limit names.
            crate::probe::live_gate_cap(cfg, probe_status, today),
        ),
    )
}

#[derive(Deserialize)]
pub struct LanguageBody {
    language: String,
}

/// Reject a minutes value outside `1..=max`, naming the bound in the message.
///
/// Three handlers spelled this out, two of them character-for-character including the comment
/// below, differing only in which constant bounds them.
///
/// Carry the bound, not just the verdict. `Rules::validate`'s five messages already do ("daily
/// limit must be <= 10080 minutes"), and a parent told only that they broke a limit has to guess
/// which number to try next. That wording is the reason this exists, so it lives in one place
/// rather than three that can drift apart.
fn require_minutes(minutes: u32, max: u32) -> Result<(), AppError> {
    if minutes == 0 || minutes > max {
        return Err(AppError::BadRequest(format!(
            "minutes must be between 1 and {max}"
        )));
    }
    Ok(())
}

/// Tell any open dashboard that `tag` went stale, so it can refetch that endpoint now rather than
/// at its next minute boundary.
///
/// Best-effort by construction: `send` errors only when nobody is subscribed, which is the normal
/// state, so the result is discarded. A handler must never fail because no dashboard is open.
///
/// The tags are a closed set, matching the `addEventListener` names in `app.js`. Kept as a function
/// rather than inlined at each call site so a new one has to be added here, where the client's
/// listeners are named in the doc, instead of being invented at a handler and silently ignored.
///
/// * `requests` — the pending time-request queue changed.
/// * `usage` — today's minutes or budget changed.
pub(crate) fn notify(state: &AppState, tag: &'static str) {
    debug_assert!(
        matches!(tag, "requests" | "usage"),
        "unknown event tag {tag:?} — add it to app.js's listeners first"
    );
    let _ = state.events.send(tag);
}

/// `GET /api/events` → a Server-Sent Events stream naming what has changed.
///
/// # What this is for
///
/// The dashboard polls `/api/usage/today` and `/api/time-requests` once a minute. That sets the
/// floor on the one interaction here where somebody is actually waiting: a child asks for more
/// time and their parent's phone finds out up to sixty seconds later. Everything else the
/// dashboard shows can wait a minute; this cannot, because a person is sitting in front of it.
///
/// # What it deliberately is not
///
/// It carries **no data** — only a tag naming which endpoint went stale. The client refetches the
/// route it already used, so every JSON route stays the single source of truth and this cannot
/// drift from them or grow a second serialisation to keep in step. Losing an event costs one
/// slower refresh, never a wrong number: the 60-second poll stays exactly as it was, as the
/// backstop for a dropped stream, a sleeping phone, or a browser that never opened one.
///
/// Parent-side only. The child's page would benefit from the same immediacy when a request is
/// answered, but that page is unauthenticated by design, and an unauthenticated endpoint holding
/// a connection open per client is a denial-of-service surface this LAN service does not need to
/// grow. The child keeps their poll.
pub async fn events(State(state): State<AppState>) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};

    let rx = state.events.subscribe();
    type Ev = Result<Event, std::convert::Infallible>;
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        match rx.recv().await {
            Ok(tag) => {
                let ev: Ev = Ok(Event::default().event(tag).data("1"));
                Some((ev, rx))
            }
            // Lagged: this subscriber fell behind and lost tags. Tell it to refetch everything
            // rather than ending the stream — the cost of an extra reload beats a dashboard that
            // silently stopped updating.
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                let ev: Ev = Ok(Event::default().event("all").data("1"));
                Some((ev, rx))
            }
            // The sender lives in `AppState` for the process lifetime, so this is unreachable in
            // practice; ending the stream lets the client's own reconnect handle it.
            Err(tokio::sync::broadcast::error::RecvError::Closed) => None,
        }
    });

    // Without the keep-alive, a connection idle for minutes — the normal state — can be dropped by
    // the OS or the browser, and the client would only find out at its next reconnect.
    //
    // `no-store` is set explicitly, overriding axum's own `no-cache`. `security.rs` fills in
    // `no-store` only where a handler has not already spoken, and `Sse` speaks — so this route
    // would otherwise have been the single `/api/*` response that permits storing, quietly, on the
    // strength of a default nobody here chose. The stream carries no data, only tags, so little
    // rides on it; the value is that "nothing under `/api` is ever stored" stays a rule without an
    // exception, rather than a rule with one that has to be remembered.
    let mut res = Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response();
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    res
}

/// `GET /api/language` → the language the child's surfaces currently speak.
///
/// The dashboard needs this to show which option is selected. It is also on `/status`, but that is
/// the child's own endpoint and the parent's page should not have to read the child's to learn a
/// setting the parent owns.
pub async fn get_language(State(state): State<AppState>) -> Json<Value> {
    let language = crate::state::recover_read(&state.config).language;
    Json(json!({ "language": language.tag() }))
}

/// `POST /api/language` → set the language the **child's** surfaces speak.
///
/// Parent-authenticated for the reason in [`crate::config::Language`]: the child does not choose
/// the language of their own disclosure notice. Rejects a tag this build has no strings for rather
/// than falling back to English, which would look identical to the setting not having saved.
pub async fn set_language(
    State(state): State<AppState>,
    Json(body): Json<LanguageBody>,
) -> Result<Json<Value>, AppError> {
    let Some(language) = crate::config::Language::from_tag(&body.language) else {
        return Err(AppError::BadRequest(format!(
            "unsupported language {:?} — this build has strings for: en, nl",
            body.language
        )));
    };
    update_config(&state, move |c| c.language = language).await?;
    state
        .audit
        .record("language_changed", json!({ "language": language.tag() }));
    Ok(Json(json!({ "ok": true, "language": language.tag() })))
}

/// `POST /api/re-anchor` → re-record the trusted clock against this machine's *current* time zone.
///
/// # Why this is a route and not a CLI command
///
/// The anchor and the zone identity are recorded at install, and until now that was the only way to
/// set them. The README's instruction for a house move is "re-run `install`" — an elevated console,
/// physically at the child's PC, for a setting that has nothing to do with installing. A parent who
/// does not know the rule gets something worse than inconvenience: the service keeps enforcing
/// against the old zone, so the curfew is silently an hour or two out, in the direction the child
/// benefits from, with nothing on screen saying so.
///
/// A CLI command would not have helped. Writing `config.json` needs elevation because the data
/// directory is ACL-locked, so `nestwatch re-anchor` costs exactly what re-running `install` costs.
/// The service is already SYSTEM, so asking *it* to re-record needs no elevation at all — only the
/// session the child cannot obtain.
///
/// # What reaching it costs
///
/// This is the one operation where "the child could reach it" would be fatal, since re-anchoring to
/// a zone they just chose would launder the tamper into the trusted state. It is audited, and it
/// records what it moved from and to, because "the anchor changed" is exactly the line you want
/// when a curfew starts behaving oddly a month later.
///
/// **This section was headed "Why it is safe to expose" and said reaching it "costs the parent's
/// password". Neither is true any more.** A session made by pairing is indistinguishable from one
/// made by a password; `docs/SECURITY.md` states that mechanism, and
/// `doc_claims::a_paired_session_still_carries_exactly_what_a_password_login_carries` holds it to
/// `auth.rs` so this sentence cannot quietly go stale. Since `0.6.0` a third-party application
/// holds such a session: the phone app that pushes earned time keeps the cookie `GET /p/{token}`
/// minted and replays it, and that device is the child's. So the cost is the parent's password
/// **or** any paired keychain.
///
/// "The child's unauthenticated surfaces are a separate router" remains true and was never the
/// point — their *authenticated* surface is the one that grew.
///
/// **Now bounded.** A pairing minted with `--integration` cannot reach this route at all; only a
/// `Scope::Dashboard` session can, which is a password login or a QR a parent scanned themselves.
pub async fn re_anchor(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let offset = crate::clock::current_offset_mins();
    let zone = crate::clock::current_zone_identity();

    let (was_offset, was_zone) = {
        let cfg = crate::state::recover_read(&state.config);
        (cfg.tz_offset_mins, cfg.tz_zone.clone())
    };

    let zone_for_cfg = zone.clone();
    update_config(&state, move |c| {
        c.tz_offset_mins = Some(offset);
        c.tz_zone = zone_for_cfg;
    })
    .await?;

    // Apply immediately. Without this the enforcers keep the old anchor until the service restarts,
    // so the parent would press the button, see it succeed, and watch the curfew stay wrong.
    crate::clock::set_anchor(offset);
    crate::clock::set_anchor_zone(zone.clone());

    state.audit.record(
        "clock_reanchored",
        json!({
            "from_offset_mins": was_offset,
            "to_offset_mins": offset,
            "from_zone": was_zone,
            "to_zone": zone,
        }),
    );

    Ok(Json(json!({
        "ok": true,
        "offset_mins": offset,
        "zone": zone,
    })))
}

/// `GET /api/export` → every screen-time rollup this install holds, as a downloadable file.
///
/// # Why this exists
///
/// The whole history lives in JSONL under a data directory `install` ACL-locks to SYSTEM and
/// Administrators. The dashboard renders slices of it and nothing offered it as a file, so for a
/// product whose thesis is that your data stays yours, "yours" meant "in a directory you need an
/// admin shell to reach, on a machine you may be replacing". `uninstall --purge` is documented as
/// irreversible — "every day of recorded screen time" — and had no escape hatch attached.
///
/// # Why it is a faithful dump and not the report
///
/// [`crate::screentime::build_report`] collapses duplicate dates by preferring the richer row, and
/// that rule is private to it. Restating it here would put one fact in two places — the defect
/// class this codebase keeps finding — and the two would drift the first time either changed.
/// It would also inherit `build_report`'s shape for a card — one calendar period at a time, its
/// lists capped — which is right on screen and silent data loss in an export.
///
/// # What it cannot recover
///
/// There is no retention policy here, only rotation, and rotation destroys. `jsonl.rs` renames the
/// live file to `.1` once it passes 2 MiB and **clobbers any existing `.1`**, so each log keeps two
/// generations and everything older was deleted at rotation time, silently, long before anyone runs
/// `--purge`. An export cannot bring that back and must not imply otherwise.
///
/// **The 4 MiB across two generations is the fact. How many days that buys is a model.** A daily
/// row's size is set by how many apps, pages and groups the child used, so the horizon is a
/// property of the household rather than of the tool. Two independent estimates, from different
/// assumed name and title lengths, agreed on shape and differed by about 40%:
///
/// | a day with | bytes/day | days held |
/// |---|---|---|
/// | 2 apps, 1 page | 303–475 | ~8,800–13,800 (decades) |
/// | 8 apps, 10 pages | 1,114–1,537 | ~2,700–3,800 |
/// | 40 apps, 40 pages (`MAX_PAGES`) | 4,600–6,101 | ~690–910 (**~2–2.5 yr**) |
///
/// Quote it as a range with the assumption named, never as a figure: a parent will otherwise read
/// "7.5 years" as something the product guarantees.
///
/// One asymmetry, and it is narrower than it first looks. `usage.jsonl` carries the rollups among
/// session starts, stops, locks, warnings and grants, so it rotates far sooner and its copy of a
/// given day dies first — but `screentime.jsonl` holds nothing but rollups, so this only affects
/// installs predating that file. It is still why [`crate::screentime::history_rows`] reads both:
/// for those installs, reading one returns a partial history that looks complete.
///
/// So this returns the stored rows verbatim, from the same reader the report uses
/// ([`crate::screentime::history_rows`], which covers the rotated backup and the legacy
/// `usage.jsonl`). Duplicate dates are possible and are *preserved deliberately*; the manifest says
/// so, because an export that quietly reconciles is an export you cannot check the tool against.
pub async fn export(State(state): State<AppState>) -> Result<Response, AppError> {
    let screentime = state.screentime.clone();
    let usage = state.usage.clone();
    let rollups = spawn(move || crate::screentime::history_rows(&screentime, &usage)).await?;

    // A deliberate parent action against the most complete record this tool holds, and one that
    // leaves the machine. Few, human-driven, and exactly what the audit log is for — unlike the
    // capture timer, no path here can reach this in a loop.
    state
        .audit
        .record("export", json!({ "rollups": rollups.len() }));

    let today = crate::config::today();
    let body = json!({
        "nestwatch_version": crate::VERSION,
        "exported_on": today.to_string(),
        "rollup_count": rollups.len(),
        // Said in the file rather than only in the docs, because the file is what outlives both.
        "note": "Daily screen-time rollups exactly as stored, newest first. Rows from an install \
    that predates screentime.jsonl come from usage.jsonl, so the same date can appear twice; the \
    dashboard prefers whichever row carries more detail. Nothing here is reconciled or filtered.",
        "rollups": rollups,
    });

    let filename = format!("nestwatch-history-{today}.json");
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        Json(body),
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct ExtraTimeBody {
    /// Minutes to grant, and **only meaningful when the parent is granting**. A provider's reward
    /// is read from its registry entry on this machine, never from the push, so a robot grant may
    /// omit this — and one that sends a number does not receive it.
    ///
    /// `Option<u32>` rather than `u32` so the wire format says what is true. As a required field
    /// it was load-bearing in a way nothing recorded: a push had to send *something*, the phone
    /// sent `0` as an explicit non-guess, and `0` is precisely the value `require_minutes`
    /// rejects. That worked only because the validation sits under an `if source == "parent"`.
    /// Hoisting that check — the obvious tidy-up, and one no test would have caught — would have
    /// broken every push, with nothing in the type to warn whoever did it.
    #[serde(default)]
    minutes: Option<u32>,
    /// Who is granting. Absent means the parent pressed the dashboard button;
    /// a robot names itself (`studygo`) so the audit log stays honest.
    #[serde(default)]
    source: Option<String>,
    /// What the child actually did, judged against the provider's tiers or its gate's bar.
    ///
    /// **Facts, not a verdict.** Until now a push carried the client's *conclusion* — it sent the
    /// request only when it judged the bar met — so the bar lived in the client and the reward
    /// lived here, and neither side could state the whole rule. Reporting the work instead lets
    /// this machine hold both halves, which means a parent can move the bar from here without
    /// anyone shipping a new client.
    ///
    /// Absent is the original contract and stays fully supported: with nothing reported, a push
    /// is worth the provider's single reward exactly as before. Present, it is paid for work —
    /// a report of none earns nothing, whatever is configured (`Provider::reward_for`).
    ///
    /// It does not make the client more trusted. A client willing to inflate these numbers was
    /// already willing to push when it had not earned anything; what bounds either is
    /// `daily_cap_mins`, not the honesty of the report.
    #[serde(default)]
    progress: Option<crate::config::Progress>,
}

/// Body of `POST /api/curfew/extend`.
///
/// Its own type rather than a second user of [`ExtraTimeBody`]. Bedtime has no notion of a grant
/// source, and while the two shared a struct this endpoint accepted a `source` field and silently
/// discarded it — a caller could push `{"minutes":30,"source":"studygo"}` here and be told `ok`
/// with nothing about the extension attributed to anyone. `minutes` stays required because there
/// is no registry to read a default from.
#[derive(Deserialize)]
pub struct CurfewExtendBody {
    minutes: u32,
}

/// Longest accepted `source` token.
const MAX_SOURCE_LEN: usize = 32;

/// Is `source` an acceptable grant-source token?
///
/// A bounded lowercase token rather than an enum, so the server stays ignorant
/// of what pushes to it — the next signal source (a chores app, a reading log)
/// costs no server change. The charset matters because the value is written
/// verbatim into the audit log: nothing here can fake a line break, a quote,
/// or a look-alike of another event's fields.
fn valid_source(source: &str) -> bool {
    !source.is_empty()
        && source.len() <= MAX_SOURCE_LEN
        && source
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// `POST /api/curfew/extend` → push tonight's bedtime back by `minutes`, once.
///
/// The control that was missing. Screen time had three ways to grant more — the bonus buttons,
/// approving a request, and offline codes — and bedtime had none, so a parent who wanted to allow
/// a late finish could only edit the window itself, which is permanent until they change it back.
/// Approving a screen-time request looked like it would work and did not, because the two limits
/// are independent; that is the confusion `grant_shadowed_by_curfew` explains and this endpoint
/// removes.
///
/// **Extends from the later of "now" and any extension already running**, so pressing +30 twice
/// gives an hour rather than the second press swallowing the first. Bounded by
/// `MAX_REQUEST_MINUTES`, the same cap the screen-time grants use.
///
/// Deliberately parent-only, with nothing on the child's page: `/ask` does not reveal the curfew
/// schedule at all — a bedtime handed to the child is a map for planning around it — so it does
/// not reveal an extension either. They simply notice the machine did not shut down.
pub async fn extend_curfew(
    State(state): State<AppState>,
    Json(body): Json<CurfewExtendBody>,
) -> Result<Json<Value>, AppError> {
    require_minutes(body.minutes, MAX_REQUEST_MINUTES)?;
    let minutes = body.minutes;
    // The trusted clock, so a child who changes the time zone cannot stretch the extension — the
    // same reading curfew itself enforces against.
    let now = crate::clock::now();
    let mut until = None;
    update_config(&state, |c| {
        let base = match c.curfew.extra_until {
            Some(t) if t > now => t,
            _ => now,
        };
        let t = base + chrono::Duration::minutes(i64::from(minutes));
        c.curfew.extra_until = Some(t);
        until = Some(t);
    })
    .await?;

    let until_local = until
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default();
    state.audit.record(
        "curfew_extended",
        json!({ "minutes": minutes, "until": until_local }),
    );
    state.usage.record(
        "curfew_extended",
        json!({ "minutes": minutes, "until": until_local }),
    );
    Ok(Json(json!({
        "ok": true,
        "minutes": minutes,
        "until": until_local,
        // Read *after* the extension is stored, so the sentence describes the state the parent is
        // now in rather than the one they were in a moment ago.
        "budget_note": extension_shadowed_by_budget(&state, minutes).await,
    })))
}

/// `POST /api/curfew/extend/undo` → take tonight's extension back, leaving the warning the child
/// would have had.
///
/// The way back `extend_curfew` lacked (`O74`): saving the curfew form and switching curfew off and
/// on both deliberately preserve the extension, so a parent who meant +15 and pressed +60 had no
/// route out short of editing `config.json`. Of the three shapes that entry weighs this is the
/// middle one — see [`crate::curfew::Curfew::undo_extension`] for the floor and why it is there.
/// An undo rather than a confirmation on every press, because the common case is the parent who
/// meant it, and a speed bump there protects the rare case at the common one's expense.
///
/// `200 {"ok": false, "reason": "no_extension"}` when nothing is running: an answer, not an error,
/// in the shape the grant refusals use.
pub async fn undo_curfew_extension(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let now = crate::clock::now();
    let mut until = None;
    update_config(&state, |c| {
        until = c.curfew.undo_extension(now);
    })
    .await?;
    let Some(until) = until else {
        return Ok(Json(json!({ "ok": false, "reason": "no_extension" })));
    };
    let until_local = until.format("%H:%M").to_string();
    state
        .audit
        .record("curfew_extension_undone", json!({ "until": until_local }));
    state
        .usage
        .record("curfew_extension_undone", json!({ "until": until_local }));
    Ok(Json(json!({ "ok": true, "until": until_local })))
}

/// What a parent should be told about a grant of `minutes` they have just made, given the curfew.
///
/// `None` when the grant will do what it looks like it does. Otherwise a plain sentence naming
/// what will actually happen, for the dashboard to show beside the confirmation.
///
/// **This exists because of a real evening.** A parent approved their child's request just after
/// 22:00 on a Saturday and the PC shut down anyway. Nothing was broken: screen time and bedtime
/// are independent limits, `curfew.rs` never reads the grant, and `should_abort_budget_shutdown`
/// deliberately refuses to cancel a shutdown while a window is open, so curfew stays the sole
/// authority over the one OS shutdown slot. Every part of that is correct and every part of it is
/// invisible — the handler returned `{"ok": true}` while the machine powered off underneath the
/// child. The information was available the whole time; nothing looked at it.
///
/// Reported rather than enforced: the grant still lands. Banking minutes during bedtime is a
/// reasonable thing to do on purpose (they survive to no later than midnight, when `DailyGrant`
/// resets), and refusing would be its own surprise. What must not happen is a promise being made
/// silently that the system cannot keep.
fn grant_shadowed_by_curfew(state: &AppState, minutes: u32) -> Option<String> {
    let curfew = crate::state::recover_read(&state.config).curfew.clone();
    // The trusted clock, not `Local::now()` — the same reading curfew enforces against, so this
    // cannot disagree with the enforcer about whether a window is open.
    let mins = curfew.cuts_grant_short_in(crate::clock::now(), minutes)?;
    Some(if mins == 0 {
        "Bedtime is in force now, so the PC will still shut down — screen time and bedtime are \
         separate limits. Use \"Later bedtime tonight\" on the Curfew card to move bedtime itself."
            .to_string()
    } else {
        format!(
            "Bedtime starts in {mins} min, so only about that much of this is usable tonight. \
             \"Later bedtime tonight\" on the Curfew card moves bedtime itself."
        )
    })
}

/// What a parent should be told about pushing bedtime back by `minutes`, given the screen-time
/// budget. `None` when the extension will do what it looks like it does.
///
/// **The mirror of [`grant_shadowed_by_curfew`], and the reason is the same evening.** That one
/// exists because approving screen time during a curfew window looked like it worked and did not.
/// The fix for it was this endpoint — a way to move bedtime itself — which then shipped with the
/// opposite hole: a parent whose child has no screen time left can push bedtime back, be told
/// "Bedtime pushed back 30 min", and watch the PC lock anyway. Same two independent limits, same
/// silent broken promise, now on the button the parent burned by it once will reach for first.
///
/// Reported rather than enforced, matching the other direction: the extension still lands. Moving
/// bedtime while the budget is spent is a sensible thing to do on purpose — a parent may well
/// grant bonus time next — and refusing would be its own surprise.
///
/// A tally that cannot be read yields `None` rather than an error: failing to load a sidecar must
/// not fail the parent's extension. The cost is a missing sentence, not a missing grant.
async fn extension_shadowed_by_budget(state: &AppState, minutes: u32) -> Option<String> {
    let today = crate::config::today();
    // Tally first, config second. The read guard is a `std::RwLock`, so it cannot be held across
    // the `await` — and taking it first meant cloning the whole `Rules` (blocklist, per-app limits,
    // groups, per-weekday budgets) to carry three fields past the suspension point. Loading first
    // leaves the guard entirely inside the synchronous tail, where a borrow is enough.
    let usage = spawn(move || crate::rules::Usage::load_for_today(today))
        .await
        .ok()?;
    let (left, budget_action) = {
        let cfg = crate::state::recover_read(&state.config);
        // Whether a later bedtime is worth granting depends on the budget in force, which a
        // scheduled routine may have replaced — and on any practice gate, because a gated child
        // may have far less of today left than his daily limit suggests, which is exactly when
        // this warning is worth printing.
        let rules = cfg.rules_in_force(crate::clock::now(), today);
        let left = rules.budget_cuts_extension_short(
            today,
            crate::rules::Adjustments::new(
                cfg.extra.for_day(today),
                crate::probe::live_gate_cap(&cfg, &state.probe_status, today),
            ),
            &usage,
            minutes,
        )?;
        (left, rules.budget_action)
    };
    // Exhaustive rather than a `_` fallback. `Warn` cannot reach here — it interrupts nobody, so
    // `budget_cuts_extension_short` filters it — but a wildcard would have silently told a
    // Warn-configured household that their PC "will still lock" if that filter were ever relaxed,
    // and a fourth action would inherit whichever verb happened to be the default. Naming all
    // three makes the compiler ask the next person which one applies.
    let stops = match budget_action {
        crate::rules::EnforceAction::Shutdown => "shut down",
        crate::rules::EnforceAction::Lock => "lock",
        crate::rules::EnforceAction::Warn => return None,
    };
    Some(if left == 0 {
        format!(
            "Screen time is already used up, so the PC will still {stops} — screen time and \
             bedtime are separate limits. Use \"Add bonus time today\" on the Today card to give \
             minutes as well."
        )
    } else {
        format!(
            "Only {left} min of screen time is left, so that is about as much of tonight's later \
             bedtime as they can actually use. \"Add bonus time today\" on the Today card gives \
             more."
        )
    })
}

/// `POST /api/extra-time` → grant bonus minutes to today's budget directly (no child request
/// needed). Uses the exact same `DailyGrant` mechanism as approving a time request, so a mid-day
/// reboot keeps the grant and it resets tomorrow.
///
/// Two callers, told apart by `source`. Absent (the dashboard) means the parent pressed the
/// button, and pressing it twice means it twice — no dedup. A named source (`studygo`) is a
/// robot pushing an *earned* grant after a practice sync, and a robot's decision input —
/// "the threshold was crossed today" — is true all day once it is true at all, so its grant
/// lands **once per source per day**, latched against this machine's trusted clock. The day
/// the phone believes in is never consulted: the *Change the time zone* right is a
/// standard-user privilege, which is the whole reason [`crate::clock`] exists.
///
/// An `Idempotency-Key` header (IETF HTTPAPI draft semantics) additionally lets a retry whose
/// response was lost — a phone scheduler killed between the write and the reply — receive its
/// original outcome. The header is the courtesy; the day latch is the authority. See
/// [`crate::idempotency`].
pub async fn extra_time(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    scope: axum::Extension<crate::pairing::Scope>,
    Json(body): Json<ExtraTimeBody>,
) -> Result<Json<Value>, AppError> {
    // **A scoped integration grants as itself, whatever the body says.** This is the line that
    // closes `O89` rather than merely bounding it: the allowlist alone would not, because
    // `/api/extra-time` is *on* the allowlist, so a phone confined to this route could still have
    // named itself `parent` — and `parent` is routed down the un-latched path, skipping the
    // registry, the day latch and the daily ceiling together. Measured before the fix: five such
    // requests granted 1200 minutes against a configured 30.
    //
    // Taking the name from the credential instead of the request also makes the audit line true
    // by construction. It used to record whatever the caller claimed, so the one entry that would
    // have revealed this said the parent did it themselves.
    let source = match &*scope {
        crate::pairing::Scope::Integration { source } => source.clone(),
        crate::pairing::Scope::Dashboard => body.source.unwrap_or_else(|| "parent".into()),
    };
    if !valid_source(&source) {
        return Err(AppError::BadRequest(
            "source must be 1-32 characters of a-z, 0-9, _ or -".into(),
        ));
    }
    // Only the parent's own grant is worth what the request said, so only the parent has to say
    // it. A provider's reward is read from the registry inside the critical section below, so its
    // `minutes` is vestigial: a push may send a number, send zero, or omit the field, and none of
    // the three is read.
    let asked = if source == "parent" {
        let asked = body.minutes.ok_or_else(|| {
            AppError::BadRequest("minutes is required when the parent is granting".into())
        })?;
        require_minutes(asked, MAX_REQUEST_MINUTES)?;
        asked
    } else {
        // Overwritten from the provider registry before it is used. Never the pushed value.
        0
    };
    let replay_key = match headers.get("idempotency-key") {
        None => None,
        Some(value) => {
            let key = value
                .to_str()
                .map_err(|_| AppError::BadRequest("idempotency key is not ASCII".into()))?;
            if key.is_empty() || key.len() > crate::idempotency::MAX_KEY_LEN {
                return Err(AppError::BadRequest(
                    "idempotency key must be 1-128 characters".into(),
                ));
            }
            // Namespaced by source rather than stored bare. The header is chosen by the
            // client, and two integrations that both key by day — "2026-09-02" is the obvious
            // choice — would otherwise collide: the second push would be handed the first's
            // response, grant nothing, and report success to its caller. The draft scopes a key
            // to one client; the only client identity on this wire is `source`, so that is the
            // scope. `:` cannot appear in a `source` (see `valid_source`), so the join is
            // unambiguous.
            Some(format!("{source}:{key}"))
        }
    };
    // The inputs that decide this request's outcome, which a retry under the same key must match.
    // `source` is already the cache's namespace, and a provider's `minutes` is never read — so a
    // robot's fingerprint is `null` and two pushes under one key always agree, which is exactly
    // what makes an honest retry replay rather than trip the check below. For the parent,
    // `minutes` *is* the request.
    let fingerprint = if source == "parent" {
        json!(asked)
    } else {
        Value::Null
    };
    if let Some(key) = &replay_key {
        // Bound rather than matched in place, so the mutex guard is released before the arms run.
        let outcome =
            recover_lock(&state.grant_replays).replay(key, &fingerprint, std::time::Instant::now());
        match outcome {
            // The retry of a request that already ran: hand back what it got, do nothing again.
            crate::idempotency::Replay::Stored(response) => return Ok(Json(response)),
            // One key across two different grants. Replaying would answer this request with the
            // other one's outcome and never perform it — a success the parent never received.
            crate::idempotency::Replay::Mismatch => {
                return Err(AppError::BadRequest(
                    "this Idempotency-Key was already used with different values; one key belongs \
                     to one grant, so send a fresh key"
                        .into(),
                ));
            }
            crate::idempotency::Replay::Fresh => {}
        }
    }

    let today = crate::config::today();
    let robot = source != "parent";
    // Flattened out of the body here so the closure captures a `Copy` pair rather than borrowing
    // it, and so the parent path cannot accidentally consult it: a parent grants a stated number
    // and has no threshold to clear.
    let reported = body.progress;
    // The reward: a parent's own grant is worth what they asked for; a provider's is decided by
    // the registry — `Config::earn` — from what the push reported, never from what it claimed to
    // be worth. Resolved inside the config critical section so the provider it is read from is
    // the same one the latch is written against, and so two concurrent grants from the same
    // source serialize on `config_save_lock` and the second sees the first's latch.
    let mut minutes = asked;
    // `None` means the grant happened. The refusals are ordinary outcomes rather than errors, and
    // only the first can be reached by a provider that has opted into nothing.
    let mut refused: Option<crate::config::Refused> = None;
    // Whether this push met the gate's bar — for the child's ears only; nothing in the response
    // changes shape for it, since the read-back already carries `gate.lifted`.
    let mut gate_opened = false;
    {
        let source = source.clone();
        try_update_config(&state, |c| {
            if robot {
                // The same decision `require_auth` made before this request was routed, asked
                // again here because this one is inside the write guard: it is atomic with the
                // day latch, and it is the only check at all for a `Scope::Dashboard` caller
                // naming a `source` in its body, which never reaches that middleware arm.
                let judged = c
                    .judge(&source, today, reported)
                    .map_err(AppError::BadRequest)?;
                gate_opened = judged.gate_opened;
                match judged.earn {
                    crate::config::Earn::Granted(granted) => minutes = granted,
                    crate::config::Earn::Refused(reason) => refused = Some(reason),
                }
            } else {
                c.extra.add(today, minutes);
            }
            Ok(())
        })
        .await?;
    }

    let response = if refused.is_none() {
        state.audit.record(
            "extra_time_granted",
            json!({ "minutes": minutes, "source": source }),
        );
        state.usage.record(
            "extra_time_granted",
            json!({ "minutes": minutes, "source": source }),
        );
        // A second dashboard, or the same parent's other device, is showing a budget that just
        // moved.
        notify(&state, "usage");
        json!({ "ok": true, "minutes": minutes, "curfew_note": grant_shadowed_by_curfew(&state, minutes) })
    } else {
        // Not audited: with a valid session this outcome is free to trigger repeatedly, and it
        // records nothing a reader of the *grant* line does not already know. Same reasoning as
        // the rate-limited branch of `login` — the fifth site of that defect class.
        // Distinct reasons because the three facts differ: *come back tomorrow*, *today's
        // allowance is spent*, and *this did not clear the bar*. Adding values — not keys — keeps
        // the body's key set identical, which is what the contract section of `earned_grant.rs`
        // pins and what Voortgang parses; that client treats every refusal alike, so a value it
        // has not seen costs it nothing. A client that wants to behave well can now tell a
        // refusal worth retrying after more practice from one that will stand until midnight.
        json!({ "ok": false, "reason": refused.map(|r| r.wire()) })
    };
    // What the child hears about it — the same as when a probe reports the same work, and through
    // the same function (`probe::tell_child`), because the road the report took is not his
    // concern. Only a provider's push: a parent's grant is theirs to announce. A replay never gets
    // here, so a retried push is not announced twice.
    if robot {
        let outcome = match refused {
            None => crate::probe::ProbeOutcome::Granted(minutes),
            Some(reason) => crate::probe::ProbeOutcome::Refused(reason),
        };
        crate::probe::tell_child(&state, &source, &outcome, reported, today, gate_opened).await;
    }
    if let Some(key) = replay_key {
        recover_lock(&state.grant_replays).record(
            key,
            fingerprint,
            response.clone(),
            std::time::Instant::now(),
        );
    }
    Ok(Json(response))
}

/// Which limit a raise is for, as the Today card names it: the row's `name` and whether it is an
/// app limit or a group.
#[derive(Deserialize)]
pub struct LimitRef {
    kind: crate::config::LimitKind,
    name: String,
}

#[derive(Deserialize)]
pub struct AppExtraBody {
    #[serde(flatten)]
    limit: LimitRef,
    minutes: u32,
}

/// Whether `rules` hold a limit that is on under this name, so a raise has something to raise.
fn has_limit(rules: &crate::rules::Rules, limit: &LimitRef) -> bool {
    match limit.kind {
        crate::config::LimitKind::App => rules.app_limits.get(&limit.name).is_some_and(|&m| m > 0),
        crate::config::LimitKind::Group => rules
            .app_groups
            .iter()
            .any(|g| g.name == limit.name && g.has_pool()),
    }
}

/// Where the Today card lists limits of this kind.
fn summary_rows(kind: crate::config::LimitKind) -> &'static str {
    match kind {
        crate::config::LimitKind::App => "per_app",
        crate::config::LimitKind::Group => "groups",
    }
}

/// Put today's raise on each per-app and group row that has one, as `extra_mins`.
///
/// Only where there is one, so a day with no raises reads exactly as it did before they existed:
/// the golden files the phone app checks against do not move, and the row's `limit_mins` (already
/// raised, by [`Config::rules_in_force`]) stays the one number a client must read.
fn mark_todays_raises(
    summary: &mut Value,
    raises: &crate::config::AppExtras,
    today: chrono::NaiveDate,
) {
    use crate::config::LimitKind;
    for kind in [LimitKind::App, LimitKind::Group] {
        let Some(rows) = summary
            .get_mut(summary_rows(kind))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        for row in rows {
            let extra = row["name"]
                .as_str()
                .map_or(0, |name| raises.for_day(today, kind, name));
            if extra > 0 {
                row["extra_mins"] = json!(extra);
            }
        }
    }
}

/// What a parent should be told about raising one app or group today, given the overall daily
/// limit. `None` when the raise can be used in full.
///
/// The per-app sibling of [`grant_shadowed_by_curfew`]: two independent limits, and a raise on the
/// smaller one buys nothing past the end of the larger. A parent who gives Roblox 30 more minutes
/// with 10 minutes of the day left has to be told, or the raise looks like it worked.
fn raise_shadowed_by_budget(
    state: &AppState,
    limit: &LimitRef,
    usage: &crate::rules::Usage,
    today: chrono::NaiveDate,
) -> Option<String> {
    let cfg = crate::state::recover_read(&state.config);
    let rules = cfg.rules_in_force(crate::clock::now(), today);
    let adj = crate::rules::Adjustments::new(
        cfg.extra.for_day(today),
        crate::probe::live_gate_cap(&cfg, &state.probe_status, today),
    );
    // The raised row, read from the summary because only `today_summary` knows which tally a
    // `*pattern*` limit counts against.
    let summary = crate::rules::today_summary(&rules, today, adj, usage, None, None, None);
    let row = summary[summary_rows(limit.kind)]
        .as_array()?
        .iter()
        .find(|row| row["name"] == limit.name.as_str())?;
    let app_left = row["limit_mins"]
        .as_u64()?
        .saturating_sub(row["used_mins"].as_u64()?);
    // The day's half is the bedtime note's own question, asked of the minutes this limit has
    // left, so a paused day or one set to warn only cannot be said to end.
    let left =
        rules.budget_cuts_extension_short(today, adj, usage, u32::try_from(app_left).ok()?)?;
    let stops = match rules.budget_action {
        crate::rules::EnforceAction::Shutdown => "shut down",
        crate::rules::EnforceAction::Lock => "lock",
        crate::rules::EnforceAction::Warn => return None,
    };
    Some(if left == 0 {
        format!(
            "Screen time for today is already used up, so the PC will still {stops}: the daily \
             limit and this one are separate. \"Add bonus time today\" raises the daily limit \
             itself."
        )
    } else {
        format!(
            "Screen time for today ends in {left} min at the daily limit, so only that much of \
             this is usable. \"Add bonus time today\" raises the daily limit itself."
        )
    })
}

/// `POST /api/app-extra` → give one app limit or app group extra minutes for today only.
///
/// The saved limit is not changed: the raise is kept beside it with today's date
/// ([`crate::config::AppExtras`]) and counts for nothing from midnight, so nobody has to remember
/// to set the limit back. Pressing twice adds twice, as on the daily limit's own buttons; one
/// limit can be raised by at most [`crate::config::MAX_APP_EXTRA_MINS`] in a day.
///
/// Refused with `404` for a name that holds no limit in the rules in force, which is the list the
/// Today card shows its buttons beside. Answers with `minutes`, the amount just given (as
/// `/api/extra-time` does), and `today_mins`, this limit's raise so far today.
///
/// What it does not say: a program under two limits, its own and a spent group's say, stops at
/// whichever is used up first, so raising the other one changes nothing for it. The dashboard says
/// so a moment later, from the `open` names in `/api/usage/today`: only the enforcer sees what is
/// running, and it looks again as soon as this is saved.
pub async fn app_extra(
    State(state): State<AppState>,
    Json(body): Json<AppExtraBody>,
) -> Result<Json<Value>, AppError> {
    require_minutes(body.minutes, MAX_REQUEST_MINUTES)?;
    let today = crate::config::today();
    let limit = body.limit;
    let mut total = 0;
    try_update_config(&state, |c| {
        if !has_limit(&c.rules_in_force(crate::clock::now(), today), &limit) {
            return Err(AppError::NotFound(format!(
                "no limit named {:?} is in force",
                limit.name
            )));
        }
        total = c
            .app_extra
            .add(today, limit.kind, &limit.name, body.minutes)
            .ok_or_else(|| {
                AppError::BadRequest(format!(
                    "one limit can be given at most {} extra minutes in a day",
                    crate::config::MAX_APP_EXTRA_MINS
                ))
            })?;
        Ok(())
    })
    .await?;
    let record = json!({
        "kind": limit.kind,
        "name": limit.name,
        "minutes": body.minutes,
        "today_mins": total,
    });
    state.audit.record("app_extra_granted", record.clone());
    state.usage.record("app_extra_granted", record);
    notify(&state, "usage");
    // `.ok()`: the raise is saved by now, so failing to read the tally costs only the note. An
    // error here would show the parent a failure for a raise that took effect, and a retry would
    // raise the limit twice.
    let usage = spawn(move || crate::rules::Usage::load_for_today(today))
        .await
        .ok();
    Ok(Json(json!({
        "ok": true,
        // The amount just given, as on `/api/extra-time`; the day's total for this limit beside it.
        "minutes": body.minutes,
        "today_mins": total,
        "budget_note": usage.and_then(|usage| raise_shadowed_by_budget(&state, &limit, &usage, today)),
        "curfew_note": grant_shadowed_by_curfew(&state, body.minutes),
    })))
}

/// `POST /api/app-extra/undo` → take today's raise off one app limit or app group, so the usual
/// limit applies again now rather than at midnight.
///
/// `404` when that limit has no raise today, including one given on an earlier day, which has
/// already stopped counting.
pub async fn undo_app_extra(
    State(state): State<AppState>,
    Json(limit): Json<LimitRef>,
) -> Result<Json<Value>, AppError> {
    let today = crate::config::today();
    try_update_config(&state, |c| {
        if c.app_extra.clear(today, limit.kind, &limit.name) {
            Ok(())
        } else {
            Err(AppError::NotFound(format!(
                "{:?} has no extra time today",
                limit.name
            )))
        }
    })
    .await?;
    let record = json!({ "kind": limit.kind, "name": limit.name });
    state.audit.record("app_extra_undone", record.clone());
    state.usage.record("app_extra_undone", record);
    notify(&state, "usage");
    Ok(Json(json!({ "ok": true })))
}

/// `GET /api/sessions` → every signed-in device, for the *Signed-in devices* card.
///
/// The read half of `O77`. Until this existed there was no way to see which devices held a
/// session, and the only way to end one was `change_password`, which signs out all of them — so
/// "I left my phone in a taxi" cost a password rotation plus a re-pair of every other device.
/// OWASP's session guidance asks for exactly this pair of features: let a user "check the details
/// of active sessions at any time" and "remotely terminate sessions manually".
///
/// **Carries a handle, never a session id.** See `auth::session_handle`: the id is a live
/// credential, and this response is rendered into the parent's dashboard.
///
/// Sorted newest-first by first use, so a device that just appeared — the one a parent is most
/// likely to be looking for after a scare — is at the top rather than wherever a hash map put it.
pub async fn list_sessions(State(state): State<AppState>, session: Session) -> Json<Value> {
    let current = session.id();
    let mut rows: Vec<Value> = state
        .sessions
        .snapshot()
        .iter()
        .map(|record| crate::auth::describe_session(record, current.as_ref()))
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row["first_seen"].as_i64().unwrap_or(0)));
    Json(json!(rows))
}

/// `POST /api/sessions/{handle}/revoke` → sign one device out, leaving the others alone.
///
/// The write half of `O77`, and the point of the whole card: a revocation cheap enough that a
/// parent actually performs it. The expensive remedy — rotate the password, sign everyone out,
/// re-pair every device — is one people postpone, which is the worst property a revocation lever
/// can have.
///
/// **Revoking your own session is allowed.** It is a sensible thing to want (signing this browser
/// out from this browser), the dashboard marks the row `current` so it cannot be a surprise, and
/// refusing it would mean the one device a parent is definitely holding is the one they cannot
/// clear. The response says which it was, so the page can send itself to the login screen instead
/// of re-rendering a dashboard it no longer has a session for.
///
/// A handle that matches nothing answers `404`, not `200`: reporting success for a session that
/// was not there would tell a parent they had revoked a device they had not.
pub async fn revoke_session(
    State(state): State<AppState>,
    session: Session,
    Path(handle): Path<String>,
) -> Result<Json<Value>, AppError> {
    let Some(id) = crate::auth::session_by_handle(&state.sessions, &handle) else {
        return Err(AppError::NotFound("no such signed-in device".into()));
    };
    let was_current = session.id() == Some(id);
    if !state.sessions.revoke(&id) {
        return Err(AppError::NotFound("no such signed-in device".into()));
    }
    // Audited because it is a security-relevant state change a parent made deliberately, and
    // because OWASP asks for session lifecycle events in the log. The handle is recorded rather
    // than the id — the audit file is readable by anyone who can read the data dir, and writing
    // a session id there would put a credential in a log.
    state
        .audit
        .record("session_revoked", json!({ "handle": handle }));
    Ok(Json(json!({ "ok": true, "was_current": was_current })))
}

/// Lock a std mutex, recovering from a poisoned one.
///
/// The same posture as [`crate::state::recover_read`]: a panic in another handler must not
/// permanently disable grants, and the cache's worst corrupt state costs a replay, never a
/// double grant — the persisted day latch holds regardless.
pub(crate) fn recover_lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Is `name` an acceptable provider name?
///
/// A provider's name **is** the `source` a push names, so this delegates to [`valid_source`]
/// rather than restating its length and charset. That was previously two rules with a comment
/// promising they agreed — the kind of pair that drifts silently, and where drifting either way
/// is a bug: a name the registry accepts but a grant cannot name is an integration that can never
/// fire, and the reverse is a source that grants with nothing installed.
///
/// `parent` is excluded because it is the reserved name for a human pressing the button, and a
/// provider called `parent` would sit in the registry unable to ever be reached — `extra_time`
/// routes that source down the un-latched path before it looks anything up.
pub fn valid_provider_name(name: &str) -> bool {
    name != "parent" && valid_source(name)
}

/// Deserialize a field that has to tell *absent* from *explicitly null*.
///
/// `Option<Option<T>>` on its own does not. Serde maps a JSON `null` onto the **outer** `None`,
/// which is the identical value an absent field produces, so the two states collapse and the
/// distinction this type exists to carry is silently lost. Forcing the inner option to take the
/// null leaves `#[serde(default)]` as the only producer of the outer `None`.
///
/// Four lines rather than a dependency: `serde_with::rust::double_option` is the crate answer to
/// the same problem, and this is the whole of what it does for one field.
fn absent_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
pub struct ProviderBody {
    enabled: bool,
    minutes: u32,
    /// Optional daily ceiling, in three states rather than two.
    ///
    /// **Absent means "leave it alone", and that is load-bearing rather than tidy.** The dashboard
    /// rebuilds each integration row from `{name, enabled, minutes}` and posts the row back on any
    /// change (`assets/app.js::loadProviders`), so a body that replaced the whole entry would erase
    /// a ceiling the first time a parent touched the on/off toggle — a setting destroyed by a
    /// client that has never heard of it.
    ///
    /// This codebase already holds that principle one layer down:
    /// `config::tests::a_newer_configs_unknown_settings_survive_a_load_and_save` keeps settings a
    /// build has no field for. Same rule, same reason, applied to the writer instead of the file.
    ///
    /// `null` still clears it, so a ceiling remains removable without a second route.
    #[serde(default, deserialize_with = "absent_or_null")]
    daily_cap_mins: Option<Option<u32>>,
    /// Reward tiers. Absent leaves them as they are, for the reason `daily_cap_mins` gives
    /// above; an empty array is how they come off.
    ///
    /// A plain `Option<Vec<_>>` suffices where the ceiling needed `absent_or_null`, because a
    /// list already has a spelling for "none" that is not `null`. Same three states, one fewer
    /// mechanism.
    #[serde(default)]
    tiers: Option<Vec<crate::config::Tier>>,
    /// The program to run as the child, or `null` to stop running one. Absent leaves it alone,
    /// like the ceiling, and needs the same `absent_or_null` to tell the two apart.
    #[serde(default, deserialize_with = "absent_or_null")]
    probe: Option<Option<crate::config::Probe>>,
    /// Whether the shortfall notice is said at every check or once a day. Absent leaves it as it
    /// is, for the reason `daily_cap_mins` gives above.
    ///
    /// A plain `Option<bool>` rather than `absent_or_null`: a switch has two positions and `null`
    /// is not one of them, so there is nothing for the third state to mean. Sending `false` is
    /// how it comes off.
    #[serde(default)]
    remind_every_check: Option<bool>,
    /// The ceiling this provider puts on the day until its bar is met, or `null` to take it off.
    /// Absent leaves it alone, like the probe, and needs the same `absent_or_null` to tell the
    /// two apart — this is the field whose accidental clear would silently hand a gated child his
    /// whole day, so "a client that has never heard of it" and "remove it" must not be one state.
    #[serde(default, deserialize_with = "absent_or_null")]
    gate: Option<Option<crate::config::Gate>>,
}

/// `GET /api/providers` → the installed integrations, as `{ name: { enabled, minutes, … } }`.
///
/// The registry behind the dashboard's Integrations panel. Read-only and carries no secret: a
/// provider that has deposited one is listed with `secret_at` — *when*, never *what* — a provider
/// whose probe has run is listed with its last `probe_status`, and a provider that names a probe
/// at all is listed with `probe_scheduler_age_secs`, how long ago the loop that would run it last
/// reported in. All three appear only where they apply, so a household that opted into none of
/// them reads the same bytes it always did, which is the guarantee every field added to this
/// registry has kept.
pub async fn list_providers(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let providers = crate::state::recover_read(&state.config).providers.clone();
    let names: Vec<String> = providers.keys().cloned().collect();
    // File metadata, off the runtime like every other disk read here.
    let deposited = spawn(move || {
        let dir = crate::config::data_paths().dir;
        names
            .into_iter()
            .filter_map(|name| {
                crate::probe::secret_deposited_at(&dir, &name)
                    .ok()
                    .flatten()
                    .map(|at| (name, chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339()))
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    })
    .await?;
    let status = recover_lock(&state.probe_status);
    // One process-global number, read once. It is the same for every provider — the scheduler is
    // one loop — but it is carried per entry because this response is a map of providers and a
    // sibling key would be a second kind of thing inside it, colliding with any provider a parent
    // happened to name the same.
    let scheduler_age = crate::heartbeat::age_secs(crate::heartbeat::Enforcer::Probe);
    let mut out = serde_json::Map::new();
    for (name, provider) in providers {
        let mut entry = json!(provider);
        if let Some(at) = deposited.get(&name) {
            entry["secret_at"] = json!(at);
        }
        if let Some(probe) = status.get(&name) {
            entry["probe_status"] = probe.last.to_json();
        }
        // Deliberately beside `probe_status` rather than inside it: the case this exists
        // for is a scheduler that died *before the first run*, and there is no `probe_status` at
        // all then — the one moment the parent most needs to be told is the one moment the other
        // field cannot speak. `null` while the loop has not ticked yet, which a fresh service and
        // a dead one share for one minute and no longer.
        if provider.probe.is_some() {
            entry["probe_scheduler_age_secs"] = json!(scheduler_age);
        }
        out.insert(name, entry);
    }
    Ok(Json(Value::Object(out)))
}

#[derive(Deserialize)]
pub struct ProviderSecretBody {
    /// The secret to keep, or `null` to forget the one deposited. Absent is refused rather than
    /// read as either: this route is reached by a client that may be older or newer than this
    /// build, and a missing field must not be able to mean "delete".
    #[serde(default, deserialize_with = "absent_or_null")]
    secret: Option<Option<String>>,
}

/// `POST /api/providers/{name}/secret` → deposit (or with `null`, forget) the credential a
/// provider's probe runs with.
///
/// The phone's half of the gate. Voortgang signs in to StudyGo through a real login page, which a
/// background program cannot do, and holds a session worth roughly ten days; this is how it hands
/// that session to the machine that can ask every fifteen minutes. The parent may deposit too,
/// from the dashboard, which is how a token is tried by hand.
///
/// **What is deliberately not here.** No read route: nothing authenticated can get the secret
/// back out, and the registry lists only *when* one was deposited. No place in `config.json`: that
/// file leaves the machine through `/api/policy` and `/api/export`, so the bytes go to their own
/// file under the ACL-locked data dir (`probe::store_secret`). And no audit of the value — the
/// line records the name and the action.
///
/// An integration may deposit only its own: `require_auth`'s allowlist admits this path for the
/// scope's `source` alone, and the check is repeated here at the point the file is written,
/// because the middleware's match is the only thing between a scoped credential and another
/// provider's file and a second guard where the write happens costs one comparison.
pub async fn set_provider_secret(
    State(state): State<AppState>,
    Path(name): Path<String>,
    scope: axum::Extension<crate::pairing::Scope>,
    Json(body): Json<ProviderSecretBody>,
) -> Result<Json<Value>, AppError> {
    if !valid_provider_name(&name) {
        return Err(AppError::BadRequest(format!(
            "provider name must be 1-{MAX_SOURCE_LEN} characters of a-z, 0-9, _ or - \
             (and not 'parent')"
        )));
    }
    if let crate::pairing::Scope::Integration { source } = &*scope
        && source != &name
    {
        return Err(AppError::Forbidden(
            "this pairing may deposit only its own secret".into(),
        ));
    }
    // Installed, not enabled: a secret may be deposited for a switched-off provider, the same
    // order of operations `pair_provider` allows. A scoped caller was already refused above this
    // for an uninstalled provider; this is the parent's check.
    if !crate::state::recover_read(&state.config)
        .providers
        .contains_key(&name)
    {
        return Err(AppError::BadRequest(format!(
            "no '{name}' integration is installed"
        )));
    }
    let Some(secret) = body.secret else {
        return Err(AppError::BadRequest(
            "secret is required; send null to forget the one deposited".into(),
        ));
    };
    let dir = crate::config::data_paths().dir;
    // Each arm records its own line with a literal tag, which is what `tests/audit_partition.rs`
    // scans for: a tag chosen by a variable is one the guard cannot classify.
    match secret {
        Some(secret) if secret.is_empty() => {
            return Err(AppError::BadRequest(
                "secret must not be empty; send null to forget the one deposited".into(),
            ));
        }
        Some(secret) if secret.len() > crate::probe::MAX_SECRET_BYTES => {
            return Err(AppError::BadRequest(format!(
                "secret must be at most {} bytes",
                crate::probe::MAX_SECRET_BYTES
            )));
        }
        Some(secret) => {
            let provider = name.clone();
            spawn(move || crate::probe::store_secret(&dir, &provider, secret.as_bytes()))
                .await?
                .map_err(|e| anyhow::anyhow!("storing the secret: {e}"))?;
            state
                .audit
                .record("provider_secret_stored", json!({ "name": name }));
        }
        None => {
            let provider = name.clone();
            spawn(move || crate::probe::delete_secret(&dir, &provider))
                .await?
                .map_err(|e| anyhow::anyhow!("forgetting the secret: {e}"))?;
            state
                .audit
                .record("provider_secret_forgotten", json!({ "name": name }));
        }
    }
    Ok(Json(json!({ "ok": true })))
}

/// `POST /api/providers/{name}` → install or reconfigure an integration.
///
/// Upsert by name: `{ "enabled": true, "minutes": 30 }` installs StudyGo worth thirty minutes, or
/// flips an existing one on or off.
///
/// **Switching one off deliberately does not revoke its pairing**, unlike [`delete_provider`] —
/// and the absence of that call is the whole statement, so it is written down here rather than
/// left to be inferred. A disabled provider is refused both of its routes by `require_auth`, so
/// off really is off; keeping the credential is what makes it *reversible*, which is the
/// distinction GitHub draws between suspending an app and uninstalling it. A toggle that cost a
/// fresh QR every time would push a parent toward *Remove* instead — the more destructive
/// control — which is the same trap `O77` records about `change_password` being too expensive a
/// revocation to actually perform. The name is validated to the same charset the grant `source`
/// is, so an installed provider is always one a push can actually name. The reward is bounded by
/// the same cap parent grants are, because it *becomes* a grant.
pub async fn set_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<ProviderBody>,
) -> Result<Json<Value>, AppError> {
    if !valid_provider_name(&name) {
        return Err(AppError::BadRequest(format!(
            "provider name must be 1-{MAX_SOURCE_LEN} characters of a-z, 0-9, _ or - \
             (and not 'parent')"
        )));
    }
    require_minutes(body.minutes, MAX_REQUEST_MINUTES)?;
    // Bounded by the same ceiling a single grant is, because it bounds the same thing — minutes
    // added to one day — and a second limit that disagreed would be a second thing to reason
    // about. `require_minutes` also refuses zero, which would otherwise be a confusing second
    // spelling of `enabled: false`.
    if let Some(Some(cap)) = body.daily_cap_mins {
        require_minutes(cap, MAX_REQUEST_MINUTES)?;
    }
    if let Some(tiers) = &body.tiers {
        if tiers.len() > crate::config::MAX_TIERS {
            return Err(AppError::BadRequest(format!(
                "at most {} reward tiers",
                crate::config::MAX_TIERS
            )));
        }
        for tier in tiers {
            require_minutes(tier.reward_mins, MAX_REQUEST_MINUTES)?;
            // A tier stating no condition can never be met, so it is dead configuration that
            // reads like a rule. Refused at the door rather than silently ignored, because the
            // parent who wrote it believes they set a bar.
            if tier.questions == 0 && tier.minutes_practised == 0 {
                return Err(AppError::BadRequest(
                    "a reward tier must ask for questions, minutes, or both".into(),
                ));
            }
            // The other end of the same defect. A threshold nobody could reach in a day is a rule
            // that silently never fires, which reads exactly like one that does — and the boxes
            // on the dashboard restate these two numbers, so `web.rs`'s minutes-limit guard has
            // something to hold them to.
            if tier.questions > crate::config::MAX_TIER_QUESTIONS {
                return Err(AppError::BadRequest(format!(
                    "a tier may ask for at most {} questions",
                    crate::config::MAX_TIER_QUESTIONS
                )));
            }
            if tier.minutes_practised > crate::config::MAX_TIER_MINUTES {
                return Err(AppError::BadRequest(format!(
                    "a tier may ask for at most {} practised minutes",
                    crate::config::MAX_TIER_MINUTES
                )));
            }
        }
    }
    // The probe's own rules — a bare file name, a bounded interval — live on the type, because
    // the scheduler resolves the name inside a directory and must never be handed a path.
    if let Some(Some(probe)) = &body.probe {
        probe.validate().map_err(AppError::BadRequest)?;
    }
    // And the gate's, which refuse a bar nothing can meet — the one bad value here that costs the
    // child every day until somebody notices, rather than costing a number.
    if let Some(Some(gate)) = &body.gate {
        gate.validate().map_err(AppError::BadRequest)?;
    }
    let (enabled, minutes, ceiling) = (body.enabled, body.minutes, body.daily_cap_mins);
    let tiers = body.tiers;
    let probe_field = body.probe;
    let gate_field = body.gate;
    let remind = body.remind_every_check;
    // Cap check + upsert under one write guard, the shape `save_routine` uses and for the same
    // reason. **Reconfiguring a provider that already exists is always allowed** — only a new
    // name can hit the cap. Without that, a parent sitting at the ceiling could not turn an
    // integration off, and the cap meant to bound the file would instead freeze it.
    try_update_config(&state, |c| {
        if !c.providers.contains_key(&name) && c.providers.len() >= crate::config::MAX_PROVIDERS {
            return Err(AppError::BadRequest(format!(
                "too many integrations (limit {}); remove one first",
                crate::config::MAX_PROVIDERS
            )));
        }
        // Resolved here rather than before the guard, because "what it had" is only true while
        // holding it. See `ProviderBody::daily_cap_mins` for why absent is not a clear.
        let daily_cap_mins = match ceiling {
            Some(explicit) => explicit,
            None => c
                .providers
                .get(&name)
                .and_then(|existing| existing.daily_cap_mins),
        };
        let tiers = match &tiers {
            Some(replacement) => replacement.clone(),
            None => c
                .providers
                .get(&name)
                .map(|existing| existing.tiers.clone())
                .unwrap_or_default(),
        };
        c.providers.insert(
            name.clone(),
            crate::config::Provider {
                enabled,
                minutes,
                daily_cap_mins,
                tiers,
                probe: match &probe_field {
                    Some(explicit) => explicit.clone(),
                    None => c
                        .providers
                        .get(&name)
                        .and_then(|existing| existing.probe.clone()),
                },
                gate: match &gate_field {
                    Some(explicit) => explicit.clone(),
                    None => c
                        .providers
                        .get(&name)
                        .and_then(|existing| existing.gate.clone()),
                },
                remind_every_check: match remind {
                    Some(explicit) => explicit,
                    None => c
                        .providers
                        .get(&name)
                        .is_some_and(|existing| existing.remind_every_check),
                },
            },
        );
        Ok(())
    })
    .await?;
    // The probe is named on the line when this request set one: a program that will run as
    // the child is the one part of a provider's configuration an audit reader has to be able to
    // see was chosen, and by whom. Absent otherwise, so every other line keeps its shape.
    let mut line = json!({ "name": name, "enabled": body.enabled, "minutes": body.minutes });
    if let Some(Some(probe)) = &probe_field {
        line["probe"] = json!(probe.exe);
    }
    state.audit.record("provider_configured", line);
    Ok(Json(json!({ "ok": true })))
}

/// `POST /api/providers/{name}/delete` → uninstall an integration.
///
/// The counterpart routines have had all along, and not optional once a cap exists: with a
/// ceiling and no removal the twelfth install is permanent. Disabling was the only lever before
/// this, and a disabled provider still occupies a slot and still ships its name and its reward to
/// every dashboard that reads the registry.
///
/// **The day latch deliberately survives.** `config.earned` is not touched here. Clearing it
/// would make delete-then-reinstall a two-request bypass of the once-per-source-per-day rule that
/// [`extra_time`] exists to hold — and the caller who can reach this route is exactly the caller
/// who would push the second grant. The orphaned entry is harmless: it is only ever compared
/// against today, and the next successful grant from any source prunes every entry from another
/// day.
///
/// Idempotent, like `delete_routine`: removing a name that is not installed answers `ok`. Two
/// dashboards racing, or a parent pressing twice, is not a condition worth reporting. The name is
/// still validated, so this cannot write an arbitrary path segment into the audit log.
pub async fn delete_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, AppError> {
    if !valid_provider_name(&name) {
        return Err(AppError::BadRequest(format!(
            "provider name must be 1-{MAX_SOURCE_LEN} characters of a-z, 0-9, _ or - \
             (and not 'parent')"
        )));
    }
    update_config(&state, |c| {
        c.providers.remove(&name);
    })
    .await?;
    // **Uninstalling has to reach the credential, not only the entry.** Before this, removing a
    // provider refused its next grant and left the device it was paired with reading
    // `/api/usage/today` until the absolute session cap expired — the child's budget, per-app
    // usage and window titles, to an app the parent had just disconnected. The two were separate
    // objects sharing a name; this is what joins them.
    //
    // After the config write rather than inside it: `update_config` holds the config lock and
    // persists off the runtime, and revocation touches a different store. Sequencing them means
    // neither waits on the other, and the order is the safe one — a crash between the two leaves
    // the provider gone and its session live, which is the state that already existed and is
    // refused by `require_auth` anyway once the entry is missing.
    let revoked = crate::auth::revoke_integration_sessions(&state.sessions, &name);
    // And the credential the probe ran with, for the same reason the pairing goes: an uninstalled
    // provider must hold nothing that could act on the child's behalf. Best effort — a file that
    // cannot be removed is logged and the uninstall still stands, since the provider it belonged
    // to is already gone from the registry and nothing runs a probe for a provider that is not
    // in it.
    let forgotten = {
        let provider = name.clone();
        let dir = crate::config::data_paths().dir;
        match spawn(move || crate::probe::delete_secret(&dir, &provider)).await? {
            Ok(forgotten) => forgotten,
            Err(e) => {
                tracing::warn!(provider = %name, error = %e, "could not remove the provider's secret");
                false
            }
        }
    };
    state.audit.record(
        "provider_removed",
        json!({ "name": name, "sessions_revoked": revoked, "secret_forgotten": forgotten }),
    );
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct PairProviderBody {
    /// The parent's password, re-entered for this one action. See the handler.
    password: String,
}

/// `POST /api/providers/{name}/pair` → mint a one-time pairing link for an installed integration.
///
/// **Why this route exists.** `pairing::mint` had exactly one caller before it — `nestwatch pair`,
/// which calls [`crate::install::ensure_elevated`] first. So a parent installed and configured an
/// integration from their phone and then had to walk to the child's PC and open an administrator
/// console to finish. That step is the reason the feature goes unused, and `O92`'s revocation plus
/// the Integrations card's device list are what made adding this safe to do: mint and revoke now
/// live on the same card, so a credential created here is visible and endable in the same place.
///
/// **The elevation check it bypasses was never a decision about credentials.** Its own comment
/// records why it is there — minting writes into the ACL-locked data dir, so the *CLI* needs
/// elevation the way `install` does. This service already runs as SYSTEM and can write that file.
/// There was no standing policy that creating a credential requires physical access; there was a
/// user-mode process that could not reach a file.
///
/// **What is a real trade, and what replaces it.** `pairing`'s module doc states the model the
/// console gave: the token is printed on a screen in the child's house, so "the exposure window is
/// while the parent is standing at the machine, and it closes the instant they scan". Minting here
/// trades that for an authentication model, and it cannot be narrowed back with a LAN check —
/// `security::require_lan_peer` is on the outer router, and `docs/REMOTE-ACCESS.md` is explicit
/// that remote access works by terminating a tunnel *inside* the LAN, so a remote parent is
/// indistinguishable from a local one by design. So the bound is **step-up authentication**: the
/// password is re-entered for this action alone, which is what GitHub requires before it will
/// create a token. Mirrors [`change_password`]'s check exactly, including auditing the refusal.
///
/// The minted credential is strictly weaker per request than the session that asked for it — a
/// dashboard session already reaches `POST /api/extra-time` at up to
/// [`MAX_REQUEST_MINUTES`] and may repeat — but it is *durable* in a way that session is not, which
/// is the whole reason the step-up is here rather than the route being open to any live session.
///
/// **The token is returned in a response body and never in a URL**, and the QR is inlined rather
/// than served from a second route, because a route that rendered the code would need the token as
/// a parameter — putting a live credential in a request line, a proxy log and a browser history.
///
/// Installed, not *enabled*: pairing a switched-off integration is a legitimate order of
/// operations (set it up, switch it on later), and the credential simply grants nothing until the
/// toggle moves — which is exactly what disable is documented to mean.
pub async fn pair_provider(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<PairProviderBody>,
) -> Result<Json<Value>, AppError> {
    if !valid_provider_name(&name) {
        return Err(AppError::BadRequest(format!(
            "provider name must be 1-{MAX_SOURCE_LEN} characters of a-z, 0-9, _ or -"
        )));
    }
    // Checked before the password so a typo does not cost an Argon2 verification, and it leaks
    // nothing: a dashboard session can already list the registry from `GET /api/providers`.
    let (installed, port, current_hash) = {
        let cfg = crate::state::recover_read(&state.config);
        (
            cfg.providers.contains_key(&name),
            cfg.port,
            cfg.password_hash.clone(),
        )
    };
    if !installed {
        // The wording `provider_authority` uses, so a client classifies this the same way it
        // classifies a refused grant or a refused read.
        return Err(AppError::BadRequest(format!(
            "no '{name}' integration is installed"
        )));
    }

    let candidate = body.password;
    let ok = spawn(move || crate::auth::verify_password(&candidate, &current_hash)).await?;
    if !ok {
        state
            .audit
            .record("pairing_mint_refused", json!({ "source": name }));
        return Err(AppError::Unauthorized);
    }

    // One hop to the blocking pool for all of it: minting writes a file, the fingerprint is a
    // read, and enumerating reachable hosts touches the network interfaces.
    let source = name.clone();
    let minted = spawn(move || {
        let paths = crate::config::data_paths();
        // The same list `print_access_block` shows, and the first entry for the same reason: the
        // QR is for a phone on the house network, not for whatever address this parent's browser
        // happens to have reached us on — which may be a tunnel the phone cannot use.
        //
        // **Checked before minting, not after.** `print_access_block` returns here without
        // minting, and this has to make the same choice for a second reason it does not have: a
        // token is one-use and expires on a timer, so minting one we cannot put a usable address
        // into would spend the parent's pairing on a link nothing can redeem. Falling back to
        // `localhost` — which this did — encodes an address that resolves on the child's PC and
        // nowhere else, so the QR scans, the phone fails to connect, and nothing says why.
        let hosts = crate::cert::reachable_hosts();
        let crate::pairing::PairingAddress::Advertise(host) = crate::pairing::address_for(&hosts)
        else {
            return anyhow::Ok(None);
        };
        let token = crate::pairing::mint(
            &paths.pairing,
            crate::pairing::Scope::Integration { source },
        )
        .map_err(|e| e.context("minting a pairing token"))?;
        let fingerprint = crate::cert::read_fingerprint(&paths.cert).ok();
        // Both forms from the one function that defines them, which is what keeps this handler and
        // the install console from disagreeing about what a pairing link is.
        let (scanned, typed) =
            crate::pairing::link_forms(host, port, &token, fingerprint.as_deref());
        let qr = crate::pairing::qr_svg(&scanned);
        anyhow::Ok(Some((token, typed, qr)))
    })
    .await?
    .map_err(AppError::Internal)?;
    // A `400` rather than a `500`: the request was well-formed and the server is healthy — the
    // house network is the thing that is not ready, and the parent is the one who can fix it. That
    // is also why this message reaches them at all, where `AppError::Internal` would render as
    // "internal server error" and name nothing they could act on.
    let Some((token, url, qr)) = minted else {
        return Err(AppError::BadRequest(
            "this PC has no network address right now, so a pairing link would point nowhere — \
             put it back on the home Wi-Fi and try again"
                .to_string(),
        ));
    };

    // **The event records that a credential was made, never which one.** The audit log is readable
    // by every dashboard session and is carried out of the machine by `/api/export`; a token in it
    // would outlive its fifteen-minute window in the one place nothing expires.
    state
        .audit
        .record("pairing_minted", json!({ "source": name }));

    Ok(Json(json!({
        "token": token,
        "url": url,
        "expires_in_secs": crate::pairing::TTL_SECS,
        "qr_svg": qr,
    })))
}

/// `GET /api/usage/today` → today's live screen-time tally: minutes used/remaining against the
/// effective budget (base + granted extra) plus per-app usage for apps that have a limit. The
/// numbers come from the enforcer's persisted sidecar (up to one 30s tick behind live).
///
/// **That is the answer a dashboard gets.** An integration-scoped caller reads back only
/// [`crate::auth::INTEGRATION_USAGE_FIELDS`] — the grant it just pushed, and not the child's day.
pub async fn usage_today(
    State(state): State<AppState>,
    scope: axum::Extension<crate::pairing::Scope>,
) -> Result<Json<Value>, AppError> {
    let today = crate::config::today();
    let (rules, adjustments, active_routine, own_gate, app_extra) = {
        let cfg = crate::state::recover_read(&state.config);
        let at = crate::clock::now();
        let (rules, adjustments) = rules_for_today(&cfg, &state.probe_status, at, today);
        (
            rules,
            adjustments,
            cfg.active_routine_at(at).map(str::to_string),
            // An integration's own gate, for the read-back below — from the same guard, so it
            // agrees with the ceiling above about what the ledger said.
            match &*scope {
                crate::pairing::Scope::Integration { source } => cfg.gate_read_back(source, today),
                crate::pairing::Scope::Dashboard => None,
            },
            cfg.app_extra.clone(),
        )
    };
    // One hop to the blocking pool for both file reads, not two. The certificate check is a
    // single `stat` (the mtime proxy `cert::days_until_expiry` uses), so pairing it with the tally
    // load costs nothing extra and keeps the disk work off the runtime.
    let (usage, cert_days_left) = spawn(move || {
        (
            crate::rules::Usage::load_for_today(today),
            crate::cert::days_until_expiry(&crate::config::data_paths().cert),
        )
    })
    .await?;
    // Read the enforcer heartbeat here rather than inside the summary: it touches process
    // globals and the system clock, and keeping it at the edge is what lets `today_summary`
    // be tested in full. The certificate is at the edge for the same reason — it is a file.
    let enforcer_age_secs = crate::heartbeat::worst_age_secs();
    let mut summary = crate::rules::today_summary(
        &rules,
        today,
        adjustments,
        &usage,
        enforcer_age_secs,
        cert_days_left,
        active_routine.as_deref(),
    );
    mark_todays_raises(&mut summary, &app_extra, today);
    // `F2`: an integration reads back its own grant, so it is answered with its own grant. The
    // whole day goes only to a session entitled to the whole day. See
    // [`crate::auth::INTEGRATION_USAGE_FIELDS`] for why the list is one field and how that was
    // checked against the consumer rather than assumed.
    //
    // Beside that one field, an integration whose provider has a gate reads `gate` — its own gate,
    // which `extra_mins` cannot show (see `Config::gate_read_back`). Added here rather than to the
    // summary because it is about the caller, and the summary is about the child.
    Ok(Json(match &*scope {
        crate::pairing::Scope::Dashboard => summary,
        crate::pairing::Scope::Integration { .. } => {
            let mut narrowed = crate::auth::usage_for_integration(&summary);
            if let Some(gate) = own_gate {
                narrowed["gate"] = json!(gate);
            }
            narrowed
        }
    }))
}

/// `GET /status` → the child's own screen-time figures, for the `/ask` page.
///
/// **Unauthenticated** (LAN-gated like the rest of the child surface) and deliberately narrow:
/// only the totals the child is already entitled to know — how long they've been on and how much
/// is left. It exposes no blocklist, no per-app limits, no app groups, no curfew window, no
/// request queue, and nothing about *why* a limit exists, so it can't be used to map the rules
/// and plan around them.
///
/// Why it exists: without it the child's only way to answer "how much time do I have?" is to
/// interrupt the parent, which is exactly the interruption the request queue is meant to remove.
/// A child who can see the number is also far less likely to feel ambushed by a lock.
///
/// Throttled like its siblings: every call does a file read + JSON parse on the blocking pool
/// (shared with screenshots and config writes), and this is a route the child is deliberately
/// pointed at — an unthrottled `setInterval(()=>fetch('/status'))` would let them make the
/// parent's dashboard unresponsive on demand. The `/ask` page polls once a minute, so the
/// allowance is generous.
pub async fn child_status(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
) -> Result<Json<Value>, AppError> {
    state
        .status_limiter
        .count_and_check(peer.ip(), std::time::Instant::now())?;
    let today = crate::config::today();
    // Only the two numbers, computed under the guard — cloning `Rules` here would deep-copy the
    // blocklist, app limits and groups just to read a budget off them.
    let (enabled, budget, language) = {
        let cfg = crate::state::recover_read(&state.config);
        let extra = cfg.extra.for_day(today);
        // The child is told the limit that is actually being enforced right now, for the same
        // reason the dashboard is. `rules_in_force` borrows on a day with no per-app raise, so
        // this usually reads two numbers off the config without deep-copying the blocklist and
        // app limits.
        let rules = cfg.rules_in_force(crate::clock::now(), today);
        (
            rules.enabled,
            rules.effective_budget_mins(
                today,
                crate::rules::Adjustments::new(
                    extra,
                    crate::probe::live_gate_cap(&cfg, &state.probe_status, today),
                ),
            ),
            cfg.language,
        )
    };
    let usage = spawn(move || crate::rules::Usage::load_for_today(today)).await?;
    // Onto the blocking pool for the same reason `usage` above is, and the same reason
    // `list_time_requests` spawns its `pending()`: `latest()` reads and parses the whole
    // time-request JSONL synchronously. This handler is the child's page polling once a minute
    // with no session, so leaving it inline parks a tokio worker on file I/O on the one route
    // anybody on the LAN can call without authenticating.
    let requests = state.time_requests.clone();
    let request = spawn(move || requests.latest(crate::clock::now())).await?;

    // The child's own last week, and how often they were watched. Both onto the blocking pool for
    // the same reason as the two reads above, and in one hop rather than two so this handler still
    // costs a single trip off the reactor.
    //
    // `RECENT_DAYS` completed days, totals only. Nothing here names an app: `recent_totals`
    // returns a type with no room for one, because this endpoint needs no session and anyone on
    // the home network can open the page it feeds.
    //
    // The view count is the durable half of a claim this product already makes in the moment —
    // Windows draws a border around the screen while it is being captured, so the child can see a
    // look happening. What they could not see was that it happened at all once the border went
    // away. Counts, never times: a list of times is a timetable to plan around, and this is a page
    // the adversary in the threat model can open. Nothing is lost by aggregating, because the
    // live signal was never this endpoint's to give — the border already gives it.
    let screentime = state.screentime.clone();
    let usage_log = state.usage.clone();
    let audit = state.audit.clone();
    let offset = *crate::clock::now().offset();
    let (recent_days, watched_today) = spawn(move || {
        let rows = crate::screentime::history_rows(&screentime, &usage_log);
        (
            crate::screentime::recent_totals(&rows, today, RECENT_DAYS),
            audit.views_on(today, offset),
        )
    })
    .await?;

    // Clamped, via the shared helper — `as u32` here used to wrap a corrupt tally to a small
    // number, telling the child they had plenty of time left.
    let remaining = usage.remaining_mins(budget).unwrap_or(0);
    let used = usage.used_mins();
    Ok(Json(json!({
        // `false` when enforcement is paused or no budget applies today — the page then says
        // "no limit today" rather than showing a meaningless 0.
        "limited": enabled && budget > 0,
        "budget_mins": budget,
        "used_mins": used,
        "remaining_mins": remaining,
        // What became of the child's newest request. `null` when they have never asked. This is
        // the only channel by which a *denial* ever reaches them — before it existed, denied and
        // ignored looked identical from this page.
        // A request the child made is their own data, not a rule — which is why it may be here at
        // all. Bedtime deliberately is NOT: `child_status_is_unauthenticated_and_leaks_no_rules`
        // forbids `curfew` on this endpoint, because a schedule handed to the child is a map for
        // planning around it. Showing "screen off at 21:00" here would be friendlier and was
        // written and then reverted; it is a change to that stated principle, not an addition to
        // it, so it needs deciding rather than slipping in beside an unrelated fix. The child is
        // still warned — the enforcer puts a countdown on their desktop at 15, 5 and 1 minutes.
        "request": request,
        // Which strings this page should render. Not negotiated from `Accept-Language`: that is set
        // in the child's own browser, and the child does not get to choose the language of the
        // notice telling them what is being watched.
        "language": language.tag(),
        // The child's own completed days, oldest first, `minutes: null` where nothing was measured.
        "recent_days": recent_days,
        // How many times a parent viewed this screen today. Views only — a kill or a lock is not
        // a look, and the child saw those happen anyway.
        "watched_today": watched_today,
    })))
}

/// How many completed days the child's own page shows.
///
/// A fixed week, not the parent's choice of day, week or month. The purpose here is different: the
/// parent's report is for spotting a change, and the child's is for recognising their own pattern,
/// which a week does and a quarter buries. It is also the number that fits on a phone under the
/// figure that page exists to answer, without turning a one-question page into a second dashboard.
const RECENT_DAYS: u32 = 7;

/// `GET /api/rules` → the current usage rules (budget, blocklist, per-app limits).
pub async fn get_rules(State(state): State<AppState>) -> Json<crate::rules::Rules> {
    Json(crate::state::recover_read(&state.config).rules.clone())
}

/// `POST /api/rules` → validate, persist, and hot-apply new usage rules.
///
/// Answers with what the parent needs in order to know whether the save does what it looks like:
/// `routine`, the scheduled routine in force now, whose limits apply instead of these until it
/// ends (`null` when none is), and `gained_mins`, the most time any limit gained
/// ([`crate::rules::Rules::minutes_gained`]), after which the dashboard says what still closes.
pub async fn set_rules(
    State(state): State<AppState>,
    Json(new_rules): Json<crate::rules::Rules>,
) -> Result<Json<Value>, AppError> {
    new_rules.validate().map_err(AppError::BadRequest)?;
    let audit_fields = json!({
        "daily_budget_mins": new_rules.daily_budget_mins,
        "blocklist_count": new_rules.blocklist.len(),
        "app_limits_count": new_rules.app_limits.len(),
        "budget_action": new_rules.budget_action,
    });
    let weekday = chrono::Datelike::weekday(&crate::config::today());
    let mut gained = 0;
    let mut routine = None;
    update_config(&state, |c| {
        gained = new_rules.minutes_gained(&c.rules, weekday);
        c.rules = new_rules;
        routine = c.active_routine_at(crate::clock::now()).map(str::to_string);
    })
    .await?;
    state.audit.record("rules_change", audit_fields);
    Ok(Json(
        json!({ "ok": true, "routine": routine, "gained_mins": gained }),
    ))
}

/// `POST /api/rules/preview` → what saving these rules would do to today, without saving them.
///
/// **The question a save cannot answer for itself.** Lowering the limit below what has already
/// been used puts today over the moment the save lands, and the enforcer then acts after its
/// grace — with none of the 15, 5 and 1-minute warnings the README promises, because there was
/// never a moment when fifteen minutes were left. The parent making that change on a phone had no
/// way to see it coming; the child had no warning at all. So the dashboard asks this first, and
/// asks the parent to confirm when the answer is that saving will do it.
///
/// Answered as the enforcer would answer it, not approximately: the rules compared are each
/// config's `rules_in_force` now — the candidate swapped into a copy of the config, so a scheduled
/// routine in force still decides today, pausing the everyday rules still switches the routine off
/// with them, and a limit raised for today keeps its raise — against the same adjustments
/// `usage_today` shows and the tally the enforcer keeps. `was_over` is the same question for the
/// rules as they stand: when today is already over, the save is not what does it.
///
/// Advisory by construction. It writes nothing, and the dashboard saves anyway if this fails, so
/// it can never be the reason a parent's change does not land.
pub async fn preview_rules(
    State(state): State<AppState>,
    Json(candidate): Json<crate::rules::Rules>,
) -> Result<Json<Value>, AppError> {
    candidate.validate().map_err(AppError::BadRequest)?;
    let today = crate::config::today();
    let (now_rules, saved_rules, adjustments, spared) = {
        let cfg = crate::state::recover_read(&state.config);
        let at = crate::clock::now();
        let adjustments = crate::rules::Adjustments::new(
            cfg.extra.for_day(today),
            crate::probe::live_gate_cap(&cfg, &state.probe_status, today),
        );
        let mut saved = cfg.clone();
        saved.rules = candidate;
        (
            cfg.rules_in_force(at, today).into_owned(),
            saved.rules_in_force(at, today).into_owned(),
            adjustments,
            crate::rules::check_programs(&cfg),
        )
    };
    let usage = spawn(move || crate::rules::Usage::load_for_today(today)).await?;
    Ok(Json(json!({
        "used_mins": usage.used_mins(),
        "budget_mins": saved_rules.effective_budget_mins(today, adjustments),
        "over": saved_rules.spent_today(today, adjustments, &usage),
        "was_over": now_rules.spent_today(today, adjustments, &usage),
        "action": saved_rules.budget_action,
        "warn_secs": saved_rules.warn_secs,
        // Limits and groups the save leaves already used up, whose programs the enforcer then
        // closes with no warning: see `rules::spent_on_save`.
        "closes_now": crate::rules::spent_on_save(&now_rules, &saved_rules, &usage, &spared),
    })))
}

/// Body of `POST /api/rules/words-preview`: one group's words, or blocklist entries and per-app
/// limits, as typed. Either may be left out.
#[derive(Deserialize)]
pub struct WordsPreview {
    #[serde(default)]
    words: Vec<String>,
    /// Names as the blocklist and the per-app limits take them, `*` patterns included
    /// (`words::app_name`).
    #[serde(default)]
    names: Vec<String>,
}

/// `POST /api/rules/words-preview` → which of the child's running programs these words would match.
///
/// What the dashboard shows under a group's words, so that a word broad enough to reach something
/// unexpected is visible **before** it closes anything (`docs/WORDS-IN-GROUPS.md`). Answered by the
/// enforcer's own rule — `words::preview` over `SystemControl::child_processes`, sparing the same
/// check programs — so it cannot list a program the rule would leave alone.
///
/// `programs` is `null` when the owner lookup fails: unknown, not "nothing matches", which is the
/// answer a parent would act on. Checked exactly as a save checks a group's words
/// (`words::check`), and it writes nothing.
pub async fn preview_words(
    State(state): State<AppState>,
    Json(body): Json<WordsPreview>,
) -> Result<Json<Value>, AppError> {
    crate::words::check(&body.words).map_err(AppError::BadRequest)?;
    if body.names.len() > crate::rules::MAX_RULE_ENTRIES {
        return Err(AppError::BadRequest(format!(
            "at most {} entries per list",
            crate::rules::MAX_RULE_ENTRIES
        )));
    }
    for name in &body.names {
        crate::words::app_name(name)
            .map_err(|problem| AppError::BadRequest(problem.message(name.trim())))?;
    }
    let spared = crate::rules::check_programs(&crate::state::recover_read(&state.config));
    let control = state.control.clone();
    let snapshot = spawn(move || control.child_processes()).await?;
    let programs = snapshot.ok().map(|child| {
        let mut reached = crate::words::preview(&body.words, &child, &spared);
        reached.extend(crate::words::preview_names(&body.names, &child, &spared));
        reached.sort();
        reached.dedup();
        reached
    });
    Ok(Json(json!({ "programs": programs })))
}

/// `GET /api/policy` → this install's household settings, as a downloadable file.
///
/// The companion to `GET /api/export`, and the half that was missing. That one takes the *history*
/// off the machine; this takes the *setup*. Between them a parent can rebuild the PC, or set up a
/// second one, without re-entering every curfew window and per-app limit by hand — which until now
/// was the only option, because `config.json` sits in an ACL-locked directory reachable from an
/// elevated console on the child's PC and nowhere else.
///
/// `Content-Disposition: attachment` and a plain `<a download>` link on the dashboard, exactly as
/// `export` does: the session cookie rides along on a same-origin navigation, so there is no blob
/// handling and no JavaScript that can fail silently.
///
/// What is left out — the password hash, the port, the certificate's names, today's granted bonus
/// minutes, and both halves of the trusted-clock anchor — is documented on
/// [`crate::config::Policy`], because the exclusions are the design rather than an oversight.
pub async fn get_policy(State(state): State<AppState>) -> Result<Response, AppError> {
    let policy = crate::state::recover_read(&state.config).policy();
    let today = crate::config::today();

    state.audit.record(
        "policy_exported",
        json!({ "routines": policy.routines.len() }),
    );

    let body = json!({
        "nestwatch_version": crate::VERSION,
        "exported_on": today.to_string(),
        // Said in the file rather than only in the docs, because the file is what outlives both —
        // the same reason `export`'s manifest carries its note.
        "note": "Household settings only. Deliberately excludes the password, the port, the \
    certificate, today's granted minutes and the trusted-clock anchor: those describe one machine, and \
    restoring another machine's clock anchor would silently weaken curfew enforcement.",
        "policy": policy,
    });

    let filename = format!("nestwatch-settings-{today}.json");
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{filename}\""),
            ),
        ],
        Json(body),
    )
        .into_response())
}

/// The uploaded document. Accepts what [`get_policy`] produced, and little else.
///
/// `policy` is required, so an unrelated JSON file is refused by serde with a message naming the
/// missing field rather than being read as an empty policy — which would wipe the household's
/// settings and report success. `nestwatch_version` is optional and advisory; see [`set_policy`].
#[derive(Deserialize)]
pub struct PolicyImport {
    #[serde(default)]
    nestwatch_version: Option<String>,
    policy: crate::config::Policy,
}

/// `POST /api/policy` → replace the household settings from an exported document.
///
/// Validated as a whole before any of it is applied, through the **same** `validate` calls the
/// live editors use — see [`crate::config::Policy::validate`]. All-or-nothing: a partial restore
/// would leave a household with some of yesterday's settings and some of today's, which is a state
/// nobody chose and no screen displays.
///
/// # The version is reported, not enforced
///
/// A document from a *newer* build may contain settings this one has no field for, and serde drops
/// them silently — the quiet failure this codebase exists to avoid. The honest fix is not to refuse
/// the import (a parent restoring a backup after a downgrade has a real problem and refusing does
/// not solve it) but to say so: the response carries a `warning` naming both versions, and the
/// dashboard shows it. Refusing outright would also mean this endpoint needed a semver comparison,
/// which is a second implementation of something `app.js` already owns for the update check.
pub async fn set_policy(
    State(state): State<AppState>,
    Json(body): Json<PolicyImport>,
) -> Result<Json<Value>, AppError> {
    body.policy.validate().map_err(AppError::BadRequest)?;

    let warning = match body.nestwatch_version.as_deref() {
        Some(v) if v != crate::VERSION => Some(format!(
            "this file was exported by Nestwatch {v} and you are running {}. It was applied, but              any setting that version has and this one does not was not carried over.",
            crate::VERSION
        )),
        _ => None,
    };

    let audit_fields = json!({
        "from_version": body.nestwatch_version,
        "routines": body.policy.routines.len(),
        "curfew_enabled": body.policy.curfew.enabled,
        "daily_budget_mins": body.policy.rules.daily_budget_mins,
    });
    update_config(&state, move |c| c.apply_policy(body.policy)).await?;
    // One line for the whole restore rather than one per section: it is a single parent action,
    // and four rows would say it happened four times.
    state.audit.record("policy_imported", audit_fields);

    Ok(Json(json!({ "ok": true, "warning": warning })))
}

#[derive(Deserialize)]
pub struct SaveRoutineBody {
    name: String,
    rules: crate::rules::Rules,
    /// When this routine applies by itself. Absent on requests from any client that predates
    /// schedules, which `#[serde(default)]` turns into "manual only" — the behaviour those
    /// clients already expect — rather than a deserialisation error.
    #[serde(default)]
    schedule: Vec<crate::curfew::Window>,
}

/// `GET /api/routines` → the saved routines (newest-last, as stored): name, schedule, and
/// whether that schedule is what is running right now.
///
/// This returned bare names until routines gained schedules. Widening it is safe in a way that
/// widening `usage/today` was not: the Android client deliberately does not read this endpoint —
/// `nestwatch-mobile`'s `PLAN.md` §5 keeps rules, routines and curfew in the browser because they
/// are configuration — and no golden file pins it. The dashboard is the only consumer.
///
/// `active_now` is computed here rather than left to the client so that the badge on the card and
/// the budget on the Today card are answers from the same [`Config::active_routine_at`] call at
/// the same instant, instead of two clocks that disagree at 18:00:00.
pub async fn list_routines(State(state): State<AppState>) -> Json<Vec<Value>> {
    let cfg = crate::state::recover_read(&state.config);
    let active = cfg.active_routine_at(crate::clock::now());
    let out = cfg
        .routines
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "schedule": r.schedule,
                "active_now": active == Some(r.name.as_str()),
            })
        })
        .collect();
    Json(out)
}

/// `POST /api/routines` → save (upsert) a named preset of the given rules.
pub async fn save_routine(
    State(state): State<AppState>,
    Json(body): Json<SaveRoutineBody>,
) -> Result<Json<Value>, AppError> {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.chars().count() > crate::config::MAX_ROUTINE_NAME {
        return Err(AppError::BadRequest("invalid routine name".into()));
    }
    body.rules.validate().map_err(AppError::BadRequest)?;
    if body.schedule.len() > crate::config::MAX_SCHEDULE_WINDOWS {
        return Err(AppError::BadRequest(format!(
            "a routine may have at most {} scheduled windows",
            crate::config::MAX_SCHEDULE_WINDOWS
        )));
    }
    crate::curfew::validate_windows(&body.schedule).map_err(AppError::BadRequest)?;
    let schedule = body.schedule;
    let mut rules = body.rules;
    // The pause toggle is never a property of a routine. `apply_routine` has always overwritten
    // this flag with the live pause state, so whatever a client sends here has never meant
    // anything — but `Config::rules_in_force` now hands a scheduled routine's rules straight to
    // the enforcer, where a stored `false` would stand enforcement down every time the window
    // opened. Normalising on the way in is what lets that function return a borrow and still be
    // correct.
    rules.enabled = true;

    // Cap check + upsert under a single write guard (no TOCTOU between checking the count and
    // pushing). Updating an existing routine is always allowed; only a brand-new one can hit the
    // cap, and it is rejected before anything is pushed, so the `Err` path leaves config
    // untouched as `try_update_config` requires.
    try_update_config(&state, |cfg| {
        match cfg.routines.iter_mut().find(|r| r.name == name) {
            Some(existing) => {
                existing.rules = rules;
                existing.schedule = schedule;
            }
            None => {
                if cfg.routines.len() >= crate::config::MAX_ROUTINES {
                    return Err(AppError::BadRequest("too many routines".into()));
                }
                cfg.routines.push(crate::config::Routine {
                    name: name.clone(),
                    rules,
                    schedule,
                });
            }
        }
        Ok(())
    })
    .await?;
    state.audit.record("routine_saved", json!({ "name": name }));
    Ok(Json(json!({ "ok": true })))
}

/// `POST /api/routines/{name}/apply` → copy the routine's rules into the live rules (hot-applied
/// by the enforcer next tick).
pub async fn apply_routine(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, AppError> {
    let rules = crate::state::recover_read(&state.config)
        .routines
        .iter()
        .find(|r| r.name == name)
        .map(|r| r.rules.clone());
    let Some(rules) = rules else {
        return Err(AppError::BadRequest("no such routine".into()));
    };
    // Apply the routine's rule *content* but preserve the current pause state: the enforcing/paused
    // toggle is a temporary override, not something a "Homework"/"Weekend" preset should flip.
    update_config(&state, |c| {
        let paused = !c.rules.enabled;
        c.rules = rules;
        c.rules.enabled = !paused;
    })
    .await?;
    state
        .audit
        .record("routine_applied", json!({ "name": name }));
    Ok(Json(json!({ "ok": true })))
}

/// `POST /api/routines/{name}/delete` → remove a saved routine (does not touch the live rules).
pub async fn delete_routine(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, AppError> {
    update_config(&state, |c| c.routines.retain(|r| r.name != name)).await?;
    state
        .audit
        .record("routine_deleted", json!({ "name": name }));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct TimeReqBody {
    minutes: u32,
    #[serde(default)]
    reason: String,
}

/// `POST /time-request` — the child asks for extra minutes. **Unauthenticated** (the child
/// isn't logged in) but LAN-gated (outer router → `require_lan_peer`) and per-IP rate-limited.
///
/// `queued` says whether the request joined the queue. It used to answer `{ok:true}` either way, so
/// as to say nothing about the queue, and a child whose request had been dropped read *Sent* and
/// waited for an answer that could not come. What it gives away is that the queue is full.
pub async fn time_request(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<TimeReqBody>,
) -> Result<Json<Value>, AppError> {
    let ip = peer.ip();
    state
        .time_req_limiter
        .count_and_check(ip, std::time::Instant::now())?;
    require_minutes(body.minutes, MAX_REQUEST_MINUTES)?;
    let requests = state.time_requests.clone();
    let accepted =
        spawn(move || requests.submit(body.minutes, &body.reason, crate::clock::now())).await?;
    // Only audit a submission that actually joined the queue. Recording rejections too made
    // audit volume a function of request volume from an unauthenticated caller: once the cap is
    // full every further attempt still wrote a line, so a loop at the throttle's 5/min appended
    // indefinitely and eventually rolled the log (and its single backup) off disk. Accepted
    // submissions are capped at MAX_PENDING until the parent resolves one, so this bounds audit
    // growth to parent actions. Fourth site of this defect — see `login`, `pair`, `logout`.
    if accepted.is_some() {
        state.audit.record(
            "time_request_submitted",
            json!({ "src_ip": ip, "minutes": body.minutes }),
        );
        // The reason `/api/events` exists: a child is now waiting on a person, and without this
        // that person finds out at their next minute boundary.
        notify(&state, "requests");
    }
    Ok(Json(json!({ "ok": true, "queued": accepted.is_some() })))
}

/// `GET /api/time-requests` → today's pending requests, newest first (parent-facing).
pub async fn list_time_requests(
    State(state): State<AppState>,
) -> Result<Json<Vec<PendingRequest>>, AppError> {
    let requests = state.time_requests.clone();
    let pending = spawn(move || requests.pending(crate::clock::now())).await?;
    Ok(Json(pending))
}

#[derive(Deserialize)]
pub struct ApproveBody {
    minutes: Option<u32>,
}

/// `POST /api/time-requests/{id}/approve` → grant minutes to today's budget: as many as the body
/// says, or as many as were asked for.
///
/// The body is optional because the phone app sends none, and neither does a dashboard page that was
/// open before the update. Approving then means what it always meant.
pub async fn approve_time_request(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ApproveBody>>,
) -> Result<Json<Value>, AppError> {
    let given = body.and_then(|Json(body)| body.minutes);
    // Before the request is answered, so a refused amount leaves it waiting.
    if let Some(minutes) = given {
        require_minutes(minutes, MAX_REQUEST_MINUTES)?;
    }
    let requests = state.time_requests.clone();
    let resolved = spawn(move || requests.approve(&id, given, crate::clock::now())).await?;
    let Some(minutes) = resolved else {
        return Err(AppError::BadRequest("no such pending request".into()));
    };

    // Add the minutes to today's grant (the reset-if-not-today rule lives in DailyGrant).
    let today = crate::config::today();
    update_config(&state, |c| c.extra.add(today, minutes)).await?;

    state
        .audit
        .record("time_request_approved", json!({ "minutes": minutes }));
    state.usage.record(
        "extra_time_granted",
        json!({ "minutes": minutes, "source": "request" }),
    );
    // Two panels moved: the queue lost a row and today's budget grew.
    notify(&state, "requests");
    notify(&state, "usage");
    Ok(Json(
        json!({ "ok": true, "minutes": minutes, "curfew_note": grant_shadowed_by_curfew(&state, minutes) }),
    ))
}

/// `POST /api/time-requests/{id}/deny` → reject a pending request.
pub async fn deny_time_request(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    let requests = state.time_requests.clone();
    if !spawn(move || requests.deny(&id, crate::clock::now())).await? {
        return Err(AppError::BadRequest("no such pending request".into()));
    }
    state.audit.record("time_request_denied", json!({}));
    notify(&state, "requests");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct IssueCodeBody {
    minutes: u32,
}

/// `POST /api/time-codes` → mint a single-use time code worth `minutes`, returned to the parent
/// to write down / hand to the child. Authenticated (parent-facing).
pub async fn issue_time_code(
    State(state): State<AppState>,
    Json(body): Json<IssueCodeBody>,
) -> Result<Json<Value>, AppError> {
    require_minutes(body.minutes, crate::timecode::MAX_CODE_MINUTES)?;
    let codes = state.time_codes.clone();
    let minutes = body.minutes;
    let code = spawn(move || codes.issue(minutes)).await?;
    let Some(code) = code else {
        return Err(AppError::BadRequest(format!(
            "at most {} codes can be active at once",
            crate::timecode::MAX_ACTIVE_CODES
        )));
    };
    // The code itself is a secret (it grants time), so it is NOT written to the audit log.
    state
        .audit
        .record("time_code_issued", json!({ "minutes": minutes }));
    Ok(Json(
        json!({ "ok": true, "code": code, "minutes": minutes }),
    ))
}

/// `GET /api/time-codes` → the active (unredeemed) codes, newest first. Authenticated.
pub async fn list_time_codes(
    State(state): State<AppState>,
) -> Result<Json<Vec<crate::timecode::ActiveCode>>, AppError> {
    let codes = state.time_codes.clone();
    let active = spawn(move || codes.active()).await?;
    Ok(Json(active))
}

#[derive(Deserialize)]
pub struct RedeemBody {
    code: String,
}

/// `POST /redeem-code` — the child cashes in a time code. **Unauthenticated** (the child isn't
/// logged in) but LAN-gated (outer router → `require_lan_peer`) and per-IP rate-limited.
///
/// **That rate limit is the primary defence, not a secondary one.** A code is six characters, so
/// the guessable space is about 1.07 billion; five attempts a minute is what turns that into
/// centuries. Loosening or removing the limiter therefore changes the security of time codes
/// directly, and `timecode::CODE_LEN` would have to be revisited with it — see that module's doc.
///
/// On a valid code the minutes are added to today's budget; the response reveals only whether it
/// worked (and how many minutes), never anything else.
pub async fn redeem_code(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<RedeemBody>,
) -> Result<Json<Value>, AppError> {
    state
        .code_limiter
        .count_and_check(peer.ip(), std::time::Instant::now())?;
    let codes = state.time_codes.clone();
    let input = body.code;
    let outcome = spawn(move || codes.redeem(&input)).await?;
    let crate::timecode::Redemption::Granted(minutes) = outcome else {
        // Counted rather than audited, and the module header for `refusals` says why: the person
        // submitting sets the pace, so a row per attempt would let them roll the audit log — and
        // its single backup — off disk, destroying the record of every real login and shutdown.
        //
        // Recorded at all because until now it was not. A wrong *password* writes `auth_failure`
        // with whether the lockout tripped, so a parent can see their password being worked on. A
        // wrong *code* wrote nothing, anywhere — and the code is the secret the child is the one
        // with a motive to guess.
        crate::refusals::time_code_refused();
        return Ok(Json(json!({ "ok": false })));
    };
    let today = crate::config::today();
    update_config(&state, |c| c.extra.add(today, minutes)).await?;
    state.audit.record(
        "time_code_redeemed",
        json!({ "src_ip": peer.ip(), "minutes": minutes }),
    );
    state.usage.record(
        "extra_time_granted",
        json!({ "minutes": minutes, "source": "code" }),
    );
    // Redeemed by the CHILD, so the parent has no other way to learn it happened until the poll.
    notify(&state, "usage");
    Ok(Json(json!({ "ok": true, "minutes": minutes })))
}

#[derive(Deserialize)]
pub struct PasswordChange {
    current: String,
    new: String,
}

/// `POST /api/password` → verify the current password, then set a new one (Argon2id re-hash,
/// persisted). Lets the parent rotate the password without re-running `install`.
///
/// Session policy: **all other devices are signed out**, and the caller's own session id is
/// rotated so they stay logged in. Sessions now persist across restarts, so a password change is
/// the only remaining way to revoke a leaked cookie before its 30-day expiry — and revoking one
/// is exactly what a parent expects "change the password" to do.
pub async fn change_password(
    State(state): State<AppState>,
    session: Session,
    Json(body): Json<PasswordChange>,
) -> Result<Json<Value>, AppError> {
    // Same checker and the same wording as `install`, so the dashboard and the console cannot
    // disagree about what makes a password acceptable — or describe the same rejection two ways.
    if let Err(problem) = crate::auth::check_password(&body.new) {
        return Err(AppError::BadRequest(problem.message()));
    }

    // Verify the current password off the async runtime (Argon2 is memory-hard).
    let current_hash = crate::state::recover_read(&state.config)
        .password_hash
        .clone();
    let candidate = body.current;
    let ok = spawn(move || crate::auth::verify_password(&candidate, &current_hash)).await?;
    if !ok {
        state
            .audit
            .record("password_change_failed", json!({ "reason": "bad_current" }));
        return Err(AppError::Unauthorized);
    }

    // Hash the new password off the runtime, then persist via the single-source helper.
    let new_pw = body.new;
    let new_hash = spawn(move || crate::auth::hash_password(&new_pw))
        .await?
        .map_err(AppError::Internal)?;
    update_config(&state, |c| c.password_hash = new_hash).await?;

    // Sign every device out. Changing the password is what a parent does when they think a
    // session may be compromised, so it must actually revoke one. This matters more now that
    // sessions survive restarts: before, a service restart cleared them implicitly; today a
    // leaked cookie would otherwise stay valid for its full 30 days with no way to kill it.
    // `cycle_id` afterwards re-creates a record for the caller, so the parent stays signed in
    // on a brand-new id.
    state.sessions.clear_all();
    session.cycle_id().await?;
    state.audit.record("password_changed", json!({}));
    Ok(Json(json!({ "ok": true })))
}
