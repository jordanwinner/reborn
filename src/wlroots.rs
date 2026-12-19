//! The generic backend for wlroots compositors (river, labwc, Wayfire…), through the
//! `wlr-foreign-toplevel-management` protocol.
//!
//! The protocol tells the title, app id, screen and state of each window, but neither its
//! place, its size, its workspace nor its process. reborn finds the process by its name,
//! takes the screen as the place, and restores only the maximized state.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::backend::{Error, Watch, WindowSystem};
use crate::process;
use crate::screen::{Geometry, Monitor, Placement, Window};

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const MANAGER_INTERFACE: &str = "zwlr_foreign_toplevel_manager_v1";
const MANAGER_VERSION: u32 = 3;
const OUTPUT_VERSION: u32 = 4;
const MAX_MESSAGE: usize = 4096;
const SESSION_MANAGERS: [&str; 2] = ["xdg_session_manager_v1", "xx_session_manager_v1"];
const STATE_MAXIMIZED: u32 = 0;
const SET_MAXIMIZED: u16 = 0;
const UNSET_MAXIMIZED: u16 = 1;
const DESTROY: u16 = 7;
const NOWHERE: Geometry = Geometry {
    x: 0,
    y: 0,
    width: 0,
    height: 0,
};

/// A wlroots compositor, reached on its Wayland socket.
pub struct Wlroots {
    state: RefCell<State>,
    socket: PathBuf,
    proc_root: PathBuf,
    user: u32,
}

impl Wlroots {
    /// Connects to the compositor at `socket` and checks that it offers the
    /// foreign-toplevel protocol. Processes are looked for in `proc_root`, among those
    /// of `user`.
    ///
    /// # Errors
    ///
    /// Fails if the socket cannot be reached or the protocol is not offered.
    pub fn connect(socket: &Path, proc_root: &Path, user: u32) -> io::Result<Self> {
        Ok(Self {
            state: RefCell::new(State::connect(socket)?),
            socket: socket.to_path_buf(),
            proc_root: proc_root.to_path_buf(),
            user,
        })
    }

    /// The running processes of the user, by pid, with the name of their program.
    fn processes(&self) -> Vec<(u32, String)> {
        let Ok(entries) = fs::read_dir(&self.proc_root) else {
            return Vec::new();
        };
        let mut found: Vec<(u32, String)> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .filter_map(|pid| process::read(&self.proc_root, pid).ok())
            .filter(|running| running.uid == self.user)
            .filter_map(|running| {
                let name = running.exe.file_name()?.to_str()?.to_lowercase();
                Some((running.pid, name))
            })
            .collect();
        found.sort_unstable();
        found
    }
}

impl WindowSystem for Wlroots {
    fn windows(&self) -> Result<Vec<Window>, Error> {
        let mut state = self.state.borrow_mut();
        state.roundtrip()?;
        let processes = self.processes();
        Ok(state
            .toplevels
            .iter()
            .map(|(&id, toplevel)| Window {
                id: id.into(),
                instance: None,
                class: toplevel.app_id.clone(),
                title: toplevel.title.clone(),
                pid: toplevel
                    .app_id
                    .as_deref()
                    .and_then(|app| owner(app, &processes)),
                desktop: None,
                geometry: toplevel
                    .output
                    .and_then(|output| state.outputs.get(&output))
                    .or_else(|| state.outputs.values().next())
                    .map_or(NOWHERE, Output::area),
                maximized: toplevel.maximized,
            })
            .collect())
    }

    fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let mut state = self.state.borrow_mut();
        state.roundtrip()?;
        Ok(state.monitors())
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), Error> {
        let mut state = self.state.borrow_mut();
        let handle = u32::try_from(id)
            .ok()
            .filter(|h| state.toplevels.contains_key(h));
        let Some(handle) = handle else {
            return Err(invalid(format!("the compositor has no window {id}")).into());
        };
        if state.toplevels[&handle].maximized != target.maximized {
            let opcode = if target.maximized {
                SET_MAXIMIZED
            } else {
                UNSET_MAXIMIZED
            };
            state.send(handle, opcode, &Args::default())?;
        }
        Err(invalid(
            "this compositor lets reborn restore only the maximized state; the place, size and \
             workspace of the window are left to it"
                .into(),
        )
        .into())
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, Error> {
        Ok(Arc::new(Events(Mutex::new(State::connect(&self.socket)?))))
    }
}

struct Events(Mutex<State>);

impl Watch for Events {
    fn next_change(&self) -> Result<(), Error> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| invalid("the watch was poisoned".into()))?;
        loop {
            if state.dispatch_one()? == Event::WindowChanged {
                return Ok(());
            }
        }
    }

    fn refresh(&self) -> Result<(), Error> {
        Ok(())
    }
}

