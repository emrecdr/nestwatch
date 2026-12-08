//! `GET /api/screentime` with today's live tally on disk.
//!
//! Its own binary because it points the data folder at a scratch directory and writes the tally
//! there, which no other test in a shared binary may see.

use serde_json::json;

mod common;
use common::{PASSWORD, ScratchDir, body_json, get, login, test_app};

/// This week ends with today, read from the tally the enforcer keeps, in the shape every finished
/// day has: the Activity card's Day tab shows today from it.
#[tokio::test]
async fn todays_live_tally_ends_this_week() {
    let tmp = ScratchDir::new("screentime-period");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };
    let dir = nestwatch::config::data_paths().dir;
    std::fs::create_dir_all(&dir).expect("data folder");

    let today = nestwatch::config::today();
    let mut hours = vec![0u64; 24];
    hours[10] = 1_800;
    let tally = json!({
        "day": today.to_string(),
        "total_secs": 1_800,
        "per_app_secs": {},
        "foreground_secs": { "roblox.exe": 1_200 },
        "hour_secs": hours,
    });
    std::fs::write(dir.join("usage_state.json"), tally.to_string()).expect("write the tally");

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
