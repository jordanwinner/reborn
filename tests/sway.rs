use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use reborn::backend::{self, Compositor, WindowSystem};
use reborn::screen::{Geometry, Monitor, Placement, Window};
use reborn::sway::Sway;

const TREE: &str = include_str!("data/sway/tree.json");
const OUTPUTS: &str = include_str!("data/sway/outputs.json");
const SUCCESS: &str = r#"[{"success":true}]"#;

const RUN_COMMAND: u32 = 0;
const SUBSCRIBE: u32 = 2;
const GET_OUTPUTS: u32 = 3;
const GET_TREE: u32 = 4;
const WINDOW_EVENT: u32 = 0x8000_0003;

type Requests = Arc<Mutex<Vec<(u32, String)>>>;

/// A fake sway that answers each request with the next reply, in order, on any connection.
/// After a subscription it sends `events` window events, then hangs up.
struct FakeSway {
    dir: PathBuf,
    socket: PathBuf,
    requests: Requests,
}

impl FakeSway {
    fn new(replies: &[&str], events: usize) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "reborn-sway-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("socket directory");
        let socket = dir.join("sway-ipc.sock");
        let listener = UnixListener::bind(&socket).expect("fake sway listens");
        let replies: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(
            replies.iter().map(ToString::to_string).collect(),
        ));
        let requests = Requests::default();
        let recorded = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (replies, recorded) = (Arc::clone(&replies), Arc::clone(&recorded));
                thread::spawn(move || serve(stream.expect("client"), &replies, &recorded, events));
            }
        });
        Self {
            dir,
            socket,
            requests,
        }
    }

    fn requests(&self) -> Vec<(u32, String)> {
        self.requests.lock().expect("requests").clone()
    }
}

