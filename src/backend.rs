//! What reborn needs from a window system, whether X11 or a Wayland compositor.

use std::path::PathBuf;
use std::sync::Arc;

use crate::gnome::Gnome;
use crate::hyprland::Hyprland;
use crate::kwin::KWin;
use crate::process;
use crate::screen::{Monitor, Placement, Window};
use crate::sway::Sway;
use crate::wlroots::Wlroots;
use crate::x11::X11;

/// Any failure of a window system.
pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// A window system that can be read, watched and asked to place windows.
pub trait WindowSystem {
    /// The top-level windows of the session.
    ///
    /// # Errors
    ///
    /// Fails if the window system cannot be read.
    fn windows(&self) -> Result<Vec<Window>, Error>;

    /// The connected monitors.
    ///
    /// # Errors
    ///
    /// Fails if the window system cannot be read.
    fn monitors(&self) -> Result<Vec<Monitor>, Error>;

    /// Asks for window `id` to go to `target`, as far as the window system allows.
    ///
    /// # Errors
    ///
    /// Fails if the window is gone or the request is refused.
    fn place(&self, id: u64, target: &Placement) -> Result<(), Error>;

    /// Opens a separate connection that wakes up on every change of the session.
    ///
    /// # Errors
    ///
    /// Fails if the window system cannot be reached or refuses the subscription.
    fn watch(&self) -> Result<Arc<dyn Watch>, Error>;
}

/// A connection that sleeps until the session changes.
pub trait Watch: Send + Sync {
    /// Sleeps until something that may have changed the session happens.
    ///
    /// # Errors
    ///
    /// Fails when the window system is gone, for instance at logout.
    fn next_change(&self) -> Result<(), Error>;

    /// Follows the windows that appeared since the last call, if the window system needs it.
    ///
    /// # Errors
    ///
    /// Fails if the window system cannot be reached.
    fn refresh(&self) -> Result<(), Error>;
}

/// A Wayland compositor that reborn can talk to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compositor {
    /// The IPC socket of sway, `$SWAYSOCK`.
    Sway(PathBuf),
    /// The instance directory of Hyprland, holding its sockets.
    Hyprland(PathBuf),
    /// KWin on the session bus at `bus`, under the name `service`; the scripts reborn
    /// gives it are written in `scripts`.
    KWin {
        bus: String,
        service: String,
        scripts: PathBuf,
    },
    /// GNOME Shell with the reborn extension, on the session bus at `bus`.
    Gnome { bus: String },
    /// A wlroots compositor at the Wayland `socket`, whose processes are in `proc_root`.
    Wlroots { socket: PathBuf, proc_root: PathBuf },
}

/// Connects to the first of `compositors` that answers, otherwise to the X server
/// `display` (`$DISPLAY` when `None`).
///
/// # Errors
///
/// Fails if none can be reached; the error is the one of the X server.
pub fn connect(
    compositors: &[Compositor],
    display: Option<&str>,
) -> Result<Box<dyn WindowSystem>, Error> {
    for compositor in compositors {
        let found: Option<Box<dyn WindowSystem>> = match compositor {
            Compositor::Sway(socket) => Sway::connect(socket).ok().map(|s| Box::new(s) as _),
            Compositor::Hyprland(dir) => Hyprland::new(dir).ok().map(|h| Box::new(h) as _),
            Compositor::KWin {
                bus,
                service,
                scripts,
            } => KWin::connect(bus, service, scripts)
                .ok()
                .map(|k| Box::new(k) as _),
            Compositor::Gnome { bus } => Gnome::connect(bus).ok().map(|g| Box::new(g) as _),
            Compositor::Wlroots { socket, proc_root } => process::current_user()
                .and_then(|user| Wlroots::connect(socket, proc_root, user))
                .ok()
                .map(|w| Box::new(w) as _),
        };
        if let Some(system) = found {
            return Ok(system);
        }
    }
    Ok(Box::new(X11::connect(display)?))
}
