//! A limit raised for today is the limit the enforcer enforces, today and on no other day.
//!
//! Through the real loop rather than `decide` alone, because the property is wiring: the raise
//! lives in `Config::app_extra`, and only `Config::rules_in_force` puts it into the rules a tick
//! enforces. A unit test of `AppExtras::apply` passes just as well if the loop goes on reading
//! `rules_at`, and then a parent's "+30 today" is shown on the card and ignored by the PC.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use nestwatch::config::{Config, LimitKind};
use nestwatch::control::{FakeControl, SystemControl};
use nestwatch::foreground::Feed;
use nestwatch::rules::{Rules, Usage, run_rules_enforcer};
use nestwatch::screentime::ScreentimeLog;
use nestwatch::usage::UsageLog;

mod common;
use common::{FAKE_MINECRAFT, ScratchDir, test_config, wait_for};

#[tokio::test]
async fn a_limit_raised_today_holds_today_and_lapses_with_the_day() {
    common::clear_of_midnight();
    let tmp = ScratchDir::new("enforcer-app-extra");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };
    let today = nestwatch::config::today();

    // 200 minutes of Minecraft today, against a 45-minute limit raised by 240 for today.
    let played = Usage {
        day: Some(today),
        total_secs: 200 * 60,
        running_secs: BTreeMap::from([("minecraft.exe".to_string(), 200 * 60)]),
        ..Default::default()
    };
    common::seed_usage(&played);
    let mut cfg: Config = test_config();
    cfg.rules = Rules {
        enabled: true,
        app_limits: [("*CRAFT*".to_string(), 45)].into(),
        ..Default::default()
    };
    cfg.app_extra.add(today, LimitKind::App, "*CRAFT*", 240);
    let config = Arc::new(RwLock::new(cfg));

    let fake = Arc::new(FakeControl::new());
    let control: Arc<dyn SystemControl> = fake.clone();
    let (waker, wake) = tokio::sync::watch::channel(0u64);
    let loop_handle = tokio::spawn(run_rules_enforcer(
        control,
        config.clone(),
        Arc::new(UsageLog::new(tmp.join("usage.jsonl"))),
        Arc::new(ScreentimeLog::new(tmp.join("screentime.jsonl"))),
        nestwatch::probe::gate_ceiling(Default::default()),
        Feed::new(),
        wake,
    ));
    let running = || {
        fake.list_processes()
            .unwrap()
            .iter()
            .any(|p| p.pid == FAKE_MINECRAFT)
    };

    // Two ticks under today's raise: the loop's own first one, and one more on a wake.
    assert!(
        wait_for(|| nestwatch::heartbeat::worst_age_secs().is_some()).await,
        "the loop never ticked"
    );
    waker.send_modify(|n| *n += 1);
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert!(
        running(),
        "Minecraft was closed at 200 minutes under a 45-minute limit raised by 240 for today"
    );

    // The same raise, dated yesterday: it no longer counts, so the usual 45 minutes apply.
    {
        let mut guard = config.write().unwrap();
        let yesterday = today.pred_opt().unwrap();
        guard
            .app_extra
            .add(yesterday, LimitKind::App, "*CRAFT*", 240);
    }
    waker.send_modify(|n| *n += 1);
    let closed = wait_for(|| !running()).await;
    loop_handle.abort();
    assert!(
        closed,
        "yesterday's raise kept Minecraft open past its usual 45 minutes"
    );
}
