use std::fmt;

use x11rb::connection::Connection;
use x11rb::errors::{ConnectError, ConnectionError, ReplyError};
use x11rb::protocol::ErrorKind;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, GetPropertyReply, Window as XWindow,
};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_DESKTOP,
        UTF8_STRING,
    }
}

const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;

/// Position on the screen (top-left corner, relative to the root window) and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A top-level window as announced by the window manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    pub instance: Option<String>,
    pub class: Option<String>,
    pub title: Option<String>,
    pub pid: Option<u32>,
    /// The workspace, or `None` when the window is on all of them or the manager does not say.
    pub desktop: Option<u32>,
    pub geometry: Geometry,
}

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
        Ok(Self { conn, root, atoms })
    }

    /// The managed windows, in the order of `_NET_CLIENT_LIST`.
    ///
    /// Windows that disappear while being read are skipped.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the server answers with an error other than
    /// a missing window.
    pub fn windows(&self) -> Result<Vec<Window>, Error> {
        let list = self.property(
            self.root,
            self.atoms._NET_CLIENT_LIST,
            AtomEnum::WINDOW.into(),
        )?;
        let ids: Vec<u32> = list.value32().map(Iterator::collect).unwrap_or_default();
        let mut windows = Vec::with_capacity(ids.len());
        for id in ids {
            match self.window(id) {
                Ok(window) => windows.push(window),
                Err(Error::Reply(ReplyError::X11Error(e)))
                    if matches!(e.error_kind, ErrorKind::Window | ErrorKind::Drawable) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(windows)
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
        Ok(Window {
            id,
            instance,
            class,
            title,
            pid: self.cardinal(id, self.atoms._NET_WM_PID)?,
            desktop: self
                .cardinal(id, self.atoms._NET_WM_DESKTOP)?
                .filter(|&d| d != ALL_DESKTOPS),
            geometry: Geometry {
                x: origin.dst_x.into(),
                y: origin.dst_y.into(),
                width: size.width.into(),
                height: size.height.into(),
            },
        })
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
