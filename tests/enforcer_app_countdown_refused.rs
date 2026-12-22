//! An app-limit warning the OS refused to show is not recorded, as for the PC's countdown: a
//! warning the child never saw must not look, in the parent's history, like one they did.
//!
//! Its own binary because `NESTWATCH_DATA_DIR` is process-global, for the reason
//! `enforcer_loop.rs` gives; the delivered case is `enforcer_app_countdown.rs`.

use std::sync::{Arc, RwLock};

use nestwatch::control::{FakeControl, SystemControl};
use nestwatch::foreground::Feed;
use nestwatch::rules::{Rules, Usage, run_rules_enforcer};
use nestwatch::screentime::ScreentimeLog;
use nestwatch::usage::UsageLog;

mod common;
use common::{ScratchDir, test_config, wait_for};

#[tokio::test]
async fn a_warning_the_os_refused_is_not_recorded() {
    common::clear_of_midnight();
    let tmp = ScratchDir::new("enforcer-app-countdown-refused");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };
    // The half minute keeps the seconds a slow run charges from changing the minutes left.
    common::seed_usage(&Usage {
        day: Some(nestwatch::config::today()),
        per_app_secs: [("minecraft.exe".to_string(), 100 * 60 + 30)].into(),
        ..Default::default()
    });

    let mut cfg = test_config();
    cfg.rules = Rules {
        enabled: true,
        app_limits: [("Minecraft.exe".to_string(), 120)].into(),
        ..Default::default()
    };
    let config = Arc::new(RwLock::new(cfg));
    let fake = Arc::new(FakeControl::new());
    fake.fail_notifications("no interactive session");
    let control: Arc<dyn SystemControl> = fake.clone();
    let log = tmp.path().join("usage.jsonl");
    let (waker, wake) = tokio::sync::watch::channel(0u64);
    let loop_handle = tokio::spawn(run_rules_enforcer(
        control,
        config.clone(),
        Arc::new(UsageLog::new(log.clone())),
        Arc::new(ScreentimeLog::disabled()),
        nestwatch::probe::gate_ceiling(Default::default()),
        Feed::new(),
        wake,
    ));
    // The fake keeps what was attempted, refused or not.
    let attempted = || fake.notification_bodies();
    let set_limit = |mins: u32| {
        config
            .write()
            .unwrap()
            .rules
            .app_limits
            .insert("Minecraft.exe".to_string(), mins);
        waker.send_modify(|n| *n += 1);
    };

    assert!(
        wait_for(|| nestwatch::heartbeat::worst_age_secs().is_some()).await,
        "the loop never ticked"
    );
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;

    // Two warnings attempted and refused. The second is attempted a tick after the first, so a
    // row for the first would already be written by the time it is seen.
    for (limit, attempts) in [(115, 1), (105, 2)] {
        set_limit(limit);
        assert!(
            wait_for(|| attempted().len() == attempts).await,
            "no warning attempted at a limit of {limit}: {:?}",
            attempted()
        );
    }
    assert!(
        attempted()[0].starts_with("Minecraft.exe: 14 minutes left today."),
        "{:?}",
        attempted()
    );
    let rows: Vec<_> = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("app_countdown"))
        .map(str::to_string)
        .collect();
    assert_eq!(
        rows,
        Vec::<String>::new(),
        "a refused warning is not history"
    );
    loop_handle.abort();
}
