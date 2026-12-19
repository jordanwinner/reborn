use std::path::Path;

use crate::desktop::{DesktopEntry, Index};
use crate::process;
use crate::reopening;
use crate::screen::{self, Monitor, Placement, Window};
use crate::snapshot::{App, FORMAT_VERSION, SavedWindow, Snapshot};
use crate::terminal;

const ROOT: u32 = 0;
const NEVER_SAVED: [&str; 16] = [
    "keepass",
    "bitwarden",
    "1password",
    "enpass",
    "seahorse",
    "kwalletmanager",
    "qtpass",
    "protonpass",
    "proton-pass",
    "lastpass",
    "secrets",
    "authenticator",
    "otpclient",
    "torbrowser",
    "tor browser",
    "torproject",
];
const PRIVATE_WINDOW_TITLES: [&str; 13] = [
    "private browsing",
    "navigation privée",
    "privater modus",
    "navegación privada",
    "navigazione anonima",
    "navegação privada",
    "privénavigatie",
    "tryb prywatny",
    "приватный просмотр",
    "incognito",
    "inkognito",
    "incógnito",
    "inprivate",
];

/// A snapshot of the windows of `user`, taken at `taken_at` (seconds since the Unix epoch).
///
/// Only what can be relaunched safely is kept: windows whose process belongs to `user`
/// (never root) and has an installed desktop entry. Password managers, authenticators,
/// Tor Browser and private browsing windows are never saved. Command lines are never
/// saved, and window titles only for the applications that need them to find their
/// windows again.
#[must_use]
pub fn capture(
    windows: &[Window],
    monitors: &[Monitor],
    index: &Index,
    proc_root: &Path,
    user: u32,
    taken_at: u64,
) -> Snapshot {
    let mut apps: Vec<(u32, App)> = Vec::new();
    for window in windows {
        let Some(pid) = window.pid else { continue };
        if is_private(window) {
            continue;
        }
        let mut saved = SavedWindow {
            title: window.title.clone(),
            monitor: screen::locate(window.geometry, monitors).map(|m| m.name.clone()),
            placement: Placement {
                geometry: window.geometry,
                desktop: window.desktop,
                maximized: window.maximized,
            },
        };
        if let Some((_, app)) = apps.iter_mut().find(|(known, _)| *known == pid) {
            if !reopening::reopens_its_windows(&app.desktop_id) {
                saved.title = None;
            }
            app.windows.push(saved);
            continue;
        }
        let Ok(running) = process::read(proc_root, pid) else {
            continue;
        };
        if running.uid != user || running.uid == ROOT {
            continue;
        }
        let names: Vec<&str> = [window.class.as_deref(), window.instance.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let Some(entry) = index.find(&names, Some(&running.exe)) else {
            continue;
        };
        if is_never_saved(entry, &names) {
            continue;
        }
        if !reopening::reopens_its_windows(&entry.id) {
            saved.title = None;
        }
        apps.push((
            pid,
            App {
                desktop_id: entry.id.clone(),
                name: entry.name.clone(),
                cwd: running.cwd,
                folders: if terminal::folder_option(&entry.id).is_some() {
                    shell_folders(proc_root, pid, user)
                } else {
                    Vec::new()
                },
                windows: vec![saved],
            },
        ));
    }
    Snapshot {
        version: FORMAT_VERSION,
        taken_at,
        monitors: monitors.to_vec(),
        apps: apps.into_iter().map(|(_, app)| app).collect(),
    }
}

/// The folders the shells of a terminal work in, for shells of `user` only.
fn shell_folders(proc_root: &Path, terminal: u32, user: u32) -> Vec<std::path::PathBuf> {
    process::children(proc_root, terminal)
        .into_iter()
        .filter_map(|pid| process::read(proc_root, pid).ok())
        .filter(|shell| shell.uid == user)
        .map(|shell| shell.cwd)
        .collect()
}

fn is_private(window: &Window) -> bool {
    window.title.as_deref().is_some_and(|title| {
        let title = title.to_lowercase();
        PRIVATE_WINDOW_TITLES
            .iter()
            .any(|marker| title.contains(marker))
    })
}

fn is_never_saved(entry: &DesktopEntry, names: &[&str]) -> bool {
    [entry.id.as_str(), entry.name.as_str()]
        .iter()
        .chain(names)
        .any(|name| {
            let name = name.to_lowercase();
            NEVER_SAVED.iter().any(|never| name.contains(never))
        })
}