impl Drop for FakeSway {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn serve(
    mut stream: UnixStream,
    replies: &Mutex<VecDeque<String>>,
    recorded: &Mutex<Vec<(u32, String)>>,
    events: usize,
) {
    while let Some((kind, payload)) = read_message(&mut stream) {
        recorded.lock().expect("requests").push((kind, payload));
        let reply = replies
            .lock()
            .expect("replies")
            .pop_front()
            .expect("a reply is scripted");
        write_message(&mut stream, kind, &reply);
        if kind == SUBSCRIBE {
            for _ in 0..events {
                write_message(&mut stream, WINDOW_EVENT, r#"{"change":"new"}"#);
            }
            return;
        }
    }
}

fn read_message(stream: &mut UnixStream) -> Option<(u32, String)> {
    let mut header = [0; 14];
    stream.read_exact(&mut header).ok()?;
    assert_eq!(
        &header[..6],
        b"i3-ipc",
        "every message starts with the magic string"
    );
    let length = u32::from_ne_bytes(header[6..10].try_into().expect("4 bytes"));
    let kind = u32::from_ne_bytes(header[10..14].try_into().expect("4 bytes"));
    let mut payload = vec![0; length as usize];
    stream.read_exact(&mut payload).ok()?;
    Some((kind, String::from_utf8(payload).expect("utf-8 payload")))
}

fn write_message(stream: &mut UnixStream, kind: u32, payload: &str) {
    let mut message = b"i3-ipc".to_vec();
    message.extend(
        u32::try_from(payload.len())
            .expect("short payload")
            .to_ne_bytes(),
    );
    message.extend(kind.to_ne_bytes());
    message.extend(payload.as_bytes());
    stream.write_all(&message).expect("reply sent");
}

fn connect(fake: &FakeSway) -> Sway {
    Sway::connect(&fake.socket).expect("connects to the fake sway")
}

fn find(windows: &[Window], id: u64) -> &Window {
    windows.iter().find(|w| w.id == id).expect("window listed")
}

#[test]
fn lists_the_windows_of_the_tree() {
    let fake = FakeSway::new(&[TREE], 0);
    let windows = connect(&fake).windows().expect("tree read");
    assert_eq!(fake.requests(), [(GET_TREE, String::new())]);
    assert_eq!(
        windows.len(),
        3,
        "only views are windows, not outputs, workspaces or splits"
    );
    assert_eq!(
        find(&windows, 5),
        &Window {
            id: 5,
            instance: None,
            class: Some("reborn.probe".into()),
            title: Some("shell one".into()),
            pid: Some(326_491),
            desktop: Some(0),
            geometry: Geometry {
                x: 0,
                y: 0,
                width: 1916,
                height: 1053
            },
            maximized: false,
        },
        "a tiled Wayland window: app_id as class, workspace 1 counted from 0, title bar included"
    );
    let floating = find(&windows, 7);
    assert_eq!(floating.desktop, Some(2), "workspace 3");
    assert_eq!(
        floating.geometry,
        Geometry {
            x: 300,
            y: 200,
            width: 636,
            height: 453
        },
        "the outer corner of the title bar and the size of the content"
    );
    assert_eq!(
        find(&windows, 8).desktop,
        None,
        "a window in the scratchpad is on no workspace"
    );
}

#[test]
fn xwayland_windows_keep_their_x11_class_and_named_workspaces_have_no_number() {
    let tree = r#"{"id":1,"type":"root","nodes":[{"id":2,"type":"output","nodes":[
        {"id":3,"type":"workspace","name":"web","num":-1,"nodes":[
          {"id":9,"type":"con","name":"Inbox","pid":42,"app_id":null,"shell":"xwayland",
           "window_properties":{"class":"Google-chrome","instance":"google-chrome","title":"Inbox"},
           "rect":{"x":10,"y":45,"width":800,"height":600},
           "window_rect":{"x":0,"y":0,"width":800,"height":600},
           "deco_rect":{"x":0,"y":0,"width":800,"height":25},
           "nodes":[],"floating_nodes":[]}],"floating_nodes":[]}],"floating_nodes":[]}],"floating_nodes":[]}"#;
    let fake = FakeSway::new(&[tree], 0);
    let windows = connect(&fake).windows().expect("tree read");
    let chrome = find(&windows, 9);
    assert_eq!(
        (chrome.instance.as_deref(), chrome.class.as_deref()),
        (Some("google-chrome"), Some("Google-chrome"))
    );
    assert_eq!(
        chrome.desktop, None,
        "a workspace with a name and no number"
    );
    assert_eq!(
        chrome.geometry,
        Geometry {
            x: 10,
            y: 20,
            width: 800,
            height: 600
        }
    );
}

#[test]
fn lists_the_active_outputs() {
    let disabled = r#"[{"name":"HDMI-A-1","active":false,"primary":false,
        "rect":{"x":0,"y":0,"width":0,"height":0}}]"#;
    let fake = FakeSway::new(&[OUTPUTS, disabled], 0);
    let sway = connect(&fake);
    assert_eq!(
        sway.monitors().expect("outputs read"),
        [Monitor {
            name: "HEADLESS-1".into(),
            area: Geometry {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            },
            primary: false,
        }]
    );
    assert_eq!(
        sway.monitors().expect("outputs read"),
        [],
        "a disabled output is not a monitor"
    );
    assert_eq!(fake.requests()[0], (GET_OUTPUTS, String::new()));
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
fn moves_a_floating_window_to_its_workspace_place_and_size() {
    let fake = FakeSway::new(&[TREE, SUCCESS], 0);
    connect(&fake)
        .place(7, &placement(100, 50, 800, 600, Some(1)))
        .expect("placed");
    assert_eq!(
        fake.requests(),
        [
            (GET_TREE, String::new()),
            (
                RUN_COMMAND,
                "[con_id=7] resize set 804 627, move position 100 50, move container to workspace number 2"
                    .into()
            ),
        ],
        "the size asked from sway includes the borders and the title bar, and the workspace \
         comes last since moving to a position goes to the visible workspace"
    );
}

