//! `POST /api/app-extra` and its undo, end to end: what a parent presses, what the Today card then
//! shows, what the save warning then says, and that the saved limit is never the thing that moved.
//!
//! One binary with a redirected data dir, because a successful raise writes the config file.

use std::collections::BTreeMap;

use axum::Router;
use axum::http::StatusCode;
use serde_json::{Value, json};

use nestwatch::config::{Config, data_paths};
use nestwatch::rules::{AppGroup, Rules, Usage};

mod common;
use common::{
    PASSWORD, ScratchDir, app_with, body_json, get, login, post_json, send_json, state_with,
    test_config,
};

#[tokio::test]
async fn app_extra() {
    common::clear_of_midnight();
    let tmp = ScratchDir::new("app-extra");
    // SAFETY: single-threaded test entry, before any data-dir access; own test binary.
    unsafe { std::env::set_var("NESTWATCH_DATA_DIR", tmp.path()) };

    let mut cfg: Config = test_config();
    cfg.rules = Rules {
        enabled: true,
        app_limits: [
            ("minecraft.exe".to_string(), 80),
            ("*roblox*".to_string(), 60),
            ("off.exe".to_string(), 0),
        ]
        .into(),
        app_groups: vec![AppGroup {
            name: "Games".into(),
            apps: vec!["game.exe".into()],
            limit_mins: 120,
            ..Default::default()
        }],
        ..Default::default()
    };
    let app = app_with(state_with(cfg));

    let res = post_json(
        &app,
        "/api/app-extra",
        None,
        json!({ "kind": "app", "name": "*roblox*", "minutes": 30 }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "a parent's control");

    let cookie = login(&app, PASSWORD).await.expect("login");
    let ck = cookie.as_str();

    a_raise_lifts_the_row_and_leaves_the_saved_limit_alone(&app, ck).await;
    only_a_limit_that_is_on_can_be_raised(&app, ck).await;
    the_amount_is_bounded_on_both_sides(&app, ck).await;
    a_limit_can_be_raised_by_a_day_at_most(&app, ck).await;
    taking_it_back_restores_the_usual_limit_now(&app, ck).await;
    the_save_warning_counts_todays_raise(&app, ck).await;
    the_parent_is_told_when_the_daily_limit_ends_first(&app, ck).await;
}

async fn raise(
    app: &Router,
    ck: &str,
    kind: &str,
    name: &str,
    minutes: u32,
) -> (StatusCode, Value) {
    let body = json!({ "kind": kind, "name": name, "minutes": minutes });
    send_json(app, ck, "POST", "/api/app-extra", body).await
}

async fn take_back(app: &Router, ck: &str, kind: &str, name: &str) -> StatusCode {
    post_json(
        app,
        "/api/app-extra/undo",
        Some(ck),
        json!({ "kind": kind, "name": name }),
    )
    .await
    .status()
}

/// The Today card's row for `name` in `field` (`per_app` or `groups`).
async fn row(app: &Router, ck: &str, field: &str, name: &str) -> Value {
    let today = body_json(get(app, "/api/usage/today", Some(ck)).await).await;
    today[field]
        .as_array()
        .unwrap_or_else(|| panic!("no {field} in {today}"))
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no {field} row for {name}: {today}"))
        .clone()
}

fn saved_limit(name: &str) -> u64 {
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(data_paths().config).unwrap()).unwrap();
    saved["rules"]["app_limits"][name].as_u64().unwrap()
}

async fn a_raise_lifts_the_row_and_leaves_the_saved_limit_alone(app: &Router, ck: &str) {
    let (status, body) = raise(app, ck, "app", "*roblox*", 30).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["minutes"], 30, "what was just given");
    assert_eq!(body["today_mins"], 30, "today's raise on this limit so far");
    let roblox = row(app, ck, "per_app", "*roblox*").await;
    assert_eq!(roblox["limit_mins"], 90, "the limit being enforced");
    assert_eq!(roblox["extra_mins"], 30, "and how much of it is today's");

    let (_, body) = raise(app, ck, "app", "*roblox*", 15).await;
    assert_eq!(
        body["minutes"], 15,
        "what was just given, as on /api/extra-time"
    );
    assert_eq!(body["today_mins"], 45, "a second press adds");
    assert_eq!(row(app, ck, "per_app", "*roblox*").await["limit_mins"], 105);
    assert_eq!(saved_limit("*roblox*"), 60, "the saved limit never moved");

    let untouched = row(app, ck, "per_app", "minecraft.exe").await;
    assert_eq!(untouched["limit_mins"], 80);
    assert!(
        untouched.get("extra_mins").is_none(),
        "a row with no raise reads as it always did: {untouched}"
    );

    let (status, _) = raise(app, ck, "group", "Games", 15).await;
    assert_eq!(status, StatusCode::OK);
    let games = row(app, ck, "groups", "Games").await;
    assert_eq!(games["limit_mins"], 135);
    assert_eq!(games["extra_mins"], 15);
}

async fn only_a_limit_that_is_on_can_be_raised(app: &Router, ck: &str) {
    for (kind, name, why) in [
        ("app", "notepad.exe", "no limit by that name"),
        ("app", "off.exe", "a limit of 0 is no limit"),
        ("group", "*roblox*", "an app's name is not a group's"),
        ("app", "Games", "a group's name is not an app's"),
    ] {
        let (status, body) = raise(app, ck, kind, name, 15).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{why}: {body}");
    }
    let body = json!({ "kind": "program", "name": "*roblox*", "minutes": 15 });
    let status = post_json(app, "/api/app-extra", Some(ck), body)
        .await
        .status();
    assert!(status.is_client_error(), "an unknown kind is refused");
}

