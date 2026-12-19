//! The KWin backend, for KDE Plasma 6 on Wayland.
//!
//! KWin lets only its scripts read and move windows. Each request writes a small script,
//! loads and runs it over D-Bus, and waits for the script to call reborn back with its
//! answer. Plasma 5 sessions run on X11, where the X11 backend serves them.

use std::cell::Cell;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::backend::{Error, Watch, WindowSystem};
use crate::dbus::{Bus, Value};
use crate::screen::{Geometry, Monitor, Placement, Window};

const ANSWER_TIMEOUT: Duration = Duration::from_secs(3);
const WATCH: &str = "reborn-watch";

const WINDOWS: &str = r"
const desktops = workspace.desktops;
send('windows', workspace.windowList()
    .filter(w => w.normalWindow && w.managed && !w.deleted)
    .map(w => ({
        id: w.internalId.toString(),
        class: w.resourceClass,
        instance: w.resourceName,
        title: w.caption,
        pid: w.pid,
        desktop: w.desktops.length === 1 ? desktops.indexOf(w.desktops[0]) : -1,
        x: w.frameGeometry.x,
        y: w.frameGeometry.y,
        width: w.clientGeometry.width,
        height: w.clientGeometry.height,
        maximized: w.maximizeMode === 3,
    })));
";

const MONITORS: &str = r"
const order = workspace.screenOrder;
send('monitors', workspace.screens.map(o => ({
    name: o.name,
    x: o.geometry.x,
    y: o.geometry.y,
    width: o.geometry.width,
    height: o.geometry.height,
    primary: order.length > 0 && order[0] === o,
})));
";

const PLACE: &str = r"
const window = workspace.windowList().find(w =>
    w.internalId.toString().replace(/[^0-9a-f]/gi, '').slice(0, 16).toLowerCase() === target.id);
if (window) {
    if (target.desktop >= 0 && target.desktop < workspace.desktops.length) {
        window.desktops = [workspace.desktops[target.desktop]];
    }
    window.setMaximize(false, false);
    const frame = window.frameGeometry;
    const client = window.clientGeometry;
    window.frameGeometry = {
        x: target.x,
        y: target.y,
        width: target.width + frame.width - client.width,
        height: target.height + frame.height - client.height,
    };
    if (target.maximized) {
        window.setMaximize(true, true);
    }
}
send('placed', window !== undefined);
";

const WATCH_SCRIPT: &str = r"
function changed() {
    callDBus(REBORN, '/reborn', 'org.reborn.Reborn', 'changed');
}
function follow(window) {
    window.frameGeometryChanged.connect(changed);
    window.desktopsChanged.connect(changed);
    window.maximizedChanged.connect(changed);
    window.captionChanged.connect(changed);
}
workspace.windowList().forEach(follow);
workspace.windowAdded.connect(window => { follow(window); changed(); });
workspace.windowRemoved.connect(changed);
workspace.screensChanged.connect(changed);
workspace.desktopsChanged.connect(changed);
";

/// KWin, reached on the session bus.
pub struct KWin {
    bus: Bus,
    address: String,
    service: String,
    /// The unique bus name of KWin: only its calls are believed.
    owner: String,
    scripts: PathBuf,
    runs: Cell<u32>,
}

impl KWin {
    /// Connects to the bus at `address` and checks that `service` (`org.kde.KWin`) is on
    /// it. Scripts are written in `scripts`, created private to the user. From then on,
    /// only calls from the client that owns `service` are believed.
    ///
    /// # Errors
    ///
    /// Fails if the bus cannot be reached, KWin is not on it, or `scripts` cannot be made.
    pub fn connect(address: &str, service: &str, scripts: &Path) -> io::Result<Self> {
        let bus = Bus::connect(address)?;
        let owner = bus
            .owner(service)
            .map_err(|e| invalid(format!("{service} is not on the session bus: {e}")))?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(scripts)?;
        crate::store::ensure_private(scripts, true)?;
        Ok(Self {
            bus,
            address: address.to_owned(),
            service: service.to_owned(),
            owner,
            scripts: scripts.to_path_buf(),
            runs: Cell::new(0),
        })
    }

    /// Runs `body` as a script and returns what it sends as `member`.
    fn ask(&self, member: &str, body: &str) -> io::Result<String> {
        self.runs.set(self.runs.get() + 1);
        let plugin = format!("reborn-{}-{}", std::process::id(), self.runs.get());
        let path = self.scripts.join(format!("{plugin}.js"));
        let answer = self
            .load(&plugin, &path, &script(self.bus.name(), body))
            .and_then(|()| self.answer(member));
        let removed = fs::remove_file(&path);
        let unloaded = self.unload(&plugin);
        let answer = answer?;
        removed?;
        unloaded?;
        Ok(answer)
    }

