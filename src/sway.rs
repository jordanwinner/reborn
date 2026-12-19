//! The sway backend, through its i3-compatible IPC socket.
//!
//! Only floating windows have a free place and size in sway: tiled windows go back to
//! their workspace and the layout decides the rest. Maximizing does not exist there.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::backend::{Error, Watch, WindowSystem};
use crate::screen::{Geometry, Monitor, Placement, Window};

/// Far above any real tree of windows.
const MAX_REPLY: u32 = 64 << 20;
const MAGIC: &[u8; 6] = b"i3-ipc";
const RUN_COMMAND: u32 = 0;
const SUBSCRIBE: u32 = 2;
const GET_OUTPUTS: u32 = 3;
const GET_TREE: u32 = 4;
const EVENTS: &str = r#"["window","workspace","output"]"#;
const SCRATCHPAD: &str = "__i3_scratch";

/// A connection to the IPC socket of sway.
pub struct Sway {
    socket: PathBuf,
    stream: Mutex<UnixStream>,
}

impl Sway {
    /// Connects to the socket of sway, given by `$SWAYSOCK`.
    ///
    /// # Errors
    ///
    /// Fails if nothing listens on `socket`.
    pub fn connect(socket: &Path) -> io::Result<Self> {
        Ok(Self {
            socket: socket.to_path_buf(),
            stream: Mutex::new(crate::process::connect_to_own(socket)?),
        })
    }

    fn request(&self, kind: u32, payload: &str) -> io::Result<Value> {
        let mut stream = self
            .stream
            .lock()
            .map_err(|_| invalid("the connection to sway was poisoned".into()))?;
        let mut message = MAGIC.to_vec();
        let length =
            u32::try_from(payload.len()).map_err(|_| invalid("request too long".into()))?;
        message.extend(length.to_ne_bytes());
        message.extend(kind.to_ne_bytes());
        message.extend(payload.as_bytes());
        stream.write_all(&message)?;
        let (answered, body) = receive(&mut *stream)?;
        if answered != kind {
            return Err(invalid(format!(
                "sway answered message {answered} to {kind}"
            )));
        }
        serde_json::from_slice(&body).map_err(|e| invalid(format!("sway answered: {e}")))
    }
}

impl WindowSystem for Sway {
    fn windows(&self) -> Result<Vec<Window>, Error> {
        let mut windows = Vec::new();
        collect(&self.request(GET_TREE, "")?, None, &mut windows);
        Ok(windows)
    }

    fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let outputs = self.request(GET_OUTPUTS, "")?;
        Ok(outputs
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| o["active"] == true)
            .filter_map(|o| {
                Some(Monitor {
                    name: o["name"].as_str()?.to_owned(),
                    area: rect(&o["rect"])?,
                    primary: o["primary"] == true,
                })
            })
            .collect())
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), Error> {
        let tree = self.request(GET_TREE, "")?;
        let node = find(&tree, id).ok_or_else(|| invalid(format!("sway has no window {id}")))?;
        let mut commands = Vec::new();
        if node["type"] == "floating_con" {
            let (outer, content, title) = (
                rect(&node["rect"]),
                rect(&node["window_rect"]),
                rect(&node["deco_rect"]),
            );
            let (Some(outer), Some(content), Some(title)) = (outer, content, title) else {
                return Err(invalid(format!("sway gave no size for window {id}")).into());
            };
            let width = target.geometry.width + outer.width.saturating_sub(content.width);
            let height =
                target.geometry.height + outer.height.saturating_sub(content.height) + title.height;
            commands.push(format!("resize set {width} {height}"));
            commands.push(format!(
                "move position {} {}",
                target.geometry.x, target.geometry.y
            ));
        }
        // Moving to a position goes to the visible workspace: the workspace comes last.
        if let Some(desktop) = target.desktop {
            commands.push(format!(
                "move container to workspace number {}",
                desktop.saturating_add(1)
            ));
        }
        if commands.is_empty() {
            return Ok(());
        }
        let replies = self.request(
            RUN_COMMAND,
            &format!("[con_id={id}] {}", commands.join(", ")),
        )?;
        for reply in replies.as_array().into_iter().flatten() {
            if reply["success"] != true {
                let error = reply["error"].as_str().unwrap_or("refused");
                return Err(invalid(format!("sway: {error}")).into());
            }
        }
        Ok(())
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, Error> {
        let events = Self::connect(&self.socket)?;
        if events.request(SUBSCRIBE, EVENTS)?["success"] != true {
            return Err(invalid("sway refused the subscription".into()).into());
        }
        Ok(Arc::new(Events(events)))
    }
}

