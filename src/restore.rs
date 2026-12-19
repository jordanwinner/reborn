use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::desktop::Index;
use crate::reopening;
use crate::screen::{self, Monitor, Placement, Window};
use crate::session::Previous;
use crate::snapshot::Snapshot;
use crate::store::{MAX_STATE_FILE, read_private, write_atomically};
use crate::terminal;

/// A machine going down this soon after a restore started is blamed on the restore.
const GRACE_SECONDS: u64 = 120;
const LOW_PRIORITY: i32 = 10;

/// An application to start again and the places of its windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub desktop_id: String,
    pub name: String,
    pub command: Vec<String>,
    /// The saved working directory, if it still exists.
    pub cwd: Option<PathBuf>,
    /// The saved title of each window, in the order of `windows`.
    pub titles: Vec<Option<String>>,
    pub windows: Vec<Placement>,
}

/// An application of the snapshot that is not started again, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skipped {
    NotInstalled(String),
    Quarantined(String),
}

/// What a restore will do.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub launches: Vec<Launch>,
    pub skipped: Vec<Skipped>,
}

/// Workspaces reborn asks for at most: a window saved on a later one, which only a damaged
/// or forged snapshot can hold, keeps the workspace the compositor gives it.
pub const MAX_DESKTOPS: u32 = 36;

/// Plans the restore of `snapshot` on today's `monitors`.
///
/// Applications are started only through the `Exec` of their installed desktop entry,
/// never with the saved arguments. Quarantined and uninstalled applications are skipped.
#[must_use]
pub fn plan(
    snapshot: &Snapshot,
    index: &Index,
    monitors: &[Monitor],
    quarantined: &[String],
) -> Plan {
    let mut plan = Plan::default();
    for app in &snapshot.apps {
        if quarantined.contains(&app.desktop_id) {
            plan.skipped
                .push(Skipped::Quarantined(app.desktop_id.clone()));
            continue;
        }
        let command = index
            .get(&app.desktop_id)
            .map(crate::desktop::DesktopEntry::command)
            .unwrap_or_default();
        if command.is_empty() {
            plan.skipped
                .push(Skipped::NotInstalled(app.desktop_id.clone()));
            continue;
        }
        let titles: Vec<Option<String>> = app.windows.iter().map(|w| w.title.clone()).collect();
        let windows: Vec<Placement> = app
            .windows
            .iter()
            .map(|w| Placement {
                geometry: screen::relocate(
                    w.placement.geometry,
                    w.monitor.as_deref().and_then(|name| snapshot.monitor(name)),
                    monitors,
                ),
                desktop: w
                    .placement
                    .desktop
                    .filter(|&desktop| desktop < MAX_DESKTOPS),
                ..w.placement
            })
            .collect();
        let launch = |command: Vec<String>, titles: Vec<Option<String>>, windows| Launch {
            desktop_id: app.desktop_id.clone(),
            name: app.name.clone(),
            command,
            cwd: app.cwd.is_dir().then(|| app.cwd.clone()),
            titles,
            windows,
        };
        match terminal::folder_option(&app.desktop_id) {
            Some(_) if windows.is_empty() => plan.launches.push(launch(command, titles, windows)),
            Some(option) => {
                for (number, (title, window)) in titles.into_iter().zip(windows).enumerate() {
                    let mut command = command.clone();
                    let folder = app.folders.get(number).filter(|folder| folder.is_dir());
                    command.extend(folder.map(|f| format!("{option}={}", f.display())));
                    plan.launches
                        .push(launch(command, vec![title], vec![window]));
                }
            }
            None => plan.launches.push(launch(command, titles, windows)),
        }
    }
    plan
}

/// The applications started by the restore of a session, in order, written before each start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub session_started_at: u64,
    pub launched: Vec<String>,
}

impl Journal {
    /// The journal at `path`, if there is a readable one.
    #[must_use]
    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_slice(&read_private(path, MAX_STATE_FILE).ok()?).ok()
    }

    /// Writes the journal so that it survives a power cut.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be written.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        write_atomically(path, &serde_json::to_vec(self)?)
    }
}

/// The application to blame when the machine went down soon after a restore: the last one
/// that restore started.
#[must_use]
pub fn suspect(previous: Previous, journal: Option<&Journal>) -> Option<&str> {
    let Previous::Interrupted {
        started_at,
        alive_at,
    } = previous
    else {
        return None;
    };
    let journal = journal.filter(|j| j.session_started_at == started_at)?;
    if alive_at.saturating_sub(started_at) > GRACE_SECONDS {
        return None;
    }
    journal.launched.last().map(String::as_str)
}

