use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use reborn::backend::{self, Compositor, WindowSystem};
use reborn::dbus::{Bus, Value};
use reborn::gnome::Gnome;
use reborn::screen::{Geometry, Monitor, Placement, Window};

mod common;
use common::Daemon;

const WINDOWS: &str = r#"[
  {"id": 2042, "class": "org.gnome.Ptyxis", "instance": "ptyxis", "title": "~ : bash",
   "pid": 4242, "desktop": 1, "x": 100, "y": 50, "width": 800, "height": 600, "maximized": false},
  {"id": 2043, "class": "firefox", "instance": "Navigator", "title": "", "pid": 0,
   "desktop": -1, "x": 0, "y": 32, "width": 1920, "height": 1048, "maximized": true}
]"#;

const MONITORS: &str = r#"[
  {"name": "Meta-0", "x": 0, "y": 0, "width": 1920, "height": 1080, "primary": true}
]"#;

/// What the fake extension received: method and arguments.
type Seen = Arc<Mutex<Vec<(String, Vec<Value>)>>>;

/// A fake reborn GNOME Shell extension on a real bus.
struct FakeShell {
    daemon: Daemon,
    name: String,
    seen: Seen,
}

impl FakeShell {
    fn new(placed: bool, changes: usize) -> Self {
        let daemon = Daemon::start("path");
        let bus = Bus::connect(&daemon.address("path")).expect("fake shell connected");
        for name in ["org.gnome.Shell", "org.reborn.Shell"] {
            assert_eq!(
                request_name(&bus, name),
                [Value::UInt32(1)],
                "the fake shell owns {name}, as the extension runs inside GNOME Shell"
            );
        }
        let name = bus.name().to_owned();
        let seen = Seen::default();
        let recorded = Arc::clone(&seen);
        thread::spawn(move || serve(&bus, placed, changes, &recorded));
        Self { daemon, name, seen }
    }

    fn connect(&self) -> Gnome {
        Gnome::connect(&self.daemon.address("path")).expect("the extension answers")
    }

    fn seen(&self) -> Vec<(String, Vec<Value>)> {
        self.seen.lock().expect("seen").clone()
    }
}

fn serve(bus: &Bus, placed: bool, changes: usize, seen: &Mutex<Vec<(String, Vec<Value>)>>) {
    while let Ok(call) = bus.next_call(Some(Duration::from_secs(30))) {
        assert_eq!(
            (call.path(), call.interface()),
            ("/org/reborn/Shell", "org.reborn.Shell")
        );
        seen.lock()
            .expect("seen")
            .push((call.member().to_owned(), call.args().to_vec()));
        match call.member() {
            "Windows" => bus.reply(&call, &[Value::Str(WINDOWS.into())]),
            "Monitors" => bus.reply(&call, &[Value::Str(MONITORS.into())]),
            "Place" => bus.reply(&call, &[Value::Bool(placed)]),
            "Watch" => {
                bus.reply(&call, &[]).expect("replied");
                assert!(call.args().is_empty(), "the bus tells who is watching");
                let watcher = call.sender().to_owned();
                for _ in 0..changes {
                    bus.call(&watcher, "/reborn", "org.reborn.Reborn", "changed", &[])
                        .expect("the watcher answers");
                }
                Ok(())
            }
            other => panic!("unexpected call {other}"),
        }
        .expect("replied");
    }
}

#[test]
fn lists_the_windows_the_extension_reports() {
    let fake = FakeShell::new(true, 0);
    assert_eq!(
        fake.connect().windows().expect("windows read"),
        [
            Window {
                id: 2042,
                instance: Some("ptyxis".into()),
                class: Some("org.gnome.Ptyxis".into()),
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
                id: 2043,
                instance: Some("Navigator".into()),
                class: Some("firefox".into()),
                title: None,
                pid: None,
                desktop: None,
                geometry: Geometry {
                    x: 0,
                    y: 32,
                    width: 1920,
                    height: 1048
                },
                maximized: true,
            },
        ],
        "an empty title, pid 0 and desktop -1 mean unknown or everywhere"
    );
}

