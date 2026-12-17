//! What reborn needs from a window system, whether X11 or a Wayland compositor.

use std::path::Path;
use std::sync::Arc;

use crate::screen::{Monitor, Placement, Window};
use crate::sway::Sway;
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
    fn place(&self, id: u32, target: &Placement) -> Result<(), Error>;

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

/// Connects to sway through `sway_socket` (`$SWAYSOCK`) when it answers, otherwise to the
/// X server `display` (`$DISPLAY` when `None`).
///
/// # Errors
///
/// Fails if neither can be reached; the error is the one of the X server.
pub fn connect(
    sway_socket: Option<&Path>,
    display: Option<&str>,
) -> Result<Box<dyn WindowSystem>, Error> {
    if let Some(Ok(sway)) = sway_socket.map(Sway::connect) {
        return Ok(Box::new(sway));
    }
    Ok(Box::new(X11::connect(display)?))
}
