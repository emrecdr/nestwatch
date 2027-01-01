//! More time given seconds before a limit runs out, end to end: the real routes, both real loops,
//! and a program that either stays open or is closed.
//!
//! Reported by the owner: they extended a limit, saved, and the program closed anyway seconds
//! later. The change does reach the loops at once — that is the first case. What closed it was a
//! *different* limit from the one they had extended, and nothing said so. The other cases pin what
//! the dashboard needs in order to say it.
//!
//! One test, because each case points the process-wide data directory somewhere else.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use nestwatch::config::{Config, Routine};
use nestwatch::control::{FakeControl, SystemControl};
use nestwatch::foreground::Feed;
use nestwatch::rules::{Rules, Usage};
use nestwatch::state::AppState;
use serde_json::{Value, json};

mod common;
use common::*;

/// One PC: the server, both loops, and Minecraft a few seconds short of its 45-minute limit.
struct Pc {
    fake: Arc<FakeControl>,
    state: AppState,
    app: axum::Router,
    cookie: String,
    secs_left: u64,
    loops: [tokio::task::JoinHandle<()>; 2],
    _dir: ScratchDir,
}

impl Pc {
    /// `secs_left` is real time: a case that does something before the limit needs enough of it for
    /// a machine that is busy with other tests.
    async fn new(tag: &str, secs_left: u64, cfg: Config) -> Self {
        let dir = ScratchDir::new(tag);
        // SAFETY: no other test in this binary, and the previous case's loops are stopped.
        unsafe { std::env::set_var("NESTWATCH_DATA_DIR", dir.path()) };
        let played = BTreeMap::from([("minecraft.exe".to_string(), 45 * 60 - secs_left)]);
        seed_usage(&Usage {
            day: Some(nestwatch::config::today()),
            total_secs: 50 * 60,
            per_app_secs: played.clone(),
            running_secs: played,
            ..Default::default()
        });
        let fake = Arc::new(FakeControl::new());
        let control: Arc<dyn SystemControl> = fake.clone();
        let state = AppState::new(control.clone(), cfg);
        let app = app_with(state.clone());
        // Before the loops, which start the clock: signing in is slow on purpose.
        let cookie = login(&app, PASSWORD).await.unwrap();
        let loops = [
            tokio::spawn(nestwatch::curfew::run_enforcer(
                control.clone(),
                state.config.clone(),
                state.usage.clone(),
                state.enforcement_wake.subscribe(),
            )),
            tokio::spawn(nestwatch::rules::run_rules_enforcer(
                control,
                state.config.clone(),
                state.usage.clone(),
                state.screentime.clone(),
                nestwatch::probe::gate_ceiling(state.probe_status.clone()),
                Feed::new(),
                state.enforcement_wake.subscribe(),
            )),
        ];
        let pc = Self {
            fake,
            state,
            app,
            cookie,
            secs_left,
            loops,
            _dir: dir,
        };
        assert!(
            wait_for(|| {
                let usage = Usage::load_for_today(nestwatch::config::today());
                !usage.per_app_open.is_empty()
            })
            .await,
            "the loop never recorded what is open"
        );
        pc
    }

    async fn post(&self, uri: &str, body: Value) -> Value {
        let res = post_json(&self.app, uri, Some(&self.cookie), body).await;
        assert_eq!(res.status(), 200, "{uri}");
        body_json(res).await
    }

    /// Minecraft's row on the Today card.
    async fn row(&self) -> Value {
        let card = body_json(get(&self.app, "/api/usage/today", Some(&self.cookie)).await).await;
        card["per_app"][0].clone()
    }

    fn minecraft_open(&self) -> bool {
        let running = self.fake.list_processes().unwrap();
        running.iter().any(|p| p.pid == FAKE_MINECRAFT)
    }

    /// Let what is left be used and have the loop look, once: a check counts whole seconds, so
    /// asking for many of them close together would count nothing. It saves the tally and then
    /// closes what is over, so the check that decides may still be running when this returns.
    async fn use_up_the_limit(&self) {
        tokio::time::sleep(Duration::from_millis(self.secs_left * 1000 + 200)).await;
        nestwatch::heartbeat::wake(&self.state.enforcement_wake);
        let counted = wait_for(|| {
            let usage = Usage::load_for_today(nestwatch::config::today());
            usage.per_app_secs["minecraft.exe"] >= 45 * 60
        });
        assert!(counted.await, "the loop never counted past the limit");
    }

    async fn minecraft_closes(&self) -> bool {
        self.use_up_the_limit().await;
        wait_for(|| !self.minecraft_open()).await
    }

    async fn minecraft_stays_open(&self) -> bool {
        self.use_up_the_limit().await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        self.minecraft_open()
    }

    fn stop(self) {
        for l in &self.loops {
            l.abort();
        }
    }
}

fn minecraft_at(limit_mins: u32) -> Rules {
    Rules {
        enabled: true,
        daily_budget_mins: 240,
        app_limits: [("minecraft.exe".to_string(), limit_mins)].into(),
        ..Default::default()
    }
}

fn config(rules: Rules) -> Config {
    Config {
        rules,
        ..test_config()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn more_time_applies_at_once_and_what_still_closes_is_known() {
    clear_of_midnight();

    // Its own limit, raised on the limits form and saved: applied at once, so it stays open.
    let pc = Pc::new("extend-form", 3, config(minecraft_at(45))).await;
    let raised = serde_json::to_value(minecraft_at(60)).unwrap();
    let saved = pc.post("/api/rules", raised).await;
    assert_eq!(
        saved,
        json!({ "ok": true, "routine": null, "gained_mins": 15 })
    );
    assert!(
        pc.minecraft_stays_open().await,
        "the raised limit was not applied in time"
    );
    pc.stop();

    // The PC given more time instead: Minecraft's own limit still closes it, and the Today card
    // says beforehand which open program that limit will close.
    let pc = Pc::new("extend-pc", 3, config(minecraft_at(45))).await;
    pc.post("/api/extra-time", json!({ "minutes": 15 })).await;
    let row = pc.row().await;
    assert_eq!(row["name"], "minecraft.exe");
    assert_eq!(row["limit_mins"], 45);
    assert_eq!(row["open"], json!(["Minecraft.exe"]));
    assert!(
        pc.minecraft_closes().await,
        "time for the PC must not raise an app's own limit"
    );
    pc.stop();

    // The usual limits saved while a scheduled routine is in force: the routine decides, so the
    // reply names it.
    let now = nestwatch::clock::now();
    let hm = |mins: i64| {
        (now + chrono::Duration::minutes(mins))
            .format("%H:%M")
            .to_string()
    };
    let mut cfg = config(minecraft_at(45));
    cfg.routines = vec![Routine {
        name: "Homework".into(),
        rules: minecraft_at(45),
        schedule: vec![nestwatch::curfew::Window {
            start: hm(-2),
            end: hm(30),
            days: Default::default(),
        }],
    }];
    let pc = Pc::new("extend-routine", 1, cfg).await;
    let raised = serde_json::to_value(minecraft_at(60)).unwrap();
    let saved = pc.post("/api/rules", raised).await;
    assert_eq!(saved["routine"], "Homework");
    assert!(pc.minecraft_closes().await);
    pc.stop();
}
