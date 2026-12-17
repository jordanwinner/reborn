use std::io::{Read, Write};
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use reborn::backend::{self, Compositor, WindowSystem};
use reborn::screen::{Geometry, Monitor, Placement, Window};
use reborn::wlroots::{self, Wlroots};

const OUTPUT: u32 = 1;
const MANAGER: u32 = 2;
const MAXIMIZED: u32 = 0;
const ACTIVATED: u32 = 2;

#[derive(Clone)]
struct Toplevel {
    title: &'static str,
    app_id: &'static str,
    states: Vec<u32>,
}

/// One client of the fake compositor.
struct Client {
    stream: UnixStream,
    output: Option<u32>,
    manager: Option<u32>,
    next_id: u32,
}

#[derive(Default)]
struct Shared {
    clients: Vec<Client>,
    toplevels: Vec<Toplevel>,
    /// Requests made on toplevel handles: (index of the toplevel, opcode).
    requests: Vec<(usize, u16)>,
    /// The handle ids of each client, in the order of `toplevels`.
    handles: Vec<Vec<u32>>,
    globals: Vec<(u32, &'static str, u32)>,
}

/// A fake wlroots compositor speaking the Wayland wire protocol on a socket of its own.
struct Fake {
    dir: PathBuf,
    socket: PathBuf,
    shared: Arc<Mutex<Shared>>,
}

impl Fake {
    fn new(toplevels: Vec<Toplevel>) -> Self {
        Self::with_globals(
            toplevels,
            vec![
                (OUTPUT, "wl_output", 4),
                (MANAGER, "zwlr_foreign_toplevel_manager_v1", 3),
                (3, "wl_compositor", 6),
            ],
        )
    }

