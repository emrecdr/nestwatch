//! `GET /api/screentime` with today's live tally on disk.
//!
//! Its own binary because it points the data folder at a scratch directory and writes the tally
//! there, which no other test in a shared binary may see.

use serde_json::json;

mod common;
use common::{
    PASSWORD, ScratchDir, body_json, clear_of_midnight, get, login, seed_usage, test_app,
};

/// This week ends with today, read from the tally the enforcer keeps, in the shape every finished
/// day has: the Activity card's Day tab shows today from it.
#[tokio::test]
async fn todays_live_tally_ends_this_week() {
    let tmp = ScratchDir::new("screentime-period");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };

    clear_of_midnight();
    let today = nestwatch::config::today();
    let mut hour_secs = [0u64; 24];
    hour_secs[10] = 1_800;
    seed_usage(&nestwatch::rules::Usage {
        day: Some(today),
        total_secs: 1_800,
        foreground_secs: [("roblox.exe".to_string(), 1_200)].into(),
        hour_secs,
        ..Default::default()
    });

    let app = test_app();
    let cookie = login(&app, PASSWORD).await.expect("login");
    let body = body_json(get(&app, "/api/screentime", Some(&cookie)).await).await;

    let days = body["days"].as_array().expect("days");
    let last = days.last().expect("today's row");
    assert_eq!(last["date"], today.to_string());
    assert_eq!(last["today"], true);
    assert_eq!(last["minutes_used"], 30);
    assert_eq!(
        last["focused"][0],
        json!({ "name": "roblox.exe", "minutes": 20 })
    );
    assert_eq!(last["hours"][10], 30);
}