/// The desktop ids that are not restored any more.
#[must_use]
pub fn load_quarantine(path: &Path) -> Vec<String> {
    read_private(path, MAX_STATE_FILE)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Stops restoring `desktop_id`.
///
/// # Errors
///
/// Fails if the quarantine list cannot be written.
pub fn quarantine(path: &Path, desktop_id: &str) -> io::Result<()> {
    let mut list = load_quarantine(path);
    if !list.iter().any(|id| id == desktop_id) {
        list.push(desktop_id.to_string());
    }
    write_atomically(path, &serde_json::to_vec(&list)?)
}

/// Gives the windows that appear after a restore the places saved for their application.
pub struct Assigner {
    pending: Vec<Pending>,
    seen: HashSet<u64>,
}

/// The saved windows of one launch still waiting for a window.
#[derive(Debug)]
struct Pending {
    desktop_id: String,
    /// Whether the application reopens its own windows, which are then known by title only.
    reopening: bool,
    places: VecDeque<(Option<String>, Placement)>,
}

impl Pending {
    fn of(launch: &Launch) -> Self {
        let reopening = reopening::reopens_its_windows(&launch.desktop_id);
        let titles = launch.titles.iter().cloned().chain(std::iter::repeat(None));
        Self {
            desktop_id: launch.desktop_id.clone(),
            reopening,
            places: titles
                .zip(launch.windows.iter().copied())
                .filter(|(title, _)| !reopening || title.is_some())
                .collect(),
        }
    }

    /// The place for `window`: the next one, or for an application that reopens its own
    /// windows, the one with its title.
    fn take(&mut self, window: &Window) -> Option<Placement> {
        let number = if self.reopening {
            self.places
                .iter()
                .position(|(title, _)| title.is_some() && *title == window.title)?
        } else {
            0
        };
        self.places.remove(number).map(|(_, place)| place)
    }
}

impl Assigner {
    /// Starts waiting for the windows of `launches`; windows in `existing` are left alone.
    #[must_use]
    pub fn new(launches: &[Launch], existing: &HashSet<u64>) -> Self {
        Self {
            pending: launches.iter().map(Pending::of).collect(),
            seen: existing.clone(),
        }
    }

    /// The places to give to the windows of `windows` seen for the first time.
    pub fn assign(&mut self, windows: &[Window], index: &Index) -> Vec<(u64, Placement)> {
        let mut placements = Vec::new();
        for window in windows {
            if self.seen.contains(&window.id) {
                continue;
            }
            let names: Vec<&str> = [window.class.as_deref(), window.instance.as_deref()]
                .into_iter()
                .flatten()
                .collect();
            let Some(entry) = index.find(&names, None) else {
                self.seen.insert(window.id);
                continue;
            };
            let mut pending = self.pending.iter_mut().filter(|p| p.desktop_id == entry.id);
            let place = pending.find_map(|p| p.take(window));
            let reopening = reopening::reopens_its_windows(&entry.id);
            if place.is_some() || !reopening {
                self.seen.insert(window.id);
            }
            let in_place = |place: &Placement| {
                window.geometry == place.geometry
                    && window.desktop == place.desktop
                    && window.maximized == place.maximized
            };
            if let Some(place) = place.filter(|place| !in_place(place)) {
                placements.push((window.id, place));
            }
        }
        placements
    }

    /// Whether every saved window has been placed.
    #[must_use]
    pub fn done(&self) -> bool {
        self.pending.iter().all(|p| p.places.is_empty())
    }
}

/// Starts the application of `launch` in the background, detached from reborn's output.
///
/// # Errors
///
/// Fails if the command is empty or the program cannot be started.
pub fn launch(launch: &Launch) -> io::Result<()> {
    let Some((program, args)) = launch.command.split_first() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: empty command", launch.desktop_id),
        ));
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = &launch.cwd {
        command.current_dir(dir);
    }
    let mut child = command.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Lowers the priority of the calling thread, and so of every application it starts, so that
/// a restore never slows down the start of the session.
///
/// # Errors
///
/// Fails if the kernel refuses, which it does not for lowering one's own priority.
pub fn lower_priority() -> io::Result<()> {
    if rustix::process::getpriority_process(None)? < LOW_PRIORITY {
        rustix::process::setpriority_process(None, LOW_PRIORITY)?;
    }
    Ok(())
}
