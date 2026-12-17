use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use reborn::backend::{self, Compositor, WindowSystem};
use reborn::hyprland::Hyprland;
use reborn::screen::{Geometry, Monitor, Placement, Window};

const CLIENTS: &str = include_str!("data/hyprland/clients.json");
const MONITORS: &str = include_str!("data/hyprland/monitors.json");
const OK: &str = "ok";

const TILED: u64 = 0x55d1_c4a3_b2f0;
const FLOATING: u64 = 0x55d1_c4b0_c8a0;

/// A fake Hyprland instance directory: its command socket answers each request with the
/// next reply, then hangs up; its event socket sends `events` lines to whoever connects.
struct FakeHyprland {
    dir: PathBuf,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeHyprland {
    fn new(replies: &[&str], events: usize) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "reborn-hypr-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("instance directory");
        let commands = UnixListener::bind(dir.join(".socket.sock")).expect("command socket");
        let replies: VecDeque<String> = replies.iter().map(ToString::to_string).collect();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        thread::spawn(move || {
            let mut replies = replies;
            for stream in commands.incoming() {
                let mut stream = stream.expect("client");
                let mut request = vec![0; 8192];
                let length = stream.read(&mut request).expect("request");
                recorded
                    .lock()
                    .expect("requests")
                    .push(String::from_utf8_lossy(&request[..length]).into_owned());
                let reply = replies.pop_front().expect("a reply is scripted");
                stream.write_all(reply.as_bytes()).expect("reply sent");
            }
        });
        let events_socket = UnixListener::bind(dir.join(".socket2.sock")).expect("event socket");
        thread::spawn(move || {
            for stream in events_socket.incoming() {
                let mut stream = stream.expect("listener");
                for _ in 0..events {
                    stream
                        .write_all(b"openwindow>>55d1c4f51ad0,1,foot,foot\n")
                        .expect("event sent");
                }
            }
        });
        Self { dir, requests }
    }

    fn connect(&self) -> Hyprland {
        Hyprland::new(&self.dir).expect("the instance has a command socket")
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }
}