#[test]
fn a_tiled_window_only_goes_back_to_its_workspace() {
    let fake = FakeSway::new(&[TREE, SUCCESS, TREE], 0);
    let sway = connect(&fake);
    sway.place(5, &placement(100, 50, 800, 600, Some(0)))
        .expect("placed");
    sway.place(5, &placement(100, 50, 800, 600, None))
        .expect("nothing to do");
    assert_eq!(
        fake.requests(),
        [
            (GET_TREE, String::new()),
            (
                RUN_COMMAND,
                "[con_id=5] move container to workspace number 1".into()
            ),
            (GET_TREE, String::new()),
        ],
        "the layout decides where a tiled window goes"
    );
}

#[test]
fn placing_a_window_that_is_gone_or_refused_fails() {
    let refused = r#"[{"success":false,"parse_error":false,"error":"No matching node."}]"#;
    let fake = FakeSway::new(&[TREE, TREE, refused], 0);
    let sway = connect(&fake);
    let gone = sway
        .place(99, &placement(0, 0, 10, 10, Some(0)))
        .expect_err("no window 99");
    assert!(gone.to_string().contains("99"), "{gone}");
    let error = sway
        .place(5, &placement(0, 0, 10, 10, Some(0)))
        .expect_err("refused");
    assert!(error.to_string().contains("No matching node."), "{error}");
}

#[test]
fn the_watch_wakes_up_on_each_event_and_ends_with_the_connection() {
    let fake = FakeSway::new(&[r#"{"success":true}"#], 2);
    let watch = connect(&fake).watch().expect("subscribed");
    assert_eq!(
        fake.requests(),
        [(SUBSCRIBE, r#"["window","workspace","output"]"#.into())]
    );
    watch.next_change().expect("first event");
    watch.refresh().expect("nothing to refresh");
    watch.next_change().expect("second event");
    assert!(watch.next_change().is_err(), "sway is gone");
}

#[test]
fn sway_is_chosen_when_its_socket_is_known() {
    let fake = FakeSway::new(&[TREE], 0);
    let system =
        backend::connect(&[Compositor::Sway(fake.socket.clone())], None).expect("sway found");
    assert_eq!(system.windows().expect("tree read").len(), 3);
}

#[test]
fn a_reply_announcing_gigabytes_is_refused_at_once() {
    let fake = FakeSway::new(&[], 0);
    std::fs::remove_file(&fake.socket).expect("the fake gives way");
    let listener = UnixListener::bind(&fake.socket).expect("a broken sway listens");
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("reborn connects");
        let _ = read_message(&mut stream);
        let mut header = b"i3-ipc".to_vec();
        header.extend(0xFFFF_FFF0_u32.to_ne_bytes());
        header.extend(GET_TREE.to_ne_bytes());
        stream.write_all(&header).expect("header sent");
        thread::sleep(std::time::Duration::from_secs(30));
    });
    let sway = connect(&fake);
    let (told, heard) = std::sync::mpsc::channel();
    thread::spawn(move || told.send(sway.windows().is_err()));
    assert_eq!(
        heard.recv_timeout(std::time::Duration::from_secs(2)),
        Ok(true),
        "reborn neither reserves 4 GiB nor waits for them"
    );
}

#[test]
fn a_window_at_the_edge_of_the_numbers_does_not_overflow() {
    let tree = r#"{"id": 1, "type": "root", "nodes": [{"id": 2, "type": "workspace", "name": "1",
        "num": 1, "nodes": [{"id": 3, "type": "con", "pid": 42, "app_id": "foot", "name": "x",
        "rect": {"x": 0, "y": -2147483648, "width": 10, "height": 10},
        "window_rect": {"x": 0, "y": 0, "width": 10, "height": 10},
        "deco_rect": {"x": 0, "y": 0, "width": 10, "height": 100},
        "nodes": [], "floating_nodes": []}], "floating_nodes": []}], "floating_nodes": []}"#;
    let fake = FakeSway::new(&[tree], 0);
    let windows = connect(&fake).windows().expect("tree read");
    assert_eq!(
        find(&windows, 3).geometry.y,
        i32::MIN,
        "the title bar above stops at the smallest position"
    );
}
