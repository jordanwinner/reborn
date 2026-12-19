use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::screen::{Monitor, Placement};

/// The version written in every snapshot; files of another version are not read.
pub const FORMAT_VERSION: u32 = 2;

/// Everything needed to bring a session back: screens, applications and their windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub version: u32,
    /// Seconds since the Unix epoch.
    pub taken_at: u64,
    pub monitors: Vec<Monitor>,
    pub apps: Vec<App>,
}

/// A running application, relaunched only through its installed desktop entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub desktop_id: String,
    pub name: String,
    pub cwd: PathBuf,
    /// The folders its shells were working in, for a terminal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<PathBuf>,
    pub windows: Vec<SavedWindow>,
}

/// A window of an application and where it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWindow {
    /// Kept only for an application that reopens its own windows, to find them again.
    pub title: Option<String>,
    /// The monitor it was on, by name.
    pub monitor: Option<String>,
    pub placement: Placement,
}

/// Why bytes could not be read as a snapshot.
#[derive(Debug)]
pub enum SnapshotError {
    Invalid(serde_json::Error),
    UnsupportedVersion(u32),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "not a valid snapshot: {e}"),
            Self::UnsupportedVersion(v) => write!(
                f,
                "snapshot format {v} is not supported by this reborn (format {FORMAT_VERSION})"
            ),
        }
    }
}

impl std::error::Error for SnapshotError {}

#[derive(Deserialize)]
struct VersionOnly {
    version: u32,
}

impl Snapshot {
    /// The snapshot as pretty-printed JSON.
    ///
    /// # Errors
    ///
    /// Fails only if serialization itself fails, which the format does not allow.
    pub fn to_json(&self) -> Result<Vec<u8>, SnapshotError> {
        serde_json::to_vec_pretty(self).map_err(SnapshotError::Invalid)
    }

    /// Reads a snapshot, refusing other format versions and any field outside the format.
    ///
    /// # Errors
    ///
    /// Fails on broken JSON, unknown fields, or a format version other than [`FORMAT_VERSION`].
    pub fn from_json(bytes: &[u8]) -> Result<Self, SnapshotError> {
        let VersionOnly { version } =
            serde_json::from_slice(bytes).map_err(SnapshotError::Invalid)?;
        if version != FORMAT_VERSION {
            return Err(SnapshotError::UnsupportedVersion(version));
        }
        serde_json::from_slice(bytes).map_err(SnapshotError::Invalid)
    }

    /// The monitor called `name`, as it was when the snapshot was taken.
    #[must_use]
    pub fn monitor(&self, name: &str) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.name == name)
    }
}
