//! The built `nestwatch` program, run the way a person or the service runs it.
//!
//! Every other test calls the library. Nothing ran the program itself, so the layer that turns a
//! command line into an action — `main`, `run_cli`, `run_helper` and the `helper` subcommands —
//! could do nothing at all and the suite still passed (`O109`). Each run here gets its own data
//! folder through `NESTWATCH_DATA_DIR`, which only a debug build honours, so nothing touches this
//! machine's real settings; and each is killed at a deadline, so a hang fails rather than stalls.

mod common;

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::ScratchDir;

/// Long enough for a debug build to start, capture and encode. A hang is what it is for.
const DEADLINE: Duration = Duration::from_secs(60);

/// What one run of the program left behind.
struct Ran {
    /// `None` only if a signal ended it.
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

impl Ran {
    fn out(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// `nestwatch args…` with `data` as its data folder. `RUST_LOG` is removed so a developer's own
/// filter cannot hide a line a test reads.
fn command(data: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nestwatch"));
    cmd.args(args)
        .env("NESTWATCH_DATA_DIR", data)
        .env_remove("RUST_LOG")
        // A developer's own shell must not answer the password gate for a test.
        .env_remove("NESTWATCH_CURRENT_PASSWORD")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Held while a child is started and while [`off_windows`]'s `free_port` probes a port, so the
/// two never overlap.
///
/// On macOS a socket cannot be created already marked close-on-exec: the standard library marks it
/// a moment after creating it. A child started from another test thread in that moment inherits
/// `free_port`'s probe socket, keeps it across exec, and holds the probed port listening for as long
/// as it runs — so the test that was handed that port found it "already in use" (measured: a
/// `nestwatch` child of another test, listening on the port on an inherited descriptor). Rare with
/// few tests, about one run in five once the protection tests added more.
static SPAWNING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Start `cmd` while no probe socket can exist; see [`SPAWNING`].
fn spawn(cmd: &mut Command) -> std::process::Child {
    let _held = SPAWNING.lock().unwrap_or_else(|e| e.into_inner());
    cmd.spawn().expect("the binary starts")
}

/// Run `cmd` to completion, killing it at the deadline.
fn finish(mut cmd: Command, what: &str) -> Ran {
    let mut child = spawn(&mut cmd);
    // Drained on threads: a full-size JPEG is larger than a pipe's buffer, and a child blocked
    // writing to one would look exactly like the hang the deadline is for.
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("waiting on the binary") {
            break status;
        }
        if started.elapsed() > DEADLINE {
            let _ = child.kill();
            panic!("`nestwatch {what}` was still running after {DEADLINE:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ran {
        code: status.code(),
        stdout: out.join().unwrap(),
        stderr: String::from_utf8_lossy(&err.join().unwrap()).into_owned(),
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)
            .expect("reading the binary's output");
        bytes
    })
}

fn nestwatch(data: &Path, args: &[&str]) -> Ran {
    finish(command(data, args), &args.join(" "))
}

/// `helper --notice` answers once its window is on the screen, and stays after answering.
///
/// The service waits for exactly this answer before it decides that no message box is needed.
#[cfg(windows)]
#[test]
fn the_corner_message_answers_once_it_is_shown_and_stays() {
    use std::io::Write;

    let dir = ScratchDir::new("cli-notice");
    let mut cmd = command(dir.path(), &["helper", "--notice"]);
    let mut child = spawn(cmd.stdin(Stdio::piped()));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"title":"Screen time","body":"15 minutes left."}"#)
        .expect("the helper reads its input");
    let mut said = [0; 6];
    let read = child.stdout.take().unwrap().read_exact(&mut said);
    let still_open = child.try_wait().expect("waiting on the binary").is_none();
    let _ = child.kill();
    read.expect("the helper answers");
    assert_eq!(&said, b"shown\n");
    assert!(still_open, "it closed as soon as it had answered");
}

/// The program answers for its own build. Any command would show that the binary dispatches at
/// all; this one also has nothing else to get wrong.
#[test]
fn the_version_names_this_build() {
    let dir = ScratchDir::new("cli-version");
    let ran = nestwatch(dir.path(), &["--version"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(
        ran.out(),
        format!("nestwatch {}\n", env!("CARGO_PKG_VERSION"))
    );
}

/// `--help` prints the commands, and so does a command that does not exist, which also fails.
///
/// What the text says is held to the code by the guards in `src/lib.rs` and `tests/doc_claims.rs`,
/// which read it from the source: printing none of it passed them all.
#[test]
fn help_and_an_unknown_command_print_the_commands() {
    let dir = ScratchDir::new("cli-help");
    for (args, code) in [(&["--help"], 0), (&["instal"], 2)] {
        let ran = nestwatch(dir.path(), args);
        assert_eq!(ran.code, Some(code), "{}", ran.stderr);
        assert!(ran.out().contains("nestwatch install"), "{}", ran.out());
    }
}

/// `remote-setup` prints the script for this machine's name, and `--off` the one that undoes it.
///
/// Neither ran before: a setup script carrying no name, or the teardown printed for both, passed.
/// The second is the inversion `check_flags` exists to stop — the script that *enables* remote
/// administration, saved under a name saying the opposite and then run elevated.
#[test]
fn remote_setup_prints_the_script_for_this_machine_and_off_prints_its_undoing() {
    let dir = ScratchDir::new("cli-remote");
    let mut cmd = command(dir.path(), &["remote-setup"]);
    cmd.env_remove("COMPUTERNAME")
        .env("HOSTNAME", "nw-cli-host");
    let on = finish(cmd, "remote-setup");
    assert_eq!(on.code, Some(0), "{}", on.stderr);
    assert!(
        on.out().contains("enable remote administration"),
        "{}",
        on.out()
    );
    assert!(on.out().contains("for: nw-cli-host\n"), "{}", on.out());

    let off = nestwatch(dir.path(), &["remote-setup", "--off"]);
    assert_eq!(off.code, Some(0), "{}", off.stderr);
    assert!(off.out().contains("turn remote administration back off"));
    assert!(!off.out().contains("enable remote administration"));
}

/// `fingerprint` reads the installed certificate, and says so when there is none.
#[test]
fn the_fingerprint_is_the_installed_certificates_and_a_missing_one_is_an_error() {
    let dir = ScratchDir::new("cli-fingerprint");
    let missing = nestwatch(dir.path(), &["fingerprint"]);
    assert_eq!(missing.code, Some(1), "{}", missing.out());
    assert!(
        missing.stderr.contains("reading cert"),
        "{}",
        missing.stderr
    );

    let fp = nestwatch::cert::generate(
        &dir.join("cert.pem"),
        &dir.join("key.pem"),
        &["localhost".to_string()],
    )
    .unwrap();
    let ran = nestwatch(dir.path(), &["fingerprint"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert_eq!(
        ran.out(),
        format!("TLS certificate SHA-256 fingerprint:\n{fp}\n")
    );
    // 32 bytes as colon-separated hex, so the comparison above is not two empty strings agreeing.
    assert_eq!(fp.split(':').count(), 32, "{fp}");
}

/// `run` with nothing installed says what to do instead of exiting as if it had served.
#[test]
fn run_without_settings_says_to_install_first() {
    let dir = ScratchDir::new("cli-run-bare");
    let ran = nestwatch(dir.path(), &["run"]);
    assert_eq!(ran.code, Some(1), "{}", ran.out());
    assert!(
        ran.stderr.contains("run `nestwatch install` first"),
        "{}",
        ran.stderr
    );
}

/// Everything here runs the platform controller, which off Windows is the fake: on a Windows
/// runner `--lock` would lock the runner, `--watch` would never return, and `pair` would depend
/// on whether the runner's console is elevated.
#[cfg(not(windows))]
mod off_windows {
    use std::io::BufRead;
    use std::sync::mpsc;

    use nestwatch::config::Config;

    use super::*;

    /// `config` written where `nestwatch` will read it.
    fn install_config(dir: &ScratchDir, config: &Config) {
        std::fs::write(
            dir.join("config.json"),
            serde_json::to_string(config).unwrap(),
        )
        .unwrap();
    }

    /// Width and height of the JPEG in `bytes`.
    fn size(bytes: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(bytes).expect("a decodable image");
        (img.width(), img.height())
    }

    /// The service reads the screenshot off the helper's stdout, at the tier it asked for. The
    /// fake draws 1280x720, and a preview of that is 960x540 — the box it is fitted to.
    ///
    /// A `--tier` that was never found, or a value read from beside it, sent every preview at full
    /// size; an empty or one-byte image went down the pipe as a success (`O109`).
    #[test]
    fn the_helper_streams_a_jpeg_at_the_tier_it_was_asked_for() {
        let dir = ScratchDir::new("cli-stdout");
        let full = nestwatch(dir.path(), &["helper", "--capture-stdout"]);
        assert_eq!(full.code, Some(0), "{}", full.stderr);
        assert_eq!(size(&full.stdout), (1280, 720));

        let preview = nestwatch(
            dir.path(),
            &["helper", "--capture-stdout", "--tier", "preview"],
        );
        assert_eq!(preview.code, Some(0), "{}", preview.stderr);
        assert_eq!(size(&preview.stdout), (960, 540));
    }

    /// `--capture <path>` writes the image there and nothing to stdout, with `--tier` after the
    /// path — the form where reading the value beside `--tier` reads the path instead.
    #[test]
    fn the_helper_writes_a_capture_to_the_path_it_is_given() {
        let dir = ScratchDir::new("cli-file");
        let shot = dir.join("shot.jpg");
        let ran = nestwatch(
            dir.path(),
            &[
                "helper",
                "--capture",
                shot.to_str().unwrap(),
                "--tier",
                "preview",
            ],
        );
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(ran.stdout.is_empty());
        assert_eq!(
            size(&std::fs::read(&shot).expect("the capture was written")),
            (960, 540)
        );
    }

    /// `--lock` succeeds silently. The service runs it in the child's session, and a usage error
    /// there means a lock that never happens.
    #[test]
    fn the_helper_locks_without_a_word() {
        let dir = ScratchDir::new("cli-lock");
        let ran = nestwatch(dir.path(), &["helper", "--lock"]);
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(ran.stdout.is_empty());
    }

    /// Off Windows there is no watcher, and `--watch` says so rather than reporting an empty
    /// desktop forever — or exiting as if it had watched.
    #[test]
    fn the_watcher_refuses_to_run_off_windows() {
        let dir = ScratchDir::new("cli-watch");
        let ran = nestwatch(dir.path(), &["helper", "--watch"]);
        assert_eq!(ran.code, Some(1), "{}", ran.out());
        assert!(ran.stderr.contains("Windows-only"), "{}", ran.stderr);
    }

    /// The corner message has no window to open off Windows. It must say so and never answer that
    /// the message was shown: the service takes that answer as the child having seen it.
    #[test]
    fn the_corner_message_refuses_to_run_off_windows() {
        let dir = ScratchDir::new("cli-notice");
        let ran = nestwatch(dir.path(), &["helper", "--notice"]);
        assert_eq!(ran.code, Some(1), "{}", ran.out());
        assert!(ran.stderr.contains("Windows-only"), "{}", ran.stderr);
        assert!(ran.stdout.is_empty(), "{}", ran.out());
    }

    /// `service-run` is the Service Control Manager's entry point and nothing else's.
    #[test]
    fn the_service_entry_point_refuses_to_run_off_windows() {
        let dir = ScratchDir::new("cli-service");
        let ran = nestwatch(dir.path(), &["service-run"]);
        assert_eq!(ran.code, Some(1), "{}", ran.out());
        assert!(
            ran.stderr.contains("only supported on Windows"),
            "{}",
            ran.stderr
        );
    }

    /// `pair --integration` checks the name before anything else, and a good name gets past it.
    ///
    /// `parent` is the one name a scoped token must never carry. Finding the flag at the wrong
    /// place, or reading the word beside it, named the token after `pair` or `--integration` —
    /// both valid — and the refusal never came (`O109`).
    #[test]
    fn pair_refuses_a_name_no_integration_may_have_and_passes_a_good_one() {
        let dir = ScratchDir::new("cli-pair");
        let refused = nestwatch(dir.path(), &["pair", "--integration", "parent"]);
        assert_eq!(refused.code, Some(1), "{}", refused.out());
        assert!(
            refused
                .stderr
                .contains("an integration name is 1-32 characters"),
            "{}",
            refused.stderr
        );

        // Nothing is installed here, so a good name runs on into the settings it cannot read.
        for args in [&["pair", "--integration", "studygo"][..], &["pair"][..]] {
            let ran = nestwatch(dir.path(), args);
            assert_eq!(ran.code, Some(1), "{}", ran.out());
            assert!(
                ran.stderr.contains("is nestwatch installed?"),
                "`{}`: {}",
                args.join(" "),
                ran.stderr
            );
        }
    }

    /// `run` serves, and says where, on the console it was started from.
    ///
    /// The service logs to a file instead, because it has no console. Pointing the interactive
    /// commands at that file, or setting up no logging at all, left `run` serving in silence and
    /// passed (`O109`). Port 0 lets the system choose, so this never collides with anything.
    #[test]
    fn run_announces_where_it_is_serving_on_its_console() {
        let dir = ScratchDir::new("cli-run");
        install_config(
            &dir,
            &Config {
                port: 0,
                ..common::test_config()
            },
        );

        let mut child = spawn(&mut command(dir.path(), &["run"]));
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let started = Instant::now();
        let mut seen = Vec::new();
        let announced = loop {
            let left = DEADLINE.saturating_sub(started.elapsed());
            match rx.recv_timeout(left) {
                Ok(line) if line.contains("listening on https://0.0.0.0:0") => break true,
                Ok(line) => seen.push(line),
                Err(_) => break false,
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            announced,
            "`run` never said where it was serving: {seen:#?}"
        );
    }

    /// `doctor` on a machine with nothing installed names what is missing and exits failing. It is
    /// where the README sends a parent when something looks wrong, and nothing ran it (`O109`).
    #[test]
    fn doctor_on_a_bare_machine_names_what_is_missing_and_fails() {
        let dir = ScratchDir::new("cli-doctor-bare");
        let ran = nestwatch(dir.path(), &["doctor"]);
        let out = ran.out();
        assert_eq!(ran.code, Some(1), "{out}");
        assert!(out.contains("not installed — no config found"), "{out}");
        assert!(out.contains("no TLS certificate"), "{out}");
        // Off Windows every console counts as elevated, so nothing may be put down to that.
        assert!(!out.contains("not an elevated console"), "{out}");
        assert!(
            out.contains("running on a non-Windows host (dev mode)"),
            "{out}"
        );
    }

    /// A settings file that is there and does not parse is named as that, not as no install.
    #[test]
    fn doctor_names_a_settings_file_it_cannot_parse() {
        let dir = ScratchDir::new("cli-doctor-corrupt");
        std::fs::write(dir.join("config.json"), "{ not json").unwrap();
        let out = nestwatch(dir.path(), &["doctor"]).out();
        assert!(
            out.contains("config.json at") && out.contains("is unreadable"),
            "{out}"
        );
        assert!(!out.contains("not installed"), "{out}");
    }

    /// The install record is read even when the settings are gone, because it says which build put
    /// them there.
    #[test]
    fn doctor_reads_the_install_record_without_the_settings() {
        let dir = ScratchDir::new("cli-doctor-record");
        let version = env!("CARGO_PKG_VERSION");
        std::fs::write(
            dir.join("installed.json"),
            format!(r#"{{"version":"{version}"}}"#),
        )
        .unwrap();
        let out = nestwatch(dir.path(), &["doctor"]).out();
        assert!(
            out.contains(&format!("installed version {version} matches this binary")),
            "{out}"
        );
    }

    /// A healthy install passes: settings, a port something listens on, a fresh certificate shown
    /// by the ends of its fingerprint, and an exit that says so.
    #[test]
    fn doctor_passes_a_healthy_install() {
        let dir = ScratchDir::new("cli-doctor-healthy");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        install_config(
            &dir,
            &Config {
                port,
                ..common::test_config()
            },
        );
        nestwatch::cert::generate(
            &dir.join("cert.pem"),
            &dir.join("key.pem"),
            &["localhost".to_string()],
        )
        .unwrap();

        let ran = nestwatch(dir.path(), &["doctor"]);
        let out = ran.out();
        // `doctor` exits failing exactly when a line failed, so this is "no problems" too.
        assert_eq!(ran.code, Some(0), "{out}");
        assert!(
            out.contains(&format!("something is listening on port {port}")),
            "{out}"
        );
        assert!(out.contains("valid for about"), "{out}");
        assert!(out.contains("fingerprint starts"), "{out}");
        drop(listener);
    }

    const PASSWORD: &str = "kw7pxq2mzv";

    /// `nestwatch install args…`, headless, with this machine's name pinned so the certificate
    /// covers the same hosts on every run.
    fn install(data: &Path, args: &[&str]) -> Ran {
        let all: Vec<&str> = std::iter::once("install")
            .chain(args.iter().copied())
            .collect();
        let mut cmd = command(data, &all);
        cmd.env("NESTWATCH_PASSWORD", PASSWORD)
            // Answers the gate a reinstall now asks; a first install has nothing to check it
            // against and ignores it.
            .env("NESTWATCH_CURRENT_PASSWORD", PASSWORD)
            .env("HOSTNAME", "nw-cli-host")
            .env_remove("COMPUTERNAME");
        finish(cmd, &all.join(" "))
    }

    /// `nestwatch args…` as `install` runs it, with `current` as the answer to the password gate,
    /// or no answer at all when `None`.
    fn gated(data: &Path, args: &[&str], current: Option<&str>) -> Ran {
        let mut cmd = command(data, args);
        cmd.env("NESTWATCH_PASSWORD", PASSWORD)
            .env("HOSTNAME", "nw-cli-host")
            .env_remove("COMPUTERNAME");
        match current {
            Some(secret) => cmd.env("NESTWATCH_CURRENT_PASSWORD", secret),
            None => cmd.env_remove("NESTWATCH_CURRENT_PASSWORD"),
        };
        finish(cmd, &args.join(" "))
    }

    /// Every readable row of the audit log in `data`.
    fn audit_events(data: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(data.join("audit.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Whether the audit log in `data` holds `event` for `command`.
    fn audited(data: &Path, event: &str, command: &str) -> bool {
        audit_events(data)
            .iter()
            .any(|e| e["event"] == event && e["command"] == command)
    }

    /// A free port for `install` to bind, from outside the range the system hands to a bind on port
    /// 0.
    ///
    /// Taking one from port 0 and releasing it raced the rest of this file: the `run` server, the
    /// `doctor` listener and the held-port test all bind port 0, and could be given the number
    /// between the probe here and the install that binds it a second later — which once failed a
    /// reinstall's pre-flight on a port nothing in that test held. Below 32768 is under the
    /// ephemeral range on Linux (32768 up) and on macOS and Windows (49152 up), so no bind on port
    /// 0 can land there, and the counter keeps two tests in this binary from picking the same one.
    fn free_port() -> String {
        use std::sync::atomic::{AtomicU16, Ordering};
        // Started from the process id, so two runs at once on one machine begin far apart.
        static NEXT: AtomicU16 = AtomicU16::new(0);
        let start = 20_000 + (std::process::id() % 6_000) as u16;
        // No child may start while the probe socket exists, or it can inherit it; see `SPAWNING`.
        let _held = SPAWNING.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let port = start + NEXT.fetch_add(1, Ordering::Relaxed);
            assert!(port < 32_768, "ran out of ports below the ephemeral range");
            if std::net::TcpListener::bind(("0.0.0.0", port)).is_ok() {
                return port.to_string();
            }
        }
    }

    fn read_config(data: &Path) -> Config {
        serde_json::from_str(&std::fs::read_to_string(data.join("config.json")).unwrap()).unwrap()
    }

    fn write_config(data: &Path, config: &Config) {
        std::fs::write(
            data.join("config.json"),
            serde_json::to_string(config).unwrap(),
        )
        .unwrap();
    }

    fn fingerprint(data: &Path) -> String {
        nestwatch::cert::read_fingerprint(&data.join("cert.pem")).unwrap()
    }

    /// A first install makes the data folder and writes the settings, the certificate and the
    /// record of what is installed. Nothing ran `install` before (`O109`).
    #[test]
    fn install_writes_the_settings_the_certificate_and_the_record() {
        let scratch = ScratchDir::new("cli-install");
        let data = scratch.join("data");
        let port = free_port();
        let ran = install(&data, &["--port", &port]);
        assert_eq!(ran.code, Some(0), "{}\n{}", ran.out(), ran.stderr);

        let cfg = read_config(&data);
        assert_eq!(cfg.port.to_string(), port);
        assert!(nestwatch::auth::verify_password(
            PASSWORD,
            &cfg.password_hash
        ));
        assert!(
            cfg.tz_offset_mins.is_some(),
            "the clock is anchored at install"
        );
        assert!(
            cfg.cert_sans.contains(&"nw-cli-host".to_string()),
            "{:?}",
            cfg.cert_sans
        );
        let record: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("installed.json")).unwrap())
                .unwrap();
        assert_eq!(record["version"], env!("CARGO_PKG_VERSION"));

        let out = ran.out();
        assert!(out.contains("(service install is Windows-only"), "{out}");
        assert!(out.contains("\nInstalled."), "{out}");
        assert!(out.contains(&format!("  {}", fingerprint(&data))), "{out}");
    }

    /// A reinstall keeps the parent's settings and the certificate their devices trust, and
    /// reissues the certificate only on `--new-cert`, a changed address or a missing key.
    #[test]
    fn a_reinstall_keeps_the_settings_and_the_certificate_until_told_otherwise() {
        let scratch = ScratchDir::new("cli-reinstall");
        let data = scratch.join("data");
        let port = free_port();
        assert_eq!(install(&data, &["--port", &port]).code, Some(0));
        let first = fingerprint(&data);
        // A limit set since, and a zone recorded somewhere else.
        let mut cfg = read_config(&data);
        cfg.rules.daily_budget_mins = 95;
        cfg.tz_zone = Some("Stale Zone".into());
        write_config(&data, &cfg);

        let again = install(&data, &[]);
        assert_eq!(again.code, Some(0), "{}", again.stderr);
        assert!(again.out().contains("Keeping the existing certificate"));
        assert_eq!(fingerprint(&data), first);
        let cfg = read_config(&data);
        assert_eq!(
            cfg.port.to_string(),
            port,
            "the saved port, with no --port given"
        );
        assert_eq!(cfg.rules.daily_budget_mins, 95);
        assert_eq!(
            cfg.tz_zone, None,
            "re-recorded here, where there is no zone to record"
        );

        let renewed = install(&data, &["--new-cert"]);
        assert!(!renewed.out().contains("Keeping the existing certificate"));
        assert!(!renewed.out().contains("address changed"));
        assert_ne!(fingerprint(&data), first);

        let mut cfg = read_config(&data);
        cfg.cert_sans = vec!["10.255.255.1".into()];
        write_config(&data, &cfg);
        let before_move = fingerprint(&data);
        let moved = install(&data, &[]);
        assert!(
            moved
                .out()
                .contains("This PC's address changed (10.255.255.1 -> "),
            "{}",
            moved.out()
        );
        assert_ne!(fingerprint(&data), before_move);
        assert!(
            read_config(&data)
                .cert_sans
                .contains(&"nw-cli-host".to_string())
        );

        std::fs::remove_file(data.join("key.pem")).unwrap();
        let before_rekey = fingerprint(&data);
        let rekeyed = install(&data, &[]);
        assert!(!rekeyed.out().contains("Keeping the existing certificate"));
        assert!(!rekeyed.out().contains("address changed"));
        assert_ne!(fingerprint(&data), before_rekey);
    }

    /// Settings that are there and do not parse stop the install rather than being reset in
    /// silence, and `--reset-config` is the way through.
    #[test]
    fn an_unreadable_settings_file_stops_the_install_until_reset() {
        let scratch = ScratchDir::new("cli-install-corrupt");
        std::fs::write(scratch.join("config.json"), "{ not json").unwrap();
        let port = free_port();
        let refused = install(scratch.path(), &["--port", &port]);
        assert_eq!(refused.code, Some(1), "{}", refused.out());
        assert!(
            refused.stderr.contains("re-run with `--reset-config`"),
            "{}",
            refused.stderr
        );
        assert_eq!(
            std::fs::read_to_string(scratch.join("config.json")).unwrap(),
            "{ not json"
        );

        let reset = install(scratch.path(), &["--port", &port, "--reset-config"]);
        assert_eq!(reset.code, Some(0), "{}\n{}", reset.out(), reset.stderr);
        assert!(
            reset
                .out()
                .contains("(--reset-config: replacing the unreadable")
        );
        assert_eq!(read_config(scratch.path()).port.to_string(), port);
    }

    /// A port something else holds stops the install before it writes anything, and with nothing
    /// fixable off Windows there is no second report.
    #[test]
    fn a_held_port_stops_the_install_before_anything_is_written() {
        let scratch = ScratchDir::new("cli-install-held");
        let data = scratch.join("data");
        let held = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let ran = install(&data, &["--port", &port.to_string()]);
        assert_eq!(ran.code, Some(1), "{}", ran.out());
        assert!(
            ran.stderr
                .contains("pre-flight checks failed — nothing was installed"),
            "{}",
            ran.stderr
        );
        assert!(
            ran.out()
                .contains(&format!("port {port} is already in use"))
        );
        assert!(!ran.out().contains("Still outstanding"), "{}", ran.out());
        assert!(!data.exists(), "nothing may be written");
        drop(held);
    }

    /// Devices signed in before an install stay signed in, and say so, unless
    /// `--revoke-sessions` signs them out while the service is stopped.
    #[test]
    fn a_reinstall_keeps_devices_signed_in_unless_told_to_sign_them_out() {
        use nestwatch::sessionstore::FileSessionStore;
        let scratch = ScratchDir::new("cli-install-sessions");
        let sessions = scratch.join("sessions.json");
        seed_session(&sessions);
        let live = || FileSessionStore::new(sessions.clone()).snapshot().len();
        assert_eq!(live(), 1);

        let kept = install(scratch.path(), &["--port", &free_port()]);
        assert!(
            kept.out().contains("1 device is still signed in"),
            "{}",
            kept.out()
        );
        assert_eq!(live(), 1);

        let revoked = install(scratch.path(), &["--revoke-sessions"]);
        assert!(
            revoked.out().contains("Signed out 1 device."),
            "{}",
            revoked.out()
        );
        assert_eq!(live(), 0);
    }

    /// One live session in `sessions`, as a device signed in a moment ago would leave.
    fn seed_session(sessions: &Path) {
        use nestwatch::sessionstore::FileSessionStore;
        let mut record = tower_sessions::session::Record {
            id: tower_sessions::session::Id::default(),
            data: std::collections::HashMap::new(),
            expiry_date: tower_sessions::cookie::time::OffsetDateTime::now_utc()
                + tower_sessions::cookie::time::Duration::days(30),
        };
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(tower_sessions::SessionStore::create(
                &FileSessionStore::new(sessions.to_path_buf()),
                &mut record,
            ))
            .unwrap();
    }

    /// The recovery code a run printed, as printed.
    fn code_in(out: &str) -> String {
        out.lines()
            .find_map(|line| line.strip_prefix("  Recovery code: "))
            .expect("a recovery code is printed")
            .to_string()
    }

    /// `uninstall` removes the record of what was installed and keeps the settings, and
    /// `--purge` removes the data folder too.
    #[test]
    fn uninstall_keeps_the_settings_unless_purged() {
        let scratch = ScratchDir::new("cli-uninstall");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));

        let ran = gated(&data, &["uninstall"], Some(PASSWORD));
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(ran.out().contains("(service uninstall is Windows-only)"));
        assert!(ran.out().contains("\nUninstalled."));
        assert!(!data.join("installed.json").exists());
        assert!(
            data.join("config.json").exists(),
            "settings stay without --purge"
        );

        let purged = gated(&data, &["uninstall", "--purge"], Some(PASSWORD));
        assert_eq!(purged.code, Some(0), "{}", purged.stderr);
        assert!(!data.exists());
    }

    /// A reinstall with the wrong current password stops before it changes anything, names both
    /// ways back, and leaves a row in the audit log.
    #[test]
    fn a_reinstall_with_the_wrong_current_password_changes_nothing() {
        let scratch = ScratchDir::new("cli-gate-install");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
        let before = std::fs::read(data.join("config.json")).unwrap();
        let ran = gated(&data, &["install"], Some("not-the-password-9"));
        assert_ne!(ran.code, Some(0), "{}", ran.out());
        assert!(
            ran.stderr.contains("recovery code") && ran.stderr.contains("--forgot-password"),
            "{}",
            ran.stderr
        );
        assert!(
            !ran.stderr.contains("No terminal to ask on"),
            "the variable was set, just wrong, so the refusal must not say to set it: {}",
            ran.stderr
        );
        assert!(
            ran.stderr
                .contains("NESTWATCH_CURRENT_PASSWORD is set, but"),
            "the refusal names the variable as what was wrong: {}",
            ran.stderr
        );
        assert!(
            ran.out()
                .contains("Answering the password question from NESTWATCH_CURRENT_PASSWORD."),
            "{}",
            ran.out()
        );
        assert_eq!(std::fs::read(data.join("config.json")).unwrap(), before);
        assert!(audited(&data, "maintenance_refused", "install"));
    }

    /// `uninstall` with the wrong current password removes nothing.
    #[test]
    fn uninstall_with_the_wrong_current_password_removes_nothing() {
        let scratch = ScratchDir::new("cli-gate-uninstall");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
        let ran = gated(&data, &["uninstall"], Some("not-the-password-9"));
        assert_ne!(ran.code, Some(0), "{}", ran.out());
        assert!(
            data.join("installed.json").exists(),
            "the install record must survive a refusal"
        );
        assert!(audited(&data, "maintenance_refused", "uninstall"));
    }

    /// With no terminal to ask on and no variable set, the gate refuses at once and names the
    /// variable, instead of waiting for an answer nobody can give. stdin is null here; `finish`
    /// fails the test if the run is still going after its deadline.
    #[test]
    fn without_a_terminal_or_the_variable_the_gate_refuses_instead_of_waiting() {
        let scratch = ScratchDir::new("cli-gate-headless");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
        let ran = gated(&data, &["uninstall"], None);
        assert_ne!(ran.code, Some(0), "{}", ran.out());
        assert!(
            ran.stderr.contains("NESTWATCH_CURRENT_PASSWORD"),
            "{}",
            ran.stderr
        );
        assert!(data.join("installed.json").exists());
    }

    /// A first install prints a recovery code. Typed sloppily, it gets through once, is replaced by
    /// a new one there and then, and is refused after that.
    #[test]
    fn a_fresh_install_prints_a_recovery_code_that_works_once() {
        let scratch = ScratchDir::new("cli-code-once");
        let data = scratch.join("data");
        let first = install(&data, &["--port", &free_port()]);
        assert_eq!(first.code, Some(0), "{}", first.stderr);
        let a = code_in(&first.out());
        assert!(data.join("recovery.hash").exists());
        let sloppy = a.to_lowercase().replace('-', " ");
        let used = gated(&data, &["install"], Some(&sloppy));
        assert_eq!(used.code, Some(0), "{}", used.stderr);
        let b = code_in(&used.out());
        assert_ne!(a, b);
        assert!(audited(&data, "recovery_code_used", "install"));
        assert_ne!(
            gated(&data, &["install"], Some(&a)).code,
            Some(0),
            "a used code is refused"
        );
        assert_eq!(
            gated(&data, &["install"], Some(&b)).code,
            Some(0),
            "the new one works"
        );
    }

    /// A recovery code is spent the moment it is accepted, as it is for `uninstall` and `unlock`: a
    /// run that then stops has still replaced it and shown the new one.
    #[test]
    fn a_recovery_code_is_spent_even_when_the_install_then_stops() {
        let scratch = ScratchDir::new("cli-code-stopped");
        let data = scratch.join("data");
        let a = code_in(&install(&data, &["--port", &free_port()]).out());
        let held = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
        let port = held.local_addr().unwrap().port().to_string();
        let stopped = gated(&data, &["install", "--port", &port], Some(&a));
        assert_eq!(stopped.code, Some(1), "{}", stopped.out());
        assert!(
            stopped.stderr.contains("pre-flight checks failed"),
            "{}",
            stopped.stderr
        );
        let b = code_in(&stopped.out());
        drop(held);
        let old = gated(&data, &["unlock"], Some(&a)).stderr;
        assert!(
            old.contains("needs your current dashboard password"),
            "{old}"
        );
        let new = gated(&data, &["unlock"], Some(&b)).stderr;
        assert!(
            new.contains("only available on Windows"),
            "past the gate: {new}"
        );
    }

    /// A reset that fails after the new password is saved is finished by the next `install`, which
    /// is asked for by that new password and so looks like any other: every device is signed out
    /// and the recovery code is replaced. Once finished, it is not done again.
    #[test]
    fn a_reset_that_failed_partway_is_finished_by_the_next_install() {
        use nestwatch::sessionstore::FileSessionStore;
        const NEW: &str = "another-pass-42";
        let scratch = ScratchDir::new("cli-forgot-partway");
        let data = scratch.path();
        let a = code_in(&install(data, &["--port", &free_port()]).out());
        let sessions = scratch.join("sessions.json");
        seed_session(&sessions);
        let live = || FileSessionStore::new(sessions.clone()).snapshot().len();
        let run = |args: &[&str]| {
            let mut cmd = command(data, args);
            cmd.env("NESTWATCH_PASSWORD", NEW)
                .env("NESTWATCH_CURRENT_PASSWORD", NEW)
                .env("HOSTNAME", "nw-cli-host")
                .env_remove("COMPUTERNAME");
            finish(cmd, &args.join(" "))
        };

        // A folder where the certificate should be stops the run between saving the password and
        // starting the service.
        let cert = data.join("cert.pem");
        let kept = std::fs::read(&cert).unwrap();
        std::fs::remove_file(&cert).unwrap();
        std::fs::create_dir(&cert).unwrap();
        let failed = run(&["install", "--forgot-password"]);
        assert_ne!(failed.code, Some(0), "{}", failed.out());
        assert_eq!(live(), 1, "the failed run signed nobody out");
        std::fs::remove_dir(&cert).unwrap();
        std::fs::write(&cert, kept).unwrap();

        let finished = run(&["install"]);
        assert_eq!(finished.code, Some(0), "{}", finished.stderr);
        assert_eq!(live(), 0, "the reset signs every device out");
        assert_ne!(
            code_in(&finished.out()),
            a,
            "and replaces the recovery code"
        );

        seed_session(&sessions);
        let ordinary = run(&["install"]);
        assert_eq!(ordinary.code, Some(0), "{}", ordinary.stderr);
        assert_eq!(live(), 1, "a finished reset is not done again");
        assert!(!ordinary.out().contains("Recovery code: "));
        let resets = audit_events(data)
            .iter()
            .filter(|e| e["event"] == "password_reset")
            .count();
        assert_eq!(resets, 1, "one reset, one row");
    }

    /// A reinstall with the password leaves the recovery code alone and prints none.
    #[test]
    fn a_reinstall_with_the_password_keeps_the_recovery_code() {
        let scratch = ScratchDir::new("cli-code-kept");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
        let hash = std::fs::read(data.join("recovery.hash")).unwrap();
        let again = install(&data, &[]);
        assert_eq!(again.code, Some(0), "{}", again.stderr);
        assert!(!again.out().contains("Recovery code:"), "{}", again.out());
        assert_eq!(std::fs::read(data.join("recovery.hash")).unwrap(), hash);
    }

    /// `install --forgot-password` asks for neither secret, keeps the settings, signs every device
    /// out, replaces the recovery code and records the reset. The old password and the old code
    /// stop working; the new password works.
    #[test]
    fn forgot_password_needs_neither_secret_and_signs_every_device_out() {
        use nestwatch::sessionstore::FileSessionStore;
        let scratch = ScratchDir::new("cli-forgot");
        let port = free_port();
        let a = code_in(&install(scratch.path(), &["--port", &port]).out());
        let sessions = scratch.join("sessions.json");
        seed_session(&sessions);
        let mut cmd = command(scratch.path(), &["install", "--forgot-password"]);
        cmd.env("NESTWATCH_PASSWORD", "another-pass-42")
            .env("HOSTNAME", "nw-cli-host")
            .env_remove("COMPUTERNAME");
        let reset = finish(cmd, "install --forgot-password");
        assert_eq!(reset.code, Some(0), "{}", reset.stderr);
        assert!(
            reset.out().contains("Signed out 1 device."),
            "{}",
            reset.out()
        );
        assert_eq!(FileSessionStore::new(sessions).snapshot().len(), 0);
        assert_ne!(code_in(&reset.out()), a);
        assert_eq!(
            read_config(scratch.path()).port.to_string(),
            port,
            "settings survive"
        );
        assert!(
            audit_events(scratch.path())
                .iter()
                .any(|e| e["event"] == "password_reset")
        );
        assert_ne!(
            gated(scratch.path(), &["install"], Some(&a)).code,
            Some(0),
            "the old code is replaced"
        );
        assert_ne!(
            gated(scratch.path(), &["install"], Some(PASSWORD)).code,
            Some(0),
            "the old password is gone"
        );
        assert_eq!(
            gated(scratch.path(), &["install"], Some("another-pass-42")).code,
            Some(0)
        );
    }

    /// On a machine with nothing installed, `--forgot-password` is an ordinary first install: it
    /// prints a code and records no reset.
    #[test]
    fn forgot_password_on_a_fresh_machine_is_a_plain_install() {
        let scratch = ScratchDir::new("cli-forgot-fresh");
        let ran = install(
            scratch.path(),
            &["--forgot-password", "--port", &free_port()],
        );
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        code_in(&ran.out());
        assert!(
            !audit_events(scratch.path())
                .iter()
                .any(|e| e["event"] == "password_reset")
        );
    }

    /// `uninstall` takes the recovery code too, and replaces it on the spot, so the code it spent
    /// cannot be used again by whoever saw it typed.
    #[test]
    fn uninstall_accepts_the_recovery_code_and_issues_a_new_one() {
        let scratch = ScratchDir::new("cli-code-uninstall");
        let data = scratch.join("data");
        let a = code_in(&install(&data, &["--port", &free_port()]).out());
        let ran = gated(&data, &["uninstall"], Some(&a));
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        let b = code_in(&ran.out());
        let stored = std::fs::read_to_string(data.join("recovery.hash")).unwrap();
        assert!(
            nestwatch::auth::verify_password(&b.replace('-', ""), stored.trim()),
            "the hash is of the ungrouped code"
        );
        assert!(!nestwatch::auth::verify_password(
            &a.replace('-', ""),
            stored.trim()
        ));
    }

    /// `uninstall --purge` given the recovery code prints no new one: the purge deletes where it
    /// would be kept, so the parent would write down a code that opens nothing. The purge says the
    /// password and the code go with everything else.
    #[test]
    fn a_purge_with_the_recovery_code_prints_no_new_code() {
        let scratch = ScratchDir::new("cli-code-purge");
        let data = scratch.join("data");
        let code = code_in(&install(&data, &["--port", &free_port()]).out());
        let ran = gated(&data, &["uninstall", "--purge"], Some(&code));
        assert_eq!(ran.code, Some(0), "{}", ran.stderr);
        assert!(!data.exists());
        let out = ran.out();
        assert!(!out.contains("Recovery code: "), "{out}");
        assert!(out.contains("the password and the recovery code"), "{out}");
    }

    /// `unlock` asks for the password before anything else, and records a refusal. Past the gate,
    /// off Windows there is no service to unlock, and it says so rather than claiming success.
    #[test]
    fn unlock_asks_for_the_password_first_and_is_windows_only() {
        let scratch = ScratchDir::new("cli-unlock");
        let data = scratch.join("data");
        assert_eq!(install(&data, &["--port", &free_port()]).code, Some(0));
        let refused = gated(&data, &["unlock"], Some("not-the-password-9"));
        assert_ne!(refused.code, Some(0), "{}", refused.out());
        assert!(audited(&data, "maintenance_refused", "unlock"));
        let passed = gated(&data, &["unlock"], Some(PASSWORD));
        assert_ne!(passed.code, Some(0), "{}", passed.out());
        assert!(
            passed.stderr.contains("only available on Windows"),
            "{}",
            passed.stderr
        );
        assert_eq!(
            gated(&data, &["unlock", "--now"], Some(PASSWORD)).code,
            Some(2),
            "unknown options are refused"
        );
    }
}