    fn load(&self, plugin: &str, path: &Path, text: &str) -> io::Result<()> {
        crate::store::write_atomically(path, text.as_bytes())?;
        let loaded = self.bus.call(
            &self.service,
            "/Scripting",
            "org.kde.kwin.Scripting",
            "loadScript",
            &[
                Value::Str(path.to_string_lossy().into_owned()),
                Value::Str(plugin.into()),
            ],
        )?;
        let [Value::Int32(id @ 0..)] = loaded.as_slice() else {
            return Err(invalid(format!("KWin refused the script {plugin}")));
        };
        self.bus.call(
            &self.service,
            &format!("/Scripting/Script{id}"),
            "org.kde.kwin.Script",
            "run",
            &[],
        )?;
        Ok(())
    }

    fn unload(&self, plugin: &str) -> io::Result<()> {
        self.bus.call(
            &self.service,
            "/Scripting",
            "org.kde.kwin.Scripting",
            "unloadScript",
            &[Value::Str(plugin.into())],
        )?;
        Ok(())
    }

    /// Waits for KWin to send `member`, at most [`ANSWER_TIMEOUT`] in all, however many
    /// other calls arrive meanwhile.
    fn answer(&self, member: &str) -> io::Result<String> {
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let call = Some(left)
                .filter(|left| !left.is_zero())
                .ok_or_else(|| invalid("the time is up".into()))
                .and_then(|left| self.bus.next_call(Some(left)))
                .map_err(|e| invalid(format!("KWin did not run the reborn script in time: {e}")))?;
            self.bus.reply(&call, &[])?;
            if call.sender() == self.owner && call.member() == member {
                if let [Value::Str(answer)] = call.args() {
                    return Ok(answer.clone());
                }
            }
        }
    }
}

impl WindowSystem for KWin {
    fn windows(&self) -> Result<Vec<Window>, Error> {
        let reported: Vec<Reported> = serde_json::from_str(&self.ask("windows", WINDOWS)?)?;
        Ok(reported.into_iter().filter_map(Reported::window).collect())
    }

    fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let reported: Vec<Screen> = serde_json::from_str(&self.ask("monitors", MONITORS)?)?;
        Ok(reported.into_iter().filter_map(Screen::monitor).collect())
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), Error> {
        let Geometry {
            x,
            y,
            width,
            height,
        } = target.geometry;
        let description = serde_json::json!({
            "id": format!("{id:016x}"),
            "x": x,
            "y": y,
            "width": width,
            "height": height,
            "desktop": target.desktop.map_or(-1, i64::from),
            "maximized": target.maximized,
        });
        let body = format!("const target = {description};\n{PLACE}");
        if serde_json::from_str(&self.ask("placed", &body)?)? {
            Ok(())
        } else {
            Err(invalid(format!("KWin has no window {id:016x}")).into())
        }
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, Error> {
        let events = Bus::connect(&self.address)?;
        self.unload(WATCH)?;
        let path = self.scripts.join(format!("{WATCH}.js"));
        self.load(WATCH, &path, &script(events.name(), WATCH_SCRIPT))?;
        Ok(Arc::new(Events {
            bus: events,
            owner: self.owner.clone(),
        }))
    }
}

/// The calls KWin makes when windows change, told from those of anyone else.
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

/// `body`, after the bus name of reborn and a `send` helper that calls reborn back.
fn script(reborn: &str, body: &str) -> String {
    let name = serde_json::Value::from(reborn);
    format!(
        "const REBORN = {name};\n\
         function send(member, value) {{\n    \
         callDBus(REBORN, '/reborn', 'org.reborn.Reborn', member, JSON.stringify(value));\n\
         }}\n{body}"
    )
}

#[derive(Deserialize)]
struct Reported {
    id: String,
    class: String,
    instance: String,
    title: String,
    pid: i64,
    desktop: i64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    maximized: bool,
}

impl Reported {
    fn window(self) -> Option<Window> {
        let hex: String = self
            .id
            .chars()
            .filter(char::is_ascii_hexdigit)
            .take(16)
            .collect();
        let text = |value: String| Some(value).filter(|v| !v.is_empty());
        Some(Window {
            id: u64::from_str_radix(&hex, 16).ok()?,
            instance: text(self.instance),
            class: text(self.class),
            title: text(self.title),
            pid: u32::try_from(self.pid).ok().filter(|&pid| pid > 0),
            desktop: u32::try_from(self.desktop).ok(),
            geometry: Geometry {
                x: round(self.x)?,
                y: round(self.y)?,
                width: round(self.width)?,
                height: round(self.height)?,
            },
            maximized: self.maximized,
        })
    }
}

#[derive(Deserialize)]
struct Screen {
    name: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    primary: bool,
}

impl Screen {
    fn monitor(self) -> Option<Monitor> {
        Some(Monitor {
            name: self.name,
            area: Geometry {
                x: round(self.x)?,
                y: round(self.y)?,
                width: round(self.width)?,
                height: round(self.height)?,
            },
            primary: self.primary,
        })
    }
}

/// KWin works in fractional pixels; reborn in whole ones.
fn round<T: std::str::FromStr>(value: f64) -> Option<T> {
    format!("{value:.0}").parse().ok()
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