/// The session management protocol the compositor at `socket` offers, if any. With it,
/// the apps that support it put their windows back themselves when they are relaunched.
///
/// # Errors
///
/// Fails if the compositor cannot be reached.
pub fn session_management(socket: &Path) -> io::Result<Option<String>> {
    let state = State::open(socket)?;
    Ok(SESSION_MANAGERS
        .into_iter()
        .find(|name| {
            state
                .globals
                .values()
                .any(|(interface, _)| interface == name)
        })
        .map(str::to_owned))
}

/// The first process of the user whose program is named after `app_id`, such as `foot`
/// for `foot` or `nautilus` for `org.gnome.Nautilus`.
fn owner(app_id: &str, processes: &[(u32, String)]) -> Option<u32> {
    let app = app_id.to_lowercase();
    let short = app.rsplit('.').next().unwrap_or(&app);
    processes
        .iter()
        .find(|(_, name)| *name == app || name == short)
        .map(|&(pid, _)| pid)
}

#[derive(Default)]
struct Output {
    name: Option<String>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    scale: i32,
    turned: bool,
}

impl Output {
    fn area(&self) -> Geometry {
        let scale = self.scale.max(1);
        let (width, height) = if self.turned {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        Geometry {
            x: self.x,
            y: self.y,
            width: u32::try_from(width / scale).unwrap_or_default(),
            height: u32::try_from(height / scale).unwrap_or_default(),
        }
    }
}

#[derive(Default)]
struct Toplevel {
    title: Option<String>,
    app_id: Option<String>,
    output: Option<u32>,
    maximized: bool,
}

#[derive(PartialEq, Eq)]
enum Event {
    WindowChanged,
    Other,
}

struct State {
    stream: UnixStream,
    next_id: u32,
    outputs: BTreeMap<u32, Output>,
    toplevels: BTreeMap<u32, Toplevel>,
    manager: u32,
    globals: HashMap<u32, (String, u32)>,
    callback: Option<u32>,
}

impl State {
    /// Connects and reads the globals the compositor offers.
    fn open(socket: &Path) -> io::Result<Self> {
        let mut state = Self {
            stream: crate::process::connect_to_own(socket)?,
            next_id: REGISTRY + 1,
            outputs: BTreeMap::new(),
            toplevels: BTreeMap::new(),
            manager: 0,
            globals: HashMap::new(),
            callback: None,
        };
        state.send(DISPLAY, 1, &Args::default().uint(REGISTRY))?;
        state.roundtrip()?;
        Ok(state)
    }

    /// Connects and follows the windows and screens.
    fn connect(socket: &Path) -> io::Result<Self> {
        let mut state = Self::open(socket)?;
        let globals: Vec<(u32, String, u32)> = state
            .globals
            .iter()
            .map(|(&name, (interface, version))| (name, interface.clone(), *version))
            .collect();
        let Some(manager) = globals
            .iter()
            .find(|(_, interface, _)| interface == MANAGER_INTERFACE)
        else {
            return Err(invalid(
                "the compositor offers no foreign-toplevel manager".into(),
            ));
        };
        let mut outputs: Vec<&(u32, String, u32)> = globals
            .iter()
            .filter(|(_, interface, _)| interface == "wl_output")
            .collect();
        outputs.sort_unstable();
        for (name, interface, version) in outputs {
            let id = state.bind(*name, interface, (*version).min(OUTPUT_VERSION))?;
            state.outputs.insert(id, Output::default());
        }
        state.manager = state.bind(manager.0, MANAGER_INTERFACE, manager.2.min(MANAGER_VERSION))?;
        state.roundtrip()?;
        Ok(state)
    }

    fn new_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn bind(&mut self, name: u32, interface: &str, version: u32) -> io::Result<u32> {
        let id = self.new_id();
        let args = Args::default()
            .uint(name)
            .string(interface)
            .uint(version)
            .uint(id);
        self.send(REGISTRY, 0, &args)?;
        Ok(id)
    }

    fn send(&mut self, object: u32, opcode: u16, args: &Args) -> io::Result<()> {
        let size =
            u32::try_from(args.0.len() + 8).map_err(|_| invalid("message too long".into()))?;
        let mut message = Vec::with_capacity(args.0.len() + 8);
        message.extend(object.to_ne_bytes());
        message.extend(((size << 16) | u32::from(opcode)).to_ne_bytes());
        message.extend(&args.0);
        self.stream.write_all(&message)
    }

    /// Waits until the compositor has answered everything sent so far.
    fn roundtrip(&mut self) -> io::Result<()> {
        let callback = self.new_id();
        self.send(DISPLAY, 0, &Args::default().uint(callback))?;
        self.callback = Some(callback);
        while self.callback.is_some() {
            self.dispatch_one()?;
        }
        Ok(())
    }

