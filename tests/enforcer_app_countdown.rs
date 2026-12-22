//! An app's own limit warns at 15, 5 and 1 minutes through the loop that enforces it: each warning
//! said once, in order, under the app's name, and each recorded in the history as `app_countdown`.
//!
//! The unit tests in `rules.rs` pin *when* `decide` asks for a warning. What only the loop shows is
//! that the child is actually told, in words, and that the parent's history gets the row. Driven
//! the way `enforcer_day.rs` drives the PC's countdown: the app's tally is seeded at a hundred
//! minutes and its limit lowered step by step through the config the loop reads, with a wake after
//! each write.
//!
//! Its own binary because `NESTWATCH_DATA_DIR` is process-global, for the reason
//! `enforcer_loop.rs` gives. The refused-notice case is `enforcer_app_countdown_refused.rs`.

use std::sync::{Arc, RwLock};

use nestwatch::control::{FakeControl, SystemControl};
use nestwatch::foreground::Feed;
use nestwatch::rules::{Rules, Usage, run_rules_enforcer};
use nestwatch::screentime::ScreentimeLog;
use nestwatch::usage::UsageLog;

mod common;
use common::{ScratchDir, test_config, wait_for};

/// The `event` rows the loop wrote, oldest first.
fn events(log: &std::path::Path, event: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|line| line["event"] == event)
        .collect()
}

#[tokio::test]
async fn an_app_limit_warns_three_times_in_order_and_records_each_delivered_warning() {
    common::clear_of_midnight();
    let tmp = ScratchDir::new("enforcer-app-countdown");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };
    // A hundred minutes of Minecraft (the fake's pid 1003) already played, so a limit of 120
    // leaves over nineteen: above every threshold. The half minute more keeps the seconds a slow
    // run charges from changing the minutes left, which are rounded down.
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
    let heard = || fake.notification_bodies();
    let set_limit = |mins: u32| {
        config
            .write()
            .unwrap()
            .rules
            .app_limits
            .insert("Minecraft.exe".to_string(), mins);
        waker.send_modify(|n| *n += 1);
    };

    // The first tick primes the app's countdown and says nothing.
    assert!(
        wait_for(|| nestwatch::heartbeat::worst_age_secs().is_some()).await,
        "the loop never ticked"
    );
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(heard(), Vec::<String>::new(), "nothing said above 15");

    for (limit, expected) in [
        (115, "Minecraft.exe: 14 minutes left today."),
        (
            105,
            "Minecraft.exe: 4 minutes left today — good time to save.",
        ),
        (101, "Minecraft.exe: 1 minute left!"),
    ] {
        let before = heard().len();
        set_limit(limit);
        assert!(
            wait_for(|| heard().len() == before + 1).await,
            "no warning at a limit of {limit}: {:?}",
            heard()
        );
        let said = &heard()[before];
        assert!(said.starts_with(expected), "{said}");
    }

    let rows = events(&log, "app_countdown");
    let fields: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row["minutes_remaining"].as_u64(),
                row["limit_mins"].as_u64(),
            )
        })
        .collect();
    assert_eq!(
        fields,
        [
            (Some(14), Some(115)),
            (Some(4), Some(105)),
            (Some(1), Some(101))
        ],
        "each delivered warning recorded once, in order, with the limit it counted down to"
    );
    for row in &rows {
        assert_eq!(row["limit"], "Minecraft.exe", "{row}");
        assert_eq!(row["reason"], "app_limit", "{row}");
        assert_eq!(row["closes"], serde_json::json!(["Minecraft.exe"]), "{row}");
    }
    loop_handle.abort();
}
