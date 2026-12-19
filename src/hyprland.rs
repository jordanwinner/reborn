//! The Hyprland backend, through the sockets of its instance directory.
//!
//! Every request opens the command socket, sends one command and reads the reply until
//! Hyprland hangs up. Hyprland 0.55 brought Lua dispatchers and 0.57 dropped the old ones,
//! so the Lua form is tried first and the old one used, from then on, if it is unknown.
//! Only floating windows have a free place and size; tiled windows go back to their
//! workspace and the layout decides the rest.

use std::cell::Cell;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::backend::{Error, Watch, WindowSystem};
use crate::screen::{Geometry, Monitor, Placement, Window};

const COMMANDS: &str = ".socket.sock";
const EVENTS: &str = ".socket2.sock";
const TIMEOUT: Duration = Duration::from_secs(5);
const UNKNOWN_DISPATCHER: &str = "Invalid dispatcher";

/// A Hyprland instance, found in `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE`.
pub struct Hyprland {
    dir: PathBuf,
    legacy: Cell<bool>,
}

impl Hyprland {
    /// Uses the instance directory `dir`.
    ///
    /// # Errors
    ///
    /// Fails if `dir` holds no command socket.
    pub fn new(dir: &Path) -> io::Result<Self> {
        if !std::fs::metadata(dir.join(COMMANDS))?
            .file_type()
            .is_socket()
        {
            return Err(invalid(format!(
                "{} is not a Hyprland instance",
                dir.display()
            )));
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            legacy: Cell::new(false),
        })
    }

    fn request(&self, command: &str) -> io::Result<String> {
        let mut stream = crate::process::connect_to_own(&self.dir.join(COMMANDS))?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.write_all(command.as_bytes())?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply)?;
        Ok(reply)
    }

    fn json(&self, command: &str) -> io::Result<Value> {
        serde_json::from_str(&self.request(command)?)
            .map_err(|e| invalid(format!("Hyprland answered {command}: {e}")))
    }

    fn dispatch(&self, id: u64, action: &Action) -> Result<(), Error> {
        if !self.legacy.get() {
            let reply = self.request(&action.lua(id))?;
            if reply != UNKNOWN_DISPATCHER {
                return accepted(&reply);
            }
            self.legacy.set(true);
        }
        accepted(&self.request(&action.legacy(id))?)
    }
}

enum Action {
    Resize(u32, u32),
    Move(i32, i32),
    Workspace(u32),
}

impl Action {
    fn lua(&self, id: u64) -> String {
        let (dispatcher, arguments) = match self {
            Self::Resize(width, height) => ("resize", format!("x = {width}, y = {height}")),
            Self::Move(x, y) => ("move", format!("x = {x}, y = {y}")),
            Self::Workspace(number) => ("move", format!("workspace = '{number}', follow = false")),
        };
        format!(
            "/dispatch hl.dsp.window.{dispatcher}({{ {arguments}, window = 'address:0x{id:x}' }})"
        )
    }

    fn legacy(&self, id: u64) -> String {
        let arguments = match self {
            Self::Resize(width, height) => format!("resizewindowpixel exact {width} {height}"),
            Self::Move(x, y) => format!("movewindowpixel exact {x} {y}"),
            Self::Workspace(number) => format!("movetoworkspacesilent {number}"),
        };
        format!("/dispatch {arguments},address:0x{id:x}")
    }
}

impl WindowSystem for Hyprland {
    fn windows(&self) -> Result<Vec<Window>, Error> {
        let clients = self.json("j/clients")?;
        Ok(clients
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["mapped"] == true)
            .filter_map(window)
            .collect())
    }

    fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let monitors = self.json("j/monitors")?;
        Ok(monitors
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["disabled"] != true)
            .filter_map(monitor)
            .collect())
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), Error> {
        let clients = self.json("j/clients")?;
        let client = clients
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| address(c) == Some(id))
            .ok_or_else(|| invalid(format!("Hyprland has no window 0x{id:x}")))?;
        let mut actions = Vec::new();
        if client["floating"] == true {
            let Geometry {
                x,
                y,
                width,
                height,
            } = target.geometry;
            actions.extend([Action::Resize(width, height), Action::Move(x, y)]);
        }
        if let Some(desktop) = target.desktop {
            actions.push(Action::Workspace(desktop.saturating_add(1)));
        }
        actions
            .iter()
            .try_for_each(|action| self.dispatch(id, action))
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, Error> {
        let stream = crate::process::connect_to_own(&self.dir.join(EVENTS))?;
        Ok(Arc::new(Events(Mutex::new(BufReader::new(stream)))))
    }
}

struct Events(Mutex<BufReader<UnixStream>>);

impl Watch for Events {
    fn next_change(&self) -> Result<(), Error> {
        let mut line = String::new();
        let read = self
            .0
            .lock()
            .map_err(|_| invalid("the Hyprland event socket was poisoned".into()))?
            .read_line(&mut line)?;
        if read == 0 {
            return Err(invalid("Hyprland closed its event socket".into()).into());
        }
        Ok(())
    }

    fn refresh(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn accepted(reply: &str) -> Result<(), Error> {
    if reply == "ok" {
        Ok(())
    } else {
        Err(invalid(format!("Hyprland: {reply}")).into())
    }
}

fn address(client: &Value) -> Option<u64> {
    let hex = client["address"].as_str()?.strip_prefix("0x")?;
    u64::from_str_radix(hex, 16).ok()
}

/// Workspace 1 is desktop 0, as on X11; named and special workspaces have no number.
fn desktop(workspace: &Value) -> Option<u32> {
    u32::try_from(workspace["id"].as_i64()?)
        .ok()?
        .checked_sub(1)
}

fn window(client: &Value) -> Option<Window> {
    let pair = |key: &str| -> Option<(i64, i64)> {
        match client[key].as_array()?.as_slice() {
            [a, b] => Some((a.as_i64()?, b.as_i64()?)),
            _ => None,
        }
    };
    let (x, y) = pair("at")?;
    let (width, height) = pair("size")?;
    let text = |key: &str| client[key].as_str().map(str::to_owned);
    Some(Window {
        id: address(client)?,
        instance: None,
        class: text("class"),
        title: text("title"),
        pid: client["pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok()),
        desktop: desktop(&client["workspace"]),
        geometry: Geometry {
            x: i32::try_from(x).ok()?,
            y: i32::try_from(y).ok()?,
            width: u32::try_from(width).ok()?,
            height: u32::try_from(height).ok()?,
        },
        maximized: false,
    })
}

/// A monitor in layout pixels: its mode divided by its scale, turned with it.
fn monitor(value: &Value) -> Option<Monitor> {
    let scale = value["scale"].as_f64().filter(|s| *s > 0.0)?;
    let logical = |key: &str| -> Option<u32> {
        let pixels = u32::try_from(value[key].as_u64()?).ok()?;
        format!("{:.0}", f64::from(pixels) / scale).parse().ok()
    };
    let (mut width, mut height) = (logical("width")?, logical("height")?);
    if value["transform"].as_u64()? % 2 == 1 {
        (width, height) = (height, width);
    }
    Some(Monitor {
        name: value["name"].as_str()?.to_owned(),
        area: Geometry {
            x: i32::try_from(value["x"].as_i64()?).ok()?,
            y: i32::try_from(value["y"].as_i64()?).ok()?,
            width,
            height,
        },
        primary: false,
    })
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
