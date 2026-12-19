use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store::{MAX_STATE_FILE, read_private, write_atomically};

const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";

/// How the previous session ended, as told by the marker left on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Previous {
    /// No marker, or one that cannot be read: nothing is restored.
    Unknown,
    /// The session ended properly, for instance at a voluntary shutdown.
    Clean,
    /// reborn started again during the same boot: the session is still open.
    StillRunning,
    /// The machine went down while the session was running: crash, power cut, forced shutdown.
    Interrupted { started_at: u64, alive_at: u64 },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    running: bool,
    boot_id: String,
    started_at: u64,
    alive_at: u64,
}

/// The session marker: set when a session starts, cleared when it ends properly.
pub struct Session {
    path: PathBuf,
}

impl Session {
    #[must_use]
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    /// Starts a session during boot `boot_id` at `now` (seconds since the Unix epoch) and
    /// tells how the previous one ended.
    ///
    /// The directory of the marker is created, private to the user, on the first session.
    ///
    /// # Errors
    ///
    /// Fails if the directory or the marker cannot be written.
    pub fn begin(&self, boot_id: &str, now: u64) -> io::Result<Previous> {
        if let Some(dir) = self.path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        let previous = self.previous(boot_id);
        self.write(&Marker {
            running: true,
            boot_id: boot_id.to_string(),
            started_at: now,
            alive_at: now,
        })?;
        Ok(previous)
    }

    /// How the session of the marker stands as seen from boot `boot_id`, without changing it.
    #[must_use]
    pub fn previous(&self, boot_id: &str) -> Previous {
        match self.read() {
            None => Previous::Unknown,
            Some(marker) if !marker.running => Previous::Clean,
            Some(marker) if marker.boot_id == boot_id => Previous::StillRunning,
            Some(marker) => Previous::Interrupted {
                started_at: marker.started_at,
                alive_at: marker.alive_at,
            },
        }
    }

    /// Records that the session was still alive at `now`.
    ///
    /// # Errors
    ///
    /// Fails if no session was begun or the marker cannot be written.
    pub fn alive(&self, now: u64) -> io::Result<()> {
        let mut marker = self.current()?;
        marker.alive_at = now;
        self.write(&marker)
    }

    /// Marks the session as ended properly.
    ///
    /// # Errors
    ///
    /// Fails if no session was begun or the marker cannot be written.
    pub fn end(&self) -> io::Result<()> {
        let mut marker = self.current()?;
        marker.running = false;
        self.write(&marker)
    }

    fn current(&self) -> io::Result<Marker> {
        self.read().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{}: no session was begun", self.path.display()),
            )
        })
    }

    fn read(&self) -> Option<Marker> {
        serde_json::from_slice(&read_private(&self.path, MAX_STATE_FILE).ok()?).ok()
    }

    fn write(&self, marker: &Marker) -> io::Result<()> {
        write_atomically(&self.path, &serde_json::to_vec(marker)?)
    }
}

/// The identifier the kernel gives to the current boot.
///
/// # Errors
///
/// Fails if `/proc` is not mounted.
pub fn boot_id() -> io::Result<String> {
    Ok(fs::read_to_string(BOOT_ID)?.trim().to_string())
}