impl Drop for FakeHyprland {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn find(windows: &[Window], id: u64) -> &Window {
    windows.iter().find(|w| w.id == id).expect("window listed")
}

fn placement(x: i32, y: i32, width: u32, height: u32, desktop: Option<u32>) -> Placement {
    Placement {
        geometry: Geometry {
            x,
            y,
            width,
            height,
        },
        desktop,
        maximized: false,
    }
}

#[test]
fn lists_the_mapped_windows() {
    let fake = FakeHyprland::new(&[CLIENTS], 0);
    let windows = fake.connect().windows().expect("clients read");
    assert_eq!(fake.requests(), ["j/clients"]);
    assert_eq!(windows.len(), 5, "a window that is not mapped is not shown");
    assert_eq!(
        find(&windows, TILED),
        &Window {
            id: TILED,
            instance: None,
            class: Some("foot".into()),
            title: Some("~".into()),
            pid: Some(4242),
            desktop: Some(0),
            geometry: Geometry {
                x: 22,
                y: 22,
                width: 1876,
                height: 1036
            },
            maximized: false,
        },
        "the address as id, workspace 1 counted from 0 as on X11"
    );
    let floating = find(&windows, FLOATING);
    assert_eq!(
        (floating.desktop, floating.geometry),
        (
            Some(2),
            Geometry {
                x: 300,
                y: 200,
                width: 800,
                height: 600
            }
        )
    );
    assert_eq!(
        find(&windows, 0x55d1_c4b9_d010).desktop,
        None,
        "a special workspace"
    );
    assert_eq!(
        find(&windows, 0x55d1_c4c2_e4c0).desktop,
        None,
        "a named workspace"
    );
    assert_eq!(
        find(&windows, 0x55d1_c4d3_f970).class.as_deref(),
        Some("Google-chrome"),
        "an Xwayland window keeps its X11 class"
    );
}

#[test]
fn lists_the_enabled_monitors_in_layout_pixels() {
    let fake = FakeHyprland::new(&[MONITORS], 0);
    assert_eq!(
        fake.connect().monitors().expect("monitors read"),
        [
            Monitor {
                name: "HEADLESS-1".into(),
                area: Geometry {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080
                },
                primary: false,
            },
            Monitor {
                name: "DP-1".into(),
                area: Geometry {
                    x: 1920,
                    y: 0,
                    width: 1440,
                    height: 2560
                },
                primary: false,
            },
        ],
        "a 4K screen at scale 1.5 turned a quarter is 1440 by 2560; a disabled one is not there"
    );
    assert_eq!(fake.requests(), ["j/monitors"]);
}

fn lua(dispatcher: &str, arguments: &str, id: u64) -> String {
    format!("/dispatch hl.dsp.window.{dispatcher}({{ {arguments}, window = 'address:0x{id:x}' }})")
}

#[test]
fn moves_a_floating_window_with_lua_dispatchers() {
    let fake = FakeHyprland::new(&[CLIENTS, OK, OK, OK], 0);
    fake.connect()
        .place(FLOATING, &placement(100, 50, 640, 480, Some(4)))
        .expect("placed");
    assert_eq!(
        fake.requests(),
        [
            "j/clients".to_owned(),
            lua("resize", "x = 640, y = 480", FLOATING),
            lua("move", "x = 100, y = 50", FLOATING),
            lua("move", "workspace = '5', follow = false", FLOATING),
        ],
        "size, then place, then workspace 5 without following the window"
    );
}

#[test]
fn a_tiled_window_only_goes_back_to_its_workspace() {
    let fake = FakeHyprland::new(&[CLIENTS, OK, CLIENTS], 0);
    let hyprland = fake.connect();
    hyprland
        .place(TILED, &placement(0, 0, 10, 10, Some(1)))
        .expect("placed");
    hyprland
        .place(TILED, &placement(0, 0, 10, 10, None))
        .expect("nothing to do");
    assert_eq!(
        fake.requests(),
        [
            "j/clients".to_owned(),
            lua("move", "workspace = '2', follow = false", TILED),
            "j/clients".to_owned(),
        ],
        "the layout decides where a tiled window goes"
    );
}

#[test]
fn an_older_hyprland_gets_the_dispatchers_of_its_time() {
    let fake = FakeHyprland::new(&[CLIENTS, "Invalid dispatcher", OK, OK, OK, CLIENTS, OK], 0);
    let hyprland = fake.connect();
    hyprland
        .place(FLOATING, &placement(100, 50, 640, 480, Some(4)))
        .expect("placed");
    hyprland
        .place(TILED, &placement(0, 0, 10, 10, Some(0)))
        .expect("placed");
    assert_eq!(
        fake.requests(),
        [
            "j/clients".to_owned(),
            lua("resize", "x = 640, y = 480", FLOATING),
            "/dispatch resizewindowpixel exact 640 480,address:0x55d1c4b0c8a0".to_owned(),
            "/dispatch movewindowpixel exact 100 50,address:0x55d1c4b0c8a0".to_owned(),
            "/dispatch movetoworkspacesilent 5,address:0x55d1c4b0c8a0".to_owned(),
            "j/clients".to_owned(),
            "/dispatch movetoworkspacesilent 1,address:0x55d1c4a3b2f0".to_owned(),
        ],
        "versions before 0.55 only know the old syntax, and it is remembered"
    );
}

#[test]
fn placing_a_window_that_is_gone_or_refused_fails() {
    let fake = FakeHyprland::new(&[CLIENTS, CLIENTS, "Window not found"], 0);
    let hyprland = fake.connect();
    let gone = hyprland
        .place(0xdead, &placement(0, 0, 10, 10, Some(0)))
        .expect_err("no such window");
    assert!(gone.to_string().contains("0xdead"), "{gone}");
    let refused = hyprland
        .place(TILED, &placement(0, 0, 10, 10, Some(0)))
        .expect_err("refused");
    assert!(
        refused.to_string().contains("Window not found"),
        "{refused}"
    );
}

#[test]
fn the_watch_wakes_up_on_each_event_and_ends_with_hyprland() {
    let fake = FakeHyprland::new(&[], 2);
    let watch = fake.connect().watch().expect("listening");
    watch.next_change().expect("first event");
    watch.refresh().expect("nothing to refresh");
    watch.next_change().expect("second event");
    assert!(watch.next_change().is_err(), "Hyprland is gone");
}

#[test]
fn hyprland_is_chosen_when_its_instance_is_known() {
    let fake = FakeHyprland::new(&[CLIENTS], 0);
    let missing = fake.dir.join("not-an-instance");
    assert!(Hyprland::new(&missing).is_err(), "no command socket there");
    let system = backend::connect(
        &[
            Compositor::Hyprland(missing),
            Compositor::Hyprland(fake.dir.clone()),
        ],
        None,
    )
    .expect("the instance that answers is used");
    assert_eq!(system.windows().expect("clients read").len(), 5);
}