struct Events(Sway);

impl Watch for Events {
    fn next_change(&self) -> Result<(), Error> {
        let mut stream = self
            .0
            .stream
            .lock()
            .map_err(|_| invalid("the connection to sway was poisoned".into()))?;
        receive(&mut *stream)?;
        Ok(())
    }

    fn refresh(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn receive(stream: &mut impl Read) -> io::Result<(u32, Vec<u8>)> {
    let mut header = [0; 14];
    stream.read_exact(&mut header)?;
    if &header[..6] != MAGIC {
        return Err(invalid(
            "sway sent something else than an IPC message".into(),
        ));
    }
    let [length, kind] = [&header[6..10], &header[10..14]]
        .map(|bytes| u32::from_ne_bytes(bytes.try_into().unwrap_or_default()));
    if length > MAX_REPLY {
        return Err(invalid(format!("sway announced a reply of {length} bytes")));
    }
    let mut body = vec![0; length as usize];
    stream.read_exact(&mut body)?;
    Ok((kind, body))
}

/// Gathers the views of `node` and of its children, on `workspace`.
fn collect(node: &Value, workspace: Option<u32>, windows: &mut Vec<Window>) {
    let workspace = if node["type"] == "workspace" {
        number(node)
    } else {
        workspace
    };
    if let Some(window) = view(node, workspace) {
        windows.push(window);
    }
    for child in children(node) {
        collect(child, workspace, windows);
    }
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    ["nodes", "floating_nodes"]
        .into_iter()
        .filter_map(|key| node[key].as_array())
        .flatten()
}

fn find(node: &Value, id: u64) -> Option<&Value> {
    if node["id"].as_u64() == Some(id) {
        return Some(node);
    }
    children(node).find_map(|child| find(child, id))
}

/// Workspace 1 is desktop 0, as on X11; named and hidden workspaces have no number.
fn number(workspace: &Value) -> Option<u32> {
    if workspace["name"] == SCRATCHPAD {
        return None;
    }
    let number = u32::try_from(workspace["num"].as_i64()?).ok()?;
    number.checked_sub(1)
}

/// A window, when `node` is one: it then belongs to a process.
fn view(node: &Value, desktop: Option<u32>) -> Option<Window> {
    let pid = u32::try_from(node["pid"].as_u64()?).ok()?;
    let outer = rect(&node["rect"])?;
    let content = rect(&node["window_rect"])?;
    let title = rect(&node["deco_rect"])?;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let (instance, class) = if node["shell"] == "xwayland" {
        let properties = &node["window_properties"];
        (text(&properties["instance"]), text(&properties["class"]))
    } else {
        (None, text(&node["app_id"]))
    };
    Some(Window {
        id: node["id"].as_u64()?,
        instance,
        class,
        title: text(&node["name"]),
        pid: Some(pid),
        desktop,
        geometry: Geometry {
            x: outer.x,
            y: outer.y.saturating_sub(i32::try_from(title.height).ok()?),
            width: content.width,
            height: content.height,
        },
        maximized: false,
    })
}

fn rect(value: &Value) -> Option<Geometry> {
    let int = |key: &str| i32::try_from(value[key].as_i64()?).ok();
    let size = |key: &str| u32::try_from(value[key].as_u64()?).ok();
    Some(Geometry {
        x: int("x")?,
        y: int("y")?,
        width: size("width")?,
        height: size("height")?,
    })
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
