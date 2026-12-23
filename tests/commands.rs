use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::screen::{Geometry, Placement};
use reborn::session::{Previous, Session};
use reborn::snapshot::{App, FORMAT_VERSION, SavedWindow, Snapshot};
use reborn::store::Store;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-commands-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in ["home", "state", "data/applications", "sysdata"] {
            fs::create_dir_all(root.join(dir)).expect("fake home");
        }
        Self(root)
    }

    fn reborn(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_reborn"))
            .args(args)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env("HOME", self.0.join("home"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_DATA_DIRS", self.0.join("sysdata"))
            .output()
            .expect("the reborn binary runs")
    }

    fn state(&self) -> PathBuf {
        self.0.join("state/reborn")
    }

    fn save(&self, snapshot: &Snapshot) {
        Store::new(&self.state().join("snapshots"), 5)
            .save(&snapshot.to_json().expect("serializable"))
            .expect("saved");
    }

    fn app(&self, id: &str, exec: &str) {
        fs::write(
            self.0.join("data/applications").join(id),
            format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={exec}\n",
                id.trim_end_matches(".desktop")
            ),
        )
        .expect("desktop entry");
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn app(id: &str, cwd: &Path, windows: usize) -> App {
    App {
        desktop_id: id.into(),
        name: id.trim_end_matches(".desktop").into(),
        cwd: cwd.to_path_buf(),
        folders: Vec::new(),
        windows: (0..windows)
            .map(|_| SavedWindow {
                title: None,
                monitor: None,
                placement: Placement {
                    geometry: Geometry {
                        x: 0,
                        y: 0,
                        width: 100,
                        height: 100,
                    },
                    desktop: None,
                    maximized: false,
                },
            })
            .collect(),
    }
}

fn snapshot(apps: Vec<App>) -> Snapshot {
    Snapshot {
        version: FORMAT_VERSION,
        taken_at: 0,
        monitors: vec![],
        apps,
    }
}

#[test]
fn help_lists_every_command() {
    let out = Home::new().reborn(&["--help"]);
    let help = stdout(&out);
    for command in [
        "daemon",
        "status",
        "list",
        "restore [--dry-run]",
        "forget",
        "end",
        "update [--once | --on | --off]",
        "banner",
    ] {
        assert!(help.contains(command), "{command} is documented:\n{help}");
    }
}

#[test]
fn status_on_a_fresh_install() {
    let out = Home::new().reborn(&["status"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("session: not started"), "{text}");
    assert!(text.contains("no snapshot yet"), "{text}");
    assert!(text.contains("quarantine: none"), "{text}");
    assert!(
        text.contains("session management: not a Wayland session"),
        "{text}"
    );
}

#[test]
fn status_summarizes_the_last_snapshot_and_the_quarantine() {
    let home = Home::new();
    home.save(&snapshot(vec![
        app("kitty.desktop", Path::new("/"), 2),
        app("firefox.desktop", Path::new("/"), 1),
    ]));
    fs::write(
        home.state().join("quarantine.json"),
        br#"["crashy.desktop"]"#,
    )
    .expect("quarantine");
    let text = stdout(&home.reborn(&["status"]));
    assert!(text.contains("2 applications, 3 windows"), "{text}");
    assert!(text.contains("quarantine: crashy.desktop"), "{text}");
}

#[test]
fn list_shows_the_saved_applications() {
    let home = Home::new();
    assert!(
        stdout(&home.reborn(&["list"])).contains("no snapshot yet"),
        "nothing saved yet"
    );
    home.save(&snapshot(vec![app(
        "kitty.desktop",
        Path::new("/home/ash/work"),
        2,
    )]));
    let out = home.reborn(&["list"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("kitty (kitty.desktop): 2 windows"), "{text}");
    assert!(text.contains("/home/ash/work"), "{text}");
}

#[test]
fn list_and_dry_run_escape_control_characters_in_saved_names_and_paths() {
    let home = Home::new();
    let cwd = home.0.join("work\x1b[31m");
    fs::create_dir(&cwd).expect("control-character folder");
    home.app("probe.desktop", "true");
    let mut saved = app("probe.desktop", &cwd, 1);
    saved.name = "probe\x1b[31m".into();
    home.save(&snapshot(vec![saved]));

    for args in [&["list"][..], &["restore", "--dry-run"][..]] {
        let out = home.reborn(args);
        assert!(out.status.success(), "{}", stderr(&out));
        let text = stdout(&out);
        assert!(
            !text.contains('\x1b'),
            "terminal escape reached output: {text:?}"
        );
        assert!(text.contains("work\\u{1b}[31m"), "{text:?}");
    }
    assert!(stdout(&home.reborn(&["list"])).contains("probe\\u{1b}[31m"));
}

#[test]
fn a_broken_snapshot_is_reported() {
    let home = Home::new();
    let store = Store::new(&home.state().join("snapshots"), 5);
    store.save(b"{ not a snapshot").expect("saved");
    let out = home.reborn(&["list"]);
    assert_eq!(out.status.code(), Some(1), "an error, not an empty session");
    assert!(
        stderr(&out).contains("not a valid snapshot"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_dry_run_shows_the_plan_and_starts_nothing() {
    let home = Home::new();
    let witness = home.0.join("started");
    home.app("probe.desktop", &format!("touch {}", witness.display()));
    home.app("crashy.desktop", "crashy");
    home.save(&snapshot(vec![
        app("probe.desktop", &home.0, 1),
        app("crashy.desktop", &home.0, 1),
        app("gone.desktop", &home.0, 1),
    ]));
    fs::write(
        home.state().join("quarantine.json"),
        br#"["crashy.desktop"]"#,
    )
    .expect("quarantine");

    let out = home.reborn(&["restore", "--dry-run"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(
        text.contains(&format!("would start: probe: touch {}", witness.display())),
        "{text}"
    );
    assert!(
        text.contains("skipped: crashy.desktop (quarantined)"),
        "{text}"
    );
    assert!(
        text.contains("skipped: gone.desktop (not installed)"),
        "{text}"
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!witness.exists(), "a dry run starts nothing");
}

#[test]
fn forget_erases_snapshots_journal_and_quarantine() {
    let home = Home::new();
    home.save(&snapshot(vec![app("kitty.desktop", Path::new("/"), 1)]));
    home.save(&snapshot(vec![app("kitty.desktop", Path::new("/"), 2)]));
    fs::write(
        home.state().join("quarantine.json"),
        br#"["crashy.desktop"]"#,
    )
    .expect("quarantine");
    fs::write(
        home.state().join("restore.json"),
        br#"{"session_started_at":1,"launched":[]}"#,
    )
    .expect("journal");

    let out = home.reborn(&["forget"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("forgot 2 snapshots"),
        "{}",
        stdout(&out)
    );
    assert!(
        !home.state().join("quarantine.json").exists(),
        "quarantine erased"
    );
    assert!(
        !home.state().join("restore.json").exists(),
        "journal erased"
    );
    assert!(
        stdout(&home.reborn(&["list"])).contains("no snapshot yet"),
        "snapshots erased"
    );
}

#[test]
fn end_marks_the_session_as_ended_properly() {
    let home = Home::new();
    let failed = home.reborn(&["end"]);
    assert_eq!(failed.status.code(), Some(1), "no session to end");
    assert!(
        stderr(&failed).contains("no session was begun"),
        "{}",
        stderr(&failed)
    );

    fs::create_dir_all(home.state()).expect("state directory");
    let session = Session::new(&home.state().join("session.json"));
    session.begin("boot-a", 1).expect("begin");
    let out = home.reborn(&["end"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        session.begin("boot-b", 2).expect("begin"),
        Previous::Clean,
        "a voluntary shutdown is not restored"
    );
}

#[test]
fn restoring_needs_a_display() {
    let home = Home::new();
    home.save(&snapshot(vec![]));
    let out = home.reborn(&["restore"]);
    assert_eq!(out.status.code(), Some(1), "an error, clearly reported");
    assert!(stderr(&out).contains("X server"), "{}", stderr(&out));
}

#[test]
fn extra_arguments_are_refused() {
    let out = Home::new().reborn(&["list", "everything"]);
    assert_eq!(out.status.code(), Some(2), "usage error");
    assert!(
        stderr(&out).contains("unknown argument: list everything"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn a_second_daemon_leaves_the_running_one_alone() {
    let home = Home::new();
    fs::create_dir_all(home.state()).expect("state directory");
    let marker = home.state().join("session.json");
    Session::new(&marker)
        .begin("the-boot-of-the-first", 1)
        .expect("a session");
    let before = fs::read(&marker).expect("marker");
    let lock = home.state().join("daemon.lock");
    let mut first = Command::new("flock")
        .arg(&lock)
        .args(["sleep", "30"])
        .spawn()
        .expect("flock holds the lock as a running daemon would");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while Command::new("flock")
        .args(["-n"])
        .arg(&lock)
        .arg("true")
        .status()
        .expect("flock runs")
        .success()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the lock is never taken"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let out = home.reborn(&["daemon"]);
    let _ = first.kill();
    let _ = first.wait();
    assert!(out.status.success(), "not an error: {}", stderr(&out));
    assert!(stderr(&out).contains("already running"), "{}", stderr(&out));
    assert_eq!(
        fs::read(&marker).expect("marker"),
        before,
        "the session of the running daemon is left as it is"
    );
}

#[test]
fn a_daemon_lock_that_is_a_link_is_refused() {
    let home = Home::new();
    fs::create_dir_all(home.state()).expect("state directory");
    let target = home.0.join("elsewhere");
    fs::write(&target, b"").expect("target");
    std::os::unix::fs::symlink(&target, home.state().join("daemon.lock")).expect("link");
    let out = home.reborn(&["daemon"]);
    assert!(
        !out.status.success() && stderr(&out).contains("daemon.lock"),
        "the daemon does not take a lock it was pointed to: {}",
        stderr(&out)
    );
}