    fn dispatch_one(&mut self) -> io::Result<Event> {
        let mut header = [0; 8];
        self.stream.read_exact(&mut header)?;
        let object = u32::from_ne_bytes([header[0], header[1], header[2], header[3]]);
        let word = u32::from_ne_bytes([header[4], header[5], header[6], header[7]]);
        let size = (word >> 16) as usize;
        if !(8..=MAX_MESSAGE).contains(&size) {
            return Err(invalid("a Wayland message of a wrong size".into()));
        }
        let mut body = vec![0; size - 8];
        self.stream.read_exact(&mut body)?;
        let mut args = Reader {
            bytes: &body,
            at: 0,
        };
        let opcode = word & 0xffff;
        if object == DISPLAY {
            match opcode {
                0 => {
                    let _ = args.uint()?;
                    let code = args.uint()?;
                    let text = args.string()?.unwrap_or_default();
                    return Err(invalid(format!(
                        "the compositor refused us ({code}): {text}"
                    )));
                }
                _ => return Ok(Event::Other),
            }
        }
        if object == REGISTRY {
            if opcode == 0 {
                let name = args.uint()?;
                let interface = args.string()?.unwrap_or_default();
                let version = args.uint()?;
                self.globals.insert(name, (interface, version));
            }
            return Ok(Event::Other);
        }
        if object == self.manager && self.manager != 0 {
            if opcode == 0 {
                self.toplevels.insert(args.uint()?, Toplevel::default());
            }
            return Ok(Event::Other);
        }
        if let Some(output) = self.outputs.get_mut(&object) {
            match opcode {
                0 => {
                    output.x = args.int()?;
                    output.y = args.int()?;
                    for _ in 0..3 {
                        args.uint()?;
                    }
                    args.string()?;
                    args.string()?;
                    output.turned = args.int()? % 2 == 1;
                }
                1 => {
                    let flags = args.uint()?;
                    if flags & 1 == 1 {
                        output.width = args.int()?;
                        output.height = args.int()?;
                    }
                }
                3 => output.scale = args.int()?,
                4 => output.name = args.string()?,
                _ => {}
            }
            return Ok(Event::Other);
        }
        if let Some(toplevel) = self.toplevels.get_mut(&object) {
            match opcode {
                0 => toplevel.title = args.string()?,
                1 => toplevel.app_id = args.string()?,
                2 => toplevel.output = Some(args.uint()?),
                3 => toplevel.output = None,
                4 => toplevel.maximized = args.words()?.contains(&STATE_MAXIMIZED),
                5 => return Ok(Event::WindowChanged),
                6 => {
                    self.toplevels.remove(&object);
                    self.send(object, DESTROY, &Args::default())?;
                    return Ok(Event::WindowChanged);
                }
                _ => {}
            }
            return Ok(Event::Other);
        }
        if self.callback == Some(object) {
            self.callback = None;
        }
        Ok(Event::Other)
    }

    fn monitors(&self) -> Vec<Monitor> {
        self.outputs
            .iter()
            .enumerate()
            .map(|(index, (id, output))| Monitor {
                name: output
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("output-{id}")),
                area: output.area(),
                primary: index == 0,
            })
            .collect()
    }
}

#[derive(Default)]
struct Args(Vec<u8>);

impl Args {
    fn uint(mut self, value: u32) -> Self {
        self.0.extend(value.to_ne_bytes());
        self
    }

    fn string(mut self, text: &str) -> Self {
        self = self.uint(u32::try_from(text.len() + 1).unwrap_or(u32::MAX));
        self.0.extend(text.as_bytes());
        self.0.push(0);
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
        self
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> io::Result<&[u8]> {
        let slice = self
            .bytes
            .get(self.at..self.at + count)
            .ok_or_else(|| invalid("a truncated Wayland message".into()))?;
        self.at += count.next_multiple_of(4);
        Ok(slice)
    }

    fn uint(&mut self) -> io::Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn int(&mut self) -> io::Result<i32> {
        Ok(i32::from_ne_bytes(self.uint()?.to_ne_bytes()))
    }

    fn string(&mut self) -> io::Result<Option<String>> {
        let length = self.uint()? as usize;
        if length == 0 {
            return Ok(None);
        }
        let bytes = self.take(length)?;
        let text = &bytes[..length - 1];
        Ok(Some(String::from_utf8_lossy(text).into_owned()))
    }

    fn words(&mut self) -> io::Result<Vec<u32>> {
        let length = self.uint()? as usize;
        Ok(self
            .take(length)?
            .chunks_exact(4)
            .map(|word| u32::from_ne_bytes([word[0], word[1], word[2], word[3]]))
            .collect())
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
