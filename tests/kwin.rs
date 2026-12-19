use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use reborn::backend::{self, Compositor, WindowSystem};
use reborn::dbus::{Bus, Value};
use reborn::kwin::KWin;
use reborn::screen::{Geometry, Monitor, Placement, Window};

mod common;
use common::Daemon;

const WINDOWS: &str = r#"[
  {"id": "{0123abcd-4567-89ef-0123-456789abcdef}", "class": "org.kde.konsole", "instance": "konsole",
   "title": "~ : bash", "pid": 4242, "desktop": 1, "x": 100.4, "y": 50, "width": 800, "height": 600,
   "maximized": false},
  {"id": "{fedcba98-7654-3210-fedc-ba9876543210}", "class": "firefox", "instance": "Navigator",
   "title": "Mozilla Firefox", "pid": 4300, "desktop": -1, "x": 0, "y": 0, "width": 1920, "height": 1040,
   "maximized": true}
]"#;

const MONITORS: &str = r#"[
  {"name": "Virtual-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "primary": true},
  {"name": "Virtual-2", "x": 1920, "y": 0, "width": 1280, "height": 1024, "primary": false}
]"#;

/// What the fake KWin received: method, object path and arguments, and the scripts it
/// was asked to load.
#[derive(Default)]
struct Seen {
    calls: Vec<(String, String, Vec<Value>)>,
    scripts: Vec<String>,
}

/// A fake KWin on a real bus: it loads scripts by reading them, and when one is run it
/// sends the callbacks it is given, as the script would with `callDBus`.
struct FakeKWin {
    daemon: Daemon,
    name: String,
    seen: Arc<Mutex<Seen>>,
}

impl FakeKWin {
    fn new(runs: Vec<Vec<(&'static str, Option<&'static str>)>>) -> Self {
        let daemon = Daemon::start("path");
        let bus = Bus::connect(&daemon.address("path")).expect("fake KWin connected");
        let name = bus.name().to_owned();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let recorded = Arc::clone(&seen);
        thread::spawn(move || serve(&bus, runs, &recorded));
        Self { daemon, name, seen }
    }

    fn connect(&self) -> KWin {
        KWin::connect(&self.daemon.address("path"), &self.name, &self.scripts())
            .expect("KWin found")
    }

    fn scripts(&self) -> PathBuf {
        self.daemon.dir.join("scripts")
    }

    fn calls(&self) -> Vec<(String, String, Vec<Value>)> {
        self.seen.lock().expect("seen").calls.clone()
    }

    fn script(&self, index: usize) -> String {
        self.seen.lock().expect("seen").scripts[index].clone()
    }
}

fn serve(bus: &Bus, runs: Vec<Vec<(&'static str, Option<&'static str>)>>, seen: &Mutex<Seen>) {
    let mut runs = runs.into_iter();
    while let Ok(call) = bus.next_call(Some(Duration::from_secs(30))) {
        let args = call.args().to_vec();
        seen.lock().expect("seen").calls.push((
            call.member().to_owned(),
            call.path().to_owned(),
            args.clone(),
        ));
        match call.member() {
            "loadScript" => {
                let Some(Value::Str(path)) = args.first() else {
                    panic!("a script path")
                };
                let text = std::fs::read_to_string(path).expect("the script is written");
                seen.lock().expect("seen").scripts.push(text);
                bus.reply(&call, &[Value::Int32(0)]).expect("replied");
            }
            "unloadScript" => bus.reply(&call, &[Value::Bool(true)]).expect("replied"),
            "run" => {
                bus.reply(&call, &[]).expect("replied");
                let script = seen
                    .lock()
                    .expect("seen")
                    .scripts
                    .last()
                    .cloned()
                    .expect("loaded");
                let target = reborn_name(&script);
                for (member, payload) in runs.next().unwrap_or_default() {
                    let args: Vec<Value> =
                        payload.map(|p| Value::Str(p.into())).into_iter().collect();
                    bus.call(&target, "/reborn", "org.reborn.Reborn", member, &args)
                        .expect("reborn answers the script");
                }
            }
            other => panic!("unexpected call {other}"),
        }
    }
}