#[test]
fn lists_the_monitors() {
    let fake = FakeShell::new(true, 0);
    assert_eq!(
        fake.connect().monitors().expect("monitors read"),
        [Monitor {
            name: "Meta-0".into(),
            area: Geometry {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            },
            primary: true,
        }]
    );
}

#[test]
fn places_a_window_through_the_extension() {
    let fake = FakeShell::new(true, 0);
    let target = Placement {
        geometry: Geometry {
            x: -100,
            y: 40,
            width: 640,
            height: 480,
        },
        desktop: Some(2),
        maximized: true,
    };
    fake.connect().place(2042, &target).expect("placed");
    let seen = fake.seen();
    let Some((member, args)) = seen.last() else {
        panic!("a call")
    };
    assert_eq!(member, "Place");
    let [Value::Str(json)] = args.as_slice() else {
        panic!("one JSON argument: {args:?}")
    };
    let sent: serde_json::Value = serde_json::from_str(json).expect("JSON");
    assert_eq!(
        sent,
        serde_json::json!({
            "id": 2042, "x": -100, "y": 40, "width": 640, "height": 480,
            "desktop": 2, "maximized": true
        })
    );
}

#[test]
fn a_window_the_extension_does_not_know_is_an_error() {
    let fake = FakeShell::new(false, 0);
    let target = Placement {
        geometry: Geometry {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        },
        desktop: None,
        maximized: false,
    };
    let error = fake
        .connect()
        .place(7, &target)
        .expect_err("no such window");
    assert!(error.to_string().contains("window 7"), "{error}");
}

#[test]
fn the_watch_is_called_back_on_each_change() {
    let fake = FakeShell::new(true, 2);
    let watch = fake.connect().watch().expect("watching");
    watch.next_change().expect("first change");
    watch.next_change().expect("second change");
    watch.refresh().expect("nothing to refresh");
    assert_eq!(fake.seen().last().map(|s| s.0.as_str()), Some("Watch"));
}

#[test]
fn gnome_is_used_only_when_the_extension_is_on_the_bus() {
    let empty = Daemon::start("path");
    assert!(
        Gnome::connect(&empty.address("path")).is_err(),
        "no extension, no GNOME backend"
    );
    let fake = FakeShell::new(true, 0);
    let system = backend::connect(
        &[
            Compositor::Gnome {
                bus: empty.address("path"),
            },
            Compositor::Gnome {
                bus: fake.daemon.address("path"),
            },
        ],
        None,
    )
    .expect("the second bus has the extension");
    assert_eq!(system.windows().expect("windows read").len(), 2);
}

fn request_name(bus: &Bus, name: &str) -> Vec<Value> {
    bus.call(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        &[Value::Str(name.into()), Value::UInt32(4)],
    )
    .expect("name requested")
}

#[test]
fn an_extension_outside_gnome_shell_is_not_believed() {
    let daemon = Daemon::start("path");
    let shell = Bus::connect(&daemon.address("path")).expect("GNOME Shell connected");
    request_name(&shell, "org.gnome.Shell");
    let impostor = Bus::connect(&daemon.address("path")).expect("impostor connected");
    request_name(&impostor, "org.reborn.Shell");
    thread::spawn(move || serve(&impostor, true, 0, &Mutex::default()));
    assert!(
        Gnome::connect(&daemon.address("path")).is_err(),
        "org.reborn.Shell is believed only from the connection of GNOME Shell"
    );
}

#[test]
fn changes_announced_by_anyone_but_gnome_shell_are_ignored() {
    let fake = FakeShell::new(true, 0);
    let watch = fake.connect().watch().expect("watching");
    let stranger = Bus::connect(&fake.daemon.address("path")).expect("stranger connected");
    let shell = fake.name.clone();
    let (told, heard) = std::sync::mpsc::channel();
    thread::spawn(move || told.send(watch.next_change().is_ok()));
    thread::spawn(move || {
        for n in 1..=12 {
            let target = format!(":1.{n}");
            if target == shell {
                continue;
            }
            let _ = stranger.call(&target, "/reborn", "org.reborn.Reborn", "changed", &[]);
        }
    });
    assert!(
        heard.recv_timeout(Duration::from_millis(500)).is_err(),
        "a stranger cannot make reborn save on demand"
    );
}
