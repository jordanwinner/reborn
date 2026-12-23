use std::fmt;
use std::sync::Arc;

use x11rb::connection::Connection;
use x11rb::errors::{ConnectError, ConnectionError, ReplyError};
use x11rb::protocol::ErrorKind;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
    GetPropertyReply, Window as XWindow,
};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_DESKTOP,
        _NET_WM_STATE,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_MOVERESIZE_WINDOW,
        _NET_FRAME_EXTENTS,
        UTF8_STRING,
    }
}

const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;
const SOURCE_PAGER: u32 = 2;
const NORTH_WEST_GRAVITY: u32 = 1;
const MOVE_X_Y_WIDTH_HEIGHT: u32 = 0xF00;
const STATE_REMOVE: u32 = 0;
const STATE_ADD: u32 = 1;

use crate::backend::{self, Watch, WindowSystem};
use crate::screen::Monitor;
pub use crate::screen::{Geometry, Placement, Window};

/// Why the X server could not be read.
#[derive(Debug)]
pub enum Error {
    Connect(ConnectError),
    Connection(ConnectionError),
    Reply(ReplyError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(e) => write!(f, "cannot connect to the X server: {e}"),
            Self::Connection(e) => write!(f, "X connection failed: {e}"),
            Self::Reply(e) => write!(f, "X request failed: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ConnectError> for Error {
    fn from(e: ConnectError) -> Self {
        Self::Connect(e)
    }
}

impl From<ConnectionError> for Error {
    fn from(e: ConnectionError) -> Self {
        Self::Connection(e)
    }
}

impl From<ReplyError> for Error {
    fn from(e: ReplyError) -> Self {
        Self::Reply(e)
    }
}

/// A connection to an X11 display.
pub struct X11 {
    display: Option<String>,
    conn: RustConnection,
    root: XWindow,
    atoms: Atoms,
}

impl X11 {
    /// Connects to `display`, or to `$DISPLAY` when `None`.
    ///
    /// # Errors
    ///
    /// Fails if the display cannot be reached or the atoms cannot be interned.
    pub fn connect(display: Option<&str>) -> Result<Self, Error> {
        let (conn, screen) = x11rb::connect(display)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Self {
            display: display.map(str::to_owned),
            conn,
            root,
            atoms,
        })
    }

    /// The managed windows, in the order of `_NET_CLIENT_LIST`, leaving out docks, panels
    /// and desktop windows.
    ///
    /// Windows that disappear while being read are skipped.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the server answers with an error other than
    /// a missing window.
    pub fn windows(&self) -> Result<Vec<Window>, Error> {
        let ids = self.client_ids()?;
        let mut windows = Vec::with_capacity(ids.len());
        for id in ids {
            let read = match self.is_dock_or_desktop(id) {
                Ok(true) => continue,
                Ok(false) => self.window(id),
                Err(e) => Err(e),
            };
            match read {
                Ok(window) => windows.push(window),
                Err(Error::Reply(ReplyError::X11Error(e)))
                    if matches!(e.error_kind, ErrorKind::Window | ErrorKind::Drawable) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(windows)
    }

    /// The active monitors, as `RandR` describes them.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the server lacks `RandR` 1.5.
    pub fn monitors(&self) -> Result<Vec<Monitor>, Error> {
        let reply = self.conn.randr_get_monitors(self.root, true)?.reply()?;
        reply
            .monitors
            .into_iter()
            .map(|m| {
                let name = self.conn.get_atom_name(m.name)?.reply()?.name;
                Ok(Monitor {
                    name: String::from_utf8_lossy(&name).into_owned(),
                    area: Geometry {
                        x: m.x.into(),
                        y: m.y.into(),
                        width: m.width.into(),
                        height: m.height.into(),
                    },
                    primary: m.primary,
                })
            })
            .collect()
    }

    /// Asks to be told about windows being opened, closed, moved, resized or sent to another
    /// workspace. Call it again after each change so that new windows are watched too.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the server rejects a request.
    pub fn subscribe(&self) -> Result<(), Error> {
        let root = ChangeWindowAttributesAux::new()
            .event_mask(EventMask::PROPERTY_CHANGE | EventMask::SUBSTRUCTURE_NOTIFY);
        self.conn
            .change_window_attributes(self.root, &root)?
            .check()?;
        let client = ChangeWindowAttributesAux::new()
            .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY);
        for id in self.client_ids()? {
            match self.conn.change_window_attributes(id, &client)?.check() {
                Err(ReplyError::X11Error(e)) if e.error_kind == ErrorKind::Window => {}
                other => other?,
            }
        }
        Ok(())
    }

    /// Sleeps until the X server reports something that may have changed the session.
    ///
    /// # Errors
    ///
    /// Fails when the connection to the X server is lost, for instance at logout.
    pub fn next_change(&self) -> Result<(), Error> {
        self.conn.wait_for_event()?;
        Ok(())
    }

    /// Asks the window manager to move window `id` to `target`, as a pager would.
    ///
    /// The workspace is set first; a maximized window is unmaximized before it is moved,
    /// since window managers ignore moves of maximized windows, and maximized last.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the server rejects a request.
    pub fn place(&self, id: u32, target: &Placement) -> Result<(), Error> {
        if let Some(desktop) = target.desktop {
            self.request(
                id,
                self.atoms._NET_WM_DESKTOP,
                [desktop, SOURCE_PAGER, 0, 0, 0],
            )?;
        }
        if !target.maximized {
            self.set_maximized(id, STATE_REMOVE)?;
        }
        let g = target.geometry;
        let flags = NORTH_WEST_GRAVITY | MOVE_X_Y_WIDTH_HEIGHT | SOURCE_PAGER << 12;
        self.request(
            id,
            self.atoms._NET_MOVERESIZE_WINDOW,
            [
                flags,
                u32::from_ne_bytes(g.x.to_ne_bytes()),
                u32::from_ne_bytes(g.y.to_ne_bytes()),
                g.width,
                g.height,
            ],
        )?;
        if target.maximized {
            self.set_maximized(id, STATE_ADD)?;
        }
        Ok(())
    }

    fn set_maximized(&self, id: XWindow, action: u32) -> Result<(), Error> {
        let (vert, horz) = (
            self.atoms._NET_WM_STATE_MAXIMIZED_VERT,
            self.atoms._NET_WM_STATE_MAXIMIZED_HORZ,
        );
        self.request(
            id,
            self.atoms._NET_WM_STATE,
            [action, vert, horz, SOURCE_PAGER, 0],
        )
    }

    fn request(&self, id: XWindow, kind: Atom, data: [u32; 5]) -> Result<(), Error> {
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let event = ClientMessageEvent::new(32, id, kind, data);
        self.conn
            .send_event(false, self.root, mask, event)?
            .check()?;
        Ok(())
    }

    fn window(&self, id: XWindow) -> Result<Window, Error> {
        let size = self.conn.get_geometry(id)?.reply()?;
        let origin = self
            .conn
            .translate_coordinates(id, self.root, 0, 0)?
            .reply()?;
        let (instance, class) = parse_wm_class(
            &self
                .property(id, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into())?
                .value,
        );
        let title = text(
            &self
                .property(id, self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING)?
                .value,
        )
        .or_else(|| {
            text(
                &self
                    .property(id, AtomEnum::WM_NAME.into(), AtomEnum::ANY.into())
                    .ok()?
                    .value,
            )
        });
        let (left, top) = self.frame_offset(id)?;
        Ok(Window {
            id: id.into(),
            instance,
            class,
            title,
            pid: self.cardinal(id, self.atoms._NET_WM_PID)?,
            desktop: self
                .cardinal(id, self.atoms._NET_WM_DESKTOP)?
                .filter(|&d| d != ALL_DESKTOPS),
            maximized: self.is_maximized(id)?,
            geometry: Geometry {
                x: i32::from(origin.dst_x)
                    .saturating_sub(i32::from(size.border_width))
                    .saturating_sub(left),
                y: i32::from(origin.dst_y)
                    .saturating_sub(i32::from(size.border_width))
                    .saturating_sub(top),
                width: size.width.into(),
                height: size.height.into(),
            },
        })
    }

    /// The size of the decorations left of and above the window, from `_NET_FRAME_EXTENTS`.
    fn frame_offset(&self, id: XWindow) -> Result<(i32, i32), Error> {
        let extents: Vec<u32> = self
            .property(id, self.atoms._NET_FRAME_EXTENTS, AtomEnum::CARDINAL.into())?
            .value32()
            .map(Iterator::collect)
            .unwrap_or_default();
        Ok(match extents.as_slice() {
            [left, _, top, _] => (
                i32::try_from(*left).unwrap_or(0),
                i32::try_from(*top).unwrap_or(0),
            ),
            _ => (0, 0),
        })
    }

    fn client_ids(&self) -> Result<Vec<XWindow>, Error> {
        let list = self.property(
            self.root,
            self.atoms._NET_CLIENT_LIST,
            AtomEnum::WINDOW.into(),
        )?;
        Ok(list.value32().map(Iterator::collect).unwrap_or_default())
    }

    fn is_dock_or_desktop(&self, id: XWindow) -> Result<bool, Error> {
        let kinds = self.property(id, self.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM.into())?;
        let atoms: Vec<Atom> = kinds.value32().map(Iterator::collect).unwrap_or_default();
        Ok(atoms.contains(&self.atoms._NET_WM_WINDOW_TYPE_DOCK)
            || atoms.contains(&self.atoms._NET_WM_WINDOW_TYPE_DESKTOP))
    }

    fn is_maximized(&self, id: XWindow) -> Result<bool, Error> {
        let state = self.property(id, self.atoms._NET_WM_STATE, AtomEnum::ATOM.into())?;
        let atoms: Vec<Atom> = state.value32().map(Iterator::collect).unwrap_or_default();
        Ok(atoms.contains(&self.atoms._NET_WM_STATE_MAXIMIZED_VERT)
            && atoms.contains(&self.atoms._NET_WM_STATE_MAXIMIZED_HORZ))
    }

    fn cardinal(&self, id: XWindow, name: Atom) -> Result<Option<u32>, Error> {
        Ok(self
            .property(id, name, AtomEnum::CARDINAL.into())?
            .value32()
            .and_then(|mut values| values.next()))
    }

    fn property(&self, id: XWindow, name: Atom, kind: Atom) -> Result<GetPropertyReply, Error> {
        Ok(self
            .conn
            .get_property(false, id, name, kind, 0, u32::MAX)?
            .reply()?)
    }
}

/// Splits a `WM_CLASS` value into its instance and class names.
#[must_use]
pub fn parse_wm_class(value: &[u8]) -> (Option<String>, Option<String>) {
    let mut parts = value
        .split(|&b| b == 0)
        .filter(|part| !part.is_empty())
        .map(|part| String::from_utf8_lossy(part).into_owned());
    (parts.next(), parts.next())
}

fn text(value: &[u8]) -> Option<String> {
    (!value.is_empty()).then(|| String::from_utf8_lossy(value).into_owned())
}

impl WindowSystem for X11 {
    fn windows(&self) -> Result<Vec<Window>, backend::Error> {
        Ok(self.windows()?)
    }

    fn monitors(&self) -> Result<Vec<Monitor>, backend::Error> {
        Ok(self.monitors()?)
    }

    fn place(&self, id: u64, target: &Placement) -> Result<(), backend::Error> {
        Ok(self.place(u32::try_from(id)?, target)?)
    }

    fn watch(&self) -> Result<Arc<dyn Watch>, backend::Error> {
        let watch = Self::connect(self.display.as_deref())?;
        watch.subscribe()?;
        Ok(Arc::new(watch))
    }
}

impl Watch for X11 {
    fn next_change(&self) -> Result<(), backend::Error> {
        Ok(self.next_change()?)
    }

    fn refresh(&self) -> Result<(), backend::Error> {
        Ok(self.subscribe()?)
    }
}