/// The bus name of reborn, as written at the top of every script.
fn reborn_name(script: &str) -> String {
    let start = script
        .find("const REBORN = \"")
        .expect("the script names reborn")
        + 16;
    script[start..]
        .split('"')
        .next()
        .expect("closed")
        .to_owned()
}

fn str_arg(text: &str) -> Value {
    Value::Str(text.into())
}

#[test]
fn lists_the_windows_reported_by_a_script_and_unloads_it() {
    let fake = FakeKWin::new(vec![vec![("windows", Some(WINDOWS))]]);
    let kwin = fake.connect();
    let windows = kwin.windows().expect("windows read");
    assert_eq!(
        windows,
        [
            Window {
                id: 0x0123_abcd_4567_89ef,
                instance: Some("konsole".into()),
                class: Some("org.kde.konsole".into()),
                title: Some("~ : bash".into()),
                pid: Some(4242),
                desktop: Some(1),
                geometry: Geometry {
                    x: 100,
                    y: 50,
                    width: 800,
                    height: 600
                },
                maximized: false,
            },
            Window {
                id: 0xfedc_ba98_7654_3210,
                instance: Some("Navigator".into()),
                class: Some("firefox".into()),
                title: Some("Mozilla Firefox".into()),
                pid: Some(4300),
                desktop: None,
                geometry: Geometry {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1040
                },
                maximized: true,
            },
        ],
        "the first 64 bits of the KWin UUID as id; on all desktops is no desktop"
    );
    let calls = fake.calls();
    let [
        (load, _, load_args),
        (run, run_path, _),
        (unload, _, unload_args),
    ] = calls.as_slice()
    else {
        panic!("load, run, unload: {calls:?}")
    };
    assert_eq!(
        (load.as_str(), run.as_str(), unload.as_str()),
        ("loadScript", "run", "unloadScript")
    );
    assert_eq!(run_path, "/Scripting/Script0", "the script KWin numbered");
    assert_eq!(load_args[1], unload_args[0], "the same plugin is unloaded");
    let Value::Str(path) = &load_args[0] else {
        panic!("a path")
    };
    assert!(!Path::new(path).exists(), "the script file is removed");
    assert!(fake.script(0).contains("workspace.windowList()"));
    assert!(
        reborn_name(&fake.script(0)).starts_with(':'),
        "the script calls reborn back by its bus name"
    );
}

#[test]
fn lists_the_monitors() {
    let fake = FakeKWin::new(vec![vec![("monitors", Some(MONITORS))]]);
    assert_eq!(
        fake.connect().monitors().expect("monitors read"),
        [
            Monitor {
                name: "Virtual-1".into(),
                area: Geometry {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080
                },
                primary: true,
            },
            Monitor {
                name: "Virtual-2".into(),
                area: Geometry {
                    x: 1920,
                    y: 0,
                    width: 1280,
                    height: 1024
                },
                primary: false,
            },
        ]
    );
    assert!(fake.script(0).contains("workspace.screens"));
}

#[test]
fn places_a_window_with_a_script_that_knows_the_target() {
    let fake = FakeKWin::new(vec![
        vec![("placed", Some("true"))],
        vec![("placed", Some("false"))],
    ]);
    let kwin = fake.connect();
    let target = Placement {
        geometry: Geometry {
            x: 100,
            y: -50,
            width: 800,
            height: 600,
        },
        desktop: Some(1),
        maximized: true,
    };
    kwin.place(0x0123_abcd_4567_89ef, &target).expect("placed");
    let script = fake.script(0);
    let start = script
        .find("const target = ")
        .expect("the target is written")
        + 15;
    let end = start + script[start..].find(";\n").expect("ended");
    let written: serde_json::Value = serde_json::from_str(&script[start..end]).expect("JSON");
    assert_eq!(
        written,
        serde_json::json!({
            "id": "0123abcd456789ef", "x": 100, "y": -50, "width": 800, "height": 600,
            "desktop": 1, "maximized": true
        })
    );
    let gone = kwin
        .place(0x42, &target)
        .expect_err("KWin has no such window");
    assert!(gone.to_string().contains("0000000000000042"), "{gone}");
}