    fn with_globals(toplevels: Vec<Toplevel>, globals: Vec<(u32, &'static str, u32)>) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "reborn-wlroots-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("fake directory");
        let socket = dir.join("wayland-1");
        let listener = UnixListener::bind(&socket).expect("fake socket");
        let shared = Arc::new(Mutex::new(Shared {
            toplevels,
            globals,
            ..Shared::default()
        }));
        let serving = Arc::clone(&shared);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let shared = Arc::clone(&serving);
                thread::spawn(move || serve(stream, &shared));
            }
        });
        Self {
            dir,
            socket,
            shared,
        }
    }

    /// A process of the user, as `/proc` shows it.
    fn process(&self, pid: u32, exe: &str, uid: u32) {
        let dir = self.dir.join("proc").join(pid.to_string());
        std::fs::create_dir_all(&dir).expect("process directory");
        std::fs::write(dir.join("cmdline"), format!("{exe}\0")).expect("cmdline");
        std::fs::write(
            dir.join("status"),
            format!("Name:\tx\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
        )
        .expect("status");
        symlink("/home/ash", dir.join("cwd")).expect("cwd");
        symlink(exe, dir.join("exe")).expect("exe");
    }

    fn connect(&self) -> Wlroots {
        Wlroots::connect(&self.socket, &self.dir.join("proc"), 1000).expect("connected")
    }

    /// Opens a new window: every client that bound the manager hears of it.
    fn open(&self, toplevel: &Toplevel) {
        let mut shared = self.shared.lock().expect("shared");
        shared.toplevels.push(toplevel.clone());
        let Shared {
            clients, handles, ..
        } = &mut *shared;
        for (client, known) in clients.iter_mut().zip(handles.iter_mut()) {
            known.extend(announce(client, toplevel));
        }
    }

    fn requests(&self) -> Vec<(usize, u16)> {
        self.shared.lock().expect("shared").requests.clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Message {
    object: u32,
    opcode: u16,
    args: Vec<u8>,
}

fn read_message(stream: &mut UnixStream) -> Option<Message> {
    let mut header = [0; 8];
    stream.read_exact(&mut header).ok()?;
    let object = u32::from_ne_bytes(header[..4].try_into().ok()?);
    let word = u32::from_ne_bytes(header[4..].try_into().ok()?);
    let mut args = vec![0; (word >> 16) as usize - 8];
    stream.read_exact(&mut args).ok()?;
    Some(Message {
        object,
        opcode: (word & 0xffff) as u16,
        args,
    })
}

fn word(args: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(args[at..at + 4].try_into().expect("a word"))
}

#[derive(Default)]
struct Args(Vec<u8>);

impl Args {
    fn uint(mut self, value: u32) -> Self {
        self.0.extend(value.to_ne_bytes());
        self
    }

    fn int(self, value: i32) -> Self {
        self.uint(u32::from_ne_bytes(value.to_ne_bytes()))
    }

    fn string(mut self, text: &str) -> Self {
        let length = u32::try_from(text.len() + 1).expect("short");
        self.0.extend(length.to_ne_bytes());
        self.0.extend(text.as_bytes());
        self.0.push(0);
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
        self
    }

    fn array(mut self, words: &[u32]) -> Self {
        let length = u32::try_from(words.len() * 4).expect("short");
        self.0.extend(length.to_ne_bytes());
        for value in words {
            self.0.extend(value.to_ne_bytes());
        }
        self
    }
}

fn send(stream: &mut UnixStream, object: u32, opcode: u16, args: Args) {
    let size = u32::try_from(args.0.len() + 8).expect("short");
    let mut message = Vec::new();
    message.extend(object.to_ne_bytes());
    message.extend(((size << 16) | u32::from(opcode)).to_ne_bytes());
    message.extend(args.0);
    let _ = stream.write_all(&message);
}

/// Tells `client` about a new window, as the manager does; returns the handle id.
fn announce(client: &mut Client, toplevel: &Toplevel) -> Option<u32> {
    let manager = client.manager?;
    let handle = client.next_id;
    client.next_id += 1;
    let stream = &mut client.stream;
    send(stream, manager, 0, Args::default().uint(handle));
    send(stream, handle, 0, Args::default().string(toplevel.title));
    send(stream, handle, 1, Args::default().string(toplevel.app_id));
    if let Some(output) = client.output {
        send(stream, handle, 2, Args::default().uint(output));
    }
    send(stream, handle, 4, Args::default().array(&toplevel.states));
    send(stream, handle, 5, Args::default());
    Some(handle)
}

fn serve(stream: UnixStream, shared: &Mutex<Shared>) {
    let mut reader = stream.try_clone().expect("cloned");
    let number = {
        let mut shared = shared.lock().expect("shared");
        shared.clients.push(Client {
            stream,
            output: None,
            manager: None,
            next_id: 0xff00_0000,
        });
        shared.handles.push(Vec::new());
        shared.clients.len() - 1
    };
    while let Some(message) = read_message(&mut reader) {
        let mut guard = shared.lock().expect("shared");
        let Shared {
            clients,
            toplevels,
            requests,
            handles,
            globals,
        } = &mut *guard;
        let client = &mut clients[number];
        match (message.object, message.opcode) {
            (1, 0) => {
                let callback = word(&message.args, 0);
                send(&mut client.stream, callback, 0, Args::default().uint(0));
                send(&mut client.stream, 1, 1, Args::default().uint(callback));
            }
            (1, 1) => {
                let registry = word(&message.args, 0);
                for (name, interface, version) in globals.iter() {
                    send(
                        &mut client.stream,
                        registry,
                        0,
                        Args::default().uint(*name).string(interface).uint(*version),
                    );
                }
            }
            (handle, opcode) if handles[number].contains(&handle) => {
                let index = handles[number]
                    .iter()
                    .position(|&h| h == handle)
                    .expect("known");
                requests.push((index, opcode));
            }
            (_, 0) => {
                let name = word(&message.args, 0);
                let length = word(&message.args, 4) as usize;
                let padded = length.next_multiple_of(4);
                let id = word(&message.args, 8 + padded + 4);
                match name {
                    OUTPUT => {
                        client.output = Some(id);
                        let stream = &mut client.stream;
                        send(
                            stream,
                            id,
                            0,
                            Args::default()
                                .int(1920)
                                .int(0)
                                .int(600)
                                .int(340)
                                .int(0)
                                .string("Virtual")
                                .string("Screen")
                                .int(0),
                        );
                        send(
                            stream,
                            id,
                            1,
                            Args::default().uint(3).int(2560).int(1440).int(60_000),
                        );
                        send(stream, id, 3, Args::default().int(2));
                        send(stream, id, 4, Args::default().string("HEADLESS-1"));
                        send(stream, id, 2, Args::default());
                    }
                    MANAGER => {
                        client.manager = Some(id);
                        for toplevel in toplevels.iter() {
                            if let Some(handle) = announce(client, toplevel) {
                                handles[number].push(handle);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn foot() -> Toplevel {
    Toplevel {
        title: "~ : bash",
        app_id: "foot",
        states: vec![ACTIVATED],
    }
}

fn firefox() -> Toplevel {
    Toplevel {
        title: "Mozilla Firefox",
        app_id: "firefox",
        states: vec![MAXIMIZED],
    }
}

const SCREEN: Geometry = Geometry {
    x: 1920,
    y: 0,
    width: 1280,
    height: 720,
};

#[test]
fn reads_the_monitors_in_logical_pixels() {
    let fake = Fake::new(vec![]);
    assert_eq!(
        fake.connect().monitors().expect("monitors read"),
        [Monitor {
            name: "HEADLESS-1".into(),
            area: SCREEN,
            primary: true
        }],
        "a 2560x1440 mode at scale 2"
    );
}

#[test]
fn lists_the_windows_with_their_screen_and_the_process_named_after_them() {
    let fake = Fake::new(vec![foot(), firefox()]);
    fake.process(300, "/usr/lib/firefox/firefox", 1000);
    fake.process(301, "/usr/lib/firefox/firefox", 1000);
    fake.process(200, "/usr/bin/foot", 0);
    fake.process(250, "/usr/bin/foot", 1000);
    let windows = fake.connect().windows().expect("windows read");
    let [terminal, browser] = windows.as_slice() else {
        panic!("two windows: {windows:?}")
    };
    assert_eq!(
        *terminal,
        Window {
            id: terminal.id,
            instance: None,
            class: Some("foot".into()),
            title: Some("~ : bash".into()),
            pid: Some(250),
            desktop: None,
            geometry: SCREEN,
            maximized: false,
        },
        "the screen stands for the place, which wlroots does not tell; root's foot is not ours"
    );
    assert_eq!(browser.pid, Some(300), "the first process of the app");
    assert!(browser.maximized);
    assert_ne!(terminal.id, browser.id);
}

#[test]
fn ids_stay_the_same_from_one_reading_to_the_next() {
    let fake = Fake::new(vec![foot()]);
    let wlroots = fake.connect();
    let first = wlroots.windows().expect("windows read");
    fake.open(&firefox());
    let second = wlroots.windows().expect("windows read again");
    assert_eq!(second.len(), 2, "the new window is seen");
    assert_eq!(first[0].id, second[0].id);
}

#[test]
fn restores_only_the_maximized_state_and_says_so() {
    let fake = Fake::new(vec![foot(), firefox()]);
    let wlroots = fake.connect();
    let windows = wlroots.windows().expect("windows read");
    let target = |maximized| Placement {
        geometry: Geometry {
            x: 10,
            y: 10,
            width: 800,
            height: 600,
        },
        desktop: Some(2),
        maximized,
    };
    let error = wlroots
        .place(windows[0].id, &target(true))
        .expect_err("cannot place");
    assert!(
        error.to_string().contains("only the maximized state"),
        "{error}"
    );
    let _ = wlroots.place(windows[1].id, &target(false));
    assert!(
        wlroots.place(0xdead, &target(true)).is_err(),
        "no such window"
    );
    wlroots.windows().expect("a round trip");
    assert_eq!(
        fake.requests(),
        [(0, 0), (1, 1)],
        "set_maximized, then unset_maximized"
    );
}

#[test]
fn the_watch_wakes_up_when_a_window_opens() {
    let fake = Fake::new(vec![foot()]);
    let watch = fake.connect().watch().expect("watching");
    let fake = Arc::new(fake);
    let opener = thread::spawn({
        let fake = Arc::clone(&fake);
        move || {
            thread::sleep(Duration::from_millis(300));
            fake.open(&firefox());
        }
    });
    watch.next_change().expect("woken up");
    opener.join().expect("opened");
}

#[test]
fn a_compositor_without_the_protocol_is_not_used() {
    let bare = Fake::with_globals(vec![foot()], vec![(OUTPUT, "wl_output", 4)]);
    assert!(Wlroots::connect(&bare.socket, &bare.dir.join("proc"), 1000).is_err());
    let fake = Fake::new(vec![foot()]);
    let system = backend::connect(
        &[
            Compositor::Wlroots {
                socket: bare.socket.clone(),
                proc_root: bare.dir.join("proc"),
            },
            Compositor::Wlroots {
                socket: fake.socket.clone(),
                proc_root: fake.dir.join("proc"),
            },
        ],
        None,
    )
    .expect("the second one answers");
    assert_eq!(system.windows().expect("windows read").len(), 1);
}

#[test]
fn tells_whether_the_compositor_restores_sessions_itself() {
    let fake = Fake::new(vec![]);
    assert_eq!(
        wlroots::session_management(&fake.socket).expect("asked"),
        None
    );
    for name in ["xdg_session_manager_v1", "xx_session_manager_v1"] {
        let offering = Fake::with_globals(vec![], vec![(9, name, 1)]);
        assert_eq!(
            wlroots::session_management(&offering.socket).expect("asked"),
            Some(name.to_owned()),
            "no foreign-toplevel needed to ask"
        );
    }
    assert!(wlroots::session_management(&fake.dir.join("nothing")).is_err());
}