async fn the_amount_is_bounded_on_both_sides(app: &Router, ck: &str) {
    let bound = nestwatch::timereq::MAX_REQUEST_MINUTES;
    for minutes in [0, bound + 1] {
        let (status, body) = raise(app, ck, "app", "minecraft.exe", minutes).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{minutes}: {body}");
    }
    for minutes in [1, bound] {
        let (status, body) = raise(app, ck, "app", "minecraft.exe", minutes).await;
        assert_eq!(status, StatusCode::OK, "{minutes}: {body}");
    }
    assert_eq!(
        take_back(app, ck, "app", "minecraft.exe").await,
        StatusCode::OK
    );
}

async fn a_limit_can_be_raised_by_a_day_at_most(app: &Router, ck: &str) {
    // Six presses of 240 are exactly a day; one more minute is refused.
    for _ in 0..6 {
        let (status, body) = raise(app, ck, "app", "minecraft.exe", 240).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = raise(app, ck, "app", "minecraft.exe", 1).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap_or_default().contains("1440"),
        "the refusal names the bound: {body}"
    );
    assert_eq!(
        take_back(app, ck, "app", "minecraft.exe").await,
        StatusCode::OK
    );
}

async fn taking_it_back_restores_the_usual_limit_now(app: &Router, ck: &str) {
    assert_eq!(take_back(app, ck, "app", "*roblox*").await, StatusCode::OK);
    let roblox = row(app, ck, "per_app", "*roblox*").await;
    assert_eq!(roblox["limit_mins"], 60);
    assert!(roblox.get("extra_mins").is_none(), "{roblox}");
    assert_eq!(
        take_back(app, ck, "app", "*roblox*").await,
        StatusCode::NOT_FOUND,
        "nothing left to take back"
    );
    assert_eq!(
        row(app, ck, "groups", "Games").await["limit_mins"],
        135,
        "taking back one limit leaves the others"
    );
    assert_eq!(take_back(app, ck, "group", "Games").await, StatusCode::OK);
}

async fn the_save_warning_counts_todays_raise(app: &Router, ck: &str) {
    // 70 minutes of Minecraft, against 80 raised by 30 for today.
    common::seed_usage(&Usage {
        day: Some(nestwatch::config::today()),
        total_secs: 70 * 60,
        // Both tallies, as an afternoon of play leaves them: `running_secs` is what a limit set
        // later starts from, and `per_app_secs` is what the Today card shows as used.
        running_secs: BTreeMap::from([("minecraft.exe".to_string(), 70 * 60)]),
        per_app_secs: BTreeMap::from([("minecraft.exe".to_string(), 70 * 60)]),
        ..Default::default()
    });
    raise(app, ck, "app", "minecraft.exe", 30).await;
    let preview = |limit: u32| {
        post_json(
            app,
            "/api/rules/preview",
            Some(ck),
            json!({ "enabled": true, "app_limits": { "minecraft.exe": limit, "*roblox*": 60 } }),
        )
    };

    let body = body_json(preview(50).await).await;
    assert_eq!(
        body["closes_now"],
        json!([]),
        "50 raised by today's 30 is still above the 70 used, so nothing closes: {body}"
    );
    let body = body_json(preview(30).await).await;
    assert_eq!(
        body["closes_now"][0]["name"], "minecraft.exe",
        "30 raised by 30 is below the 70 used, so the save closes it: {body}"
    );
    assert_eq!(
        take_back(app, ck, "app", "minecraft.exe").await,
        StatusCode::OK
    );
}

async fn the_parent_is_told_when_the_daily_limit_ends_first(app: &Router, ck: &str) {
    // No overall limit: nothing else can cut the raise short.
    let (_, body) = raise(app, ck, "app", "*roblox*", 30).await;
    assert!(body["budget_note"].is_null(), "{body}");
    assert_eq!(take_back(app, ck, "app", "*roblox*").await, StatusCode::OK);

    // 70 minutes used today (seeded above), against a daily limit of `budget` that does `action`.
    // Minecraft, the other row, has 2 minutes left, so a note read from it instead of from the
    // raised `*roblox*` row would never fire.
    let day = |budget: u32, action: &str| {
        json!({
            "enabled": true,
            "daily_budget_mins": budget,
            "budget_action": action,
            "app_limits": { "minecraft.exe": 72, "*roblox*": 60 },
            "app_groups": [{ "name": "Games", "apps": ["game.exe"], "limit_mins": 120 }],
        })
    };
    let note_with = |rules: Value| async move {
        let res = post_json(app, "/api/rules", Some(ck), rules).await;
        assert_eq!(res.status(), StatusCode::OK);
        let (_, body) = raise(app, ck, "app", "*roblox*", 30).await;
        assert_eq!(take_back(app, ck, "app", "*roblox*").await, StatusCode::OK);
        body["budget_note"].as_str().map(str::to_string)
    };

    // A 75-minute day with 70 used: 5 minutes of the day left, and Roblox has 60 + 30 unused.
    let note = note_with(day(75, "lock")).await.unwrap_or_default();
    assert!(
        note.contains("ends in 5 min"),
        "how much of the day is left: {note}"
    );

    // The day already spent says so, rather than "ends in 0 min".
    let note = note_with(day(70, "lock")).await.unwrap_or_default();
    assert!(note.contains("already used up"), "{note}");
    assert!(
        note.contains("still lock"),
        "and what the PC will do: {note}"
    );

    // Warn only: the daily limit interrupts nobody, so the whole raise is usable.
    assert_eq!(note_with(day(75, "warn")).await, None);

    // Paused rules enforce no daily limit either.
    let mut paused = day(75, "lock");
    paused["enabled"] = json!(false);
    assert_eq!(note_with(paused).await, None);

    // A day with plenty left says nothing.
    assert_eq!(note_with(day(600, "lock")).await, None);
}