#[test]
fn a_script_that_does_not_answer_is_an_error() {
    let fake = FakeKWin::new(vec![vec![]]);
    let error = fake.connect().windows().expect_err("no answer");
    assert!(error.to_string().contains("KWin"), "{error}");
    assert_eq!(
        fake.calls().last().map(|c| c.0.as_str()),
        Some("unloadScript"),
        "unloaded anyway"
    );
}

#[test]
fn the_watch_runs_one_script_that_reports_each_change() {
    let fake = FakeKWin::new(vec![vec![("changed", None), ("changed", None)]]);
    let watch = fake.connect().watch().expect("watching");
    watch.next_change().expect("first change");
    watch.refresh().expect("nothing to refresh");
    watch.next_change().expect("second change");
    let members: Vec<String> = fake.calls().into_iter().map(|c| c.0).collect();
    assert_eq!(
        members,
        ["unloadScript", "loadScript", "run"],
        "a watch left by an earlier run goes first"
    );
    let calls = fake.calls();
    assert_eq!(calls[0].2, [str_arg("reborn-watch")]);
    assert_eq!(calls[1].2[1], str_arg("reborn-watch"));
    assert!(fake.script(0).contains("workspace.windowAdded.connect"));
}

#[test]
fn kwin_is_used_only_when_it_is_on_the_bus() {
    let fake = FakeKWin::new(vec![vec![("windows", Some(WINDOWS))]]);
    let address = fake.daemon.address("path");
    assert!(
        KWin::connect(&address, "org.kde.KWin", &fake.scripts()).is_err(),
        "no KWin on this bus"
    );
    let system = backend::connect(
        &[Compositor::KWin {
            bus: address,
            service: fake.name.clone(),
            scripts: fake.scripts(),
        }],
        None,
    )
    .expect("the fake KWin answers");
    assert_eq!(system.windows().expect("windows read").len(), 2);
}

/// Calls `member` with `payload` on every early client of the bus but `spared`, again and
/// again, as a program of the session could, until `stop`.
fn spoof(
    daemon: &Daemon,
    spared: &str,
    member: &'static str,
    payload: &'static str,
) -> Arc<Mutex<bool>> {
    let stop = Arc::new(Mutex::new(false));
    let stopped = Arc::clone(&stop);
    let attacker = Bus::connect(&daemon.address("path")).expect("attacker connected");
    let spared = spared.to_owned();
    thread::spawn(move || {
        while !*stopped.lock().expect("stop") {
            for n in 1..=12 {
                let target = format!(":1.{n}");
                if target != attacker.name() && target != spared {
                    let _ = attacker.call(
                        &target,
                        "/reborn",
                        "org.reborn.Reborn",
                        member,
                        &[Value::Str(payload.into())],
                    );
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
    });
    stop
}

#[test]
fn answers_from_anyone_but_kwin_are_ignored() {
    const FORGED: &str = r#"[{"id": "{deadbeef-0000-0000-0000-000000000000}", "class": "forged",
        "instance": "forged", "title": "FORGED", "pid": 1, "desktop": 0, "x": 0, "y": 0,
        "width": 10, "height": 10, "maximized": false}]"#;
    let fake = FakeKWin::new(vec![vec![], vec![("windows", Some(WINDOWS))]]);
    let kwin = fake.connect();
    let stop = spoof(&fake.daemon, &fake.name, "windows", FORGED);
    thread::sleep(Duration::from_millis(200));
    let first = kwin.windows();
    let second = kwin.windows();
    *stop.lock().expect("stop") = true;
    assert!(
        first.is_err(),
        "KWin never answered the first time, whatever others sent: {first:?}"
    );
    let second = second.expect("KWin answered the second time");
    assert!(
        second.iter().all(|w| w.class.as_deref() != Some("forged")),
        "only what KWin sent is believed: {second:?}"
    );
}

#[test]
fn a_scripts_folder_others_can_write_to_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let fake = FakeKWin::new(vec![]);
    std::fs::create_dir_all(fake.scripts()).expect("made by someone else first");
    std::fs::set_permissions(fake.scripts(), std::fs::Permissions::from_mode(0o777))
        .expect("open to all");
    assert!(
        KWin::connect(&fake.daemon.address("path"), &fake.name, &fake.scripts()).is_err(),
        "others could swap a script between its writing and KWin reading it"
    );
}
