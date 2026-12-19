//! The GNOME backend, for GNOME Shell on Wayland or X11.
//!
//! GNOME Shell lets no program outside it read or move windows, so the reborn extension
//! does it from inside and answers on the session bus as `org.reborn.Shell`.

use std::io;
use std::sync::Arc;

use serde::Deserialize;

use crate::backend::{Error, Watch, WindowSystem};
use crate::dbus::{Bus, Value};
use crate::screen::{Geometry, Monitor, Placement, Window};

const SERVICE: &str = "org.reborn.Shell";
const SHELL: &str = "org.gnome.Shell";
const PATH: &str = "/org/reborn/Shell";
const INTERFACE: &str = "org.reborn.Shell";

/// GNOME Shell with the reborn extension, reached on the session bus.
pub struct Gnome {
    bus: Bus,
    address: String,
    /// The unique bus name of GNOME Shell, which runs the extension.
    owner: String,
}

impl Gnome {
    /// Connects to the bus at `address` and checks that the extension is on it, inside
    /// GNOME Shell: `org.reborn.Shell` must belong to the client that owns
    /// `org.gnome.Shell`. Every call then goes to that client only.
    ///
    /// # Errors
    ///
    /// Fails if the bus cannot be reached, the extension is not running, or another
    /// program holds its name.
    pub fn connect(address: &str) -> io::Result<Self> {
        let bus = Bus::connect(address)?;
        let owner = bus.owner(SERVICE).map_err(|e| {
            invalid(format!(
                "the reborn GNOME Shell extension is not running: {e}"
            ))
        })?;
        if bus.owner(SHELL).ok().as_deref() != Some(owner.as_str()) {
            return Err(invalid(format!(
                "{SERVICE} is held by {owner}, which is not GNOME Shell"
            )));
        }
        Ok(Self {
            bus,
            address: address.to_owned(),
            owner,
        })
    }

    fn ask(&self, member: &str, args: &[Value]) -> io::Result<Vec<Value>> {
        self.bus.call(&self.owner, PATH, INTERFACE, member, args)
    }

    fn json(&self, member: &str) -> io::Result<String> {
        match self.ask(member, &[])?.as_slice() {
            [Value::Str(text)] => Ok(text.clone()),
            other => Err(invalid(format!("{member} answered {other:?}"))),
        }
    }
}

impl WindowSystem for Gnome {
    fn windows(&self) -> Result<Vec<Window>, Error> {
        let reported: Vec<Reported> = serde_json::from_str(&self.json("Windows")?)?;
        Ok(reported.into_iter().map(Reported::window).collect())
    }

    fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let reported: Vec<Screen> = serde_json::from_str(&self.json("Monitors")?)?;
        Ok(reported.into_iter().map(Screen::monitor).collect())
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), Error> {
        let Geometry {
            x,
            y,
            width,
            height,
        } = target.geometry;
        let description = serde_json::json!({
            "id": id,
            "x": x,
            "y": y,
            "width": width,
            "height": height,
            "desktop": target.desktop.map_or(-1, i64::from),
            "maximized": target.maximized,
        });
        match self
            .ask("Place", &[Value::Str(description.to_string())])?
            .as_slice()
        {
            [Value::Bool(true)] => Ok(()),
            _ => Err(invalid(format!("GNOME Shell has no window {id}")).into()),
        }
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, Error> {
        let events = Bus::connect(&self.address)?;
        events.call(&self.owner, PATH, INTERFACE, "Watch", &[])?;
        Ok(Arc::new(Events {
            bus: events,
            owner: self.owner.clone(),
        }))
    }
}

/// The calls GNOME Shell makes when windows change, told from those of anyone else.
struct Events {
    bus: Bus,
    owner: String,
}

impl Watch for Events {
    fn next_change(&self) -> Result<(), Error> {
        loop {
            let call = self.bus.next_call(None)?;
            self.bus.reply(&call, &[])?;
            if call.sender() == self.owner {
                return Ok(());
            }
        }
    }

    fn refresh(&self) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Deserialize)]
struct Reported {
    id: u64,
    class: String,
    instance: String,
    title: String,
    pid: i64,
    desktop: i64,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

impl Reported {
    fn window(self) -> Window {
        let text = |value: String| Some(value).filter(|v| !v.is_empty());
        Window {
            id: self.id,
            instance: text(self.instance),
            class: text(self.class),
            title: text(self.title),
            pid: u32::try_from(self.pid).ok().filter(|&pid| pid > 0),
            desktop: u32::try_from(self.desktop).ok(),
            geometry: Geometry {
                x: self.x,
                y: self.y,
                width: self.width,
                height: self.height,
            },
            maximized: self.maximized,
        }
    }
}

#[derive(Deserialize)]
struct Screen {
    name: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    primary: bool,
}

impl Screen {
    fn monitor(self) -> Monitor {
        Monitor {
            name: self.name,
            area: Geometry {
                x: self.x,
                y: self.y,
                width: self.width,
                height: self.height,
            },
            primary: self.primary,
        }
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
