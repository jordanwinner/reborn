//! The REBORN banner: shown once to a person who types reborn in a terminal, and by the
//! packages when they install it.

use std::fs;
use std::io::{self, IsTerminal};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

const LETTERS: [&str; 6] = [
    "██████╗ ███████╗██████╗  ██████╗ ██████╗ ███╗   ██╗",
    "██╔══██╗██╔════╝██╔══██╗██╔═══██╗██╔══██╗████╗  ██║",
    "██████╔╝█████╗  ██████╔╝██║   ██║██████╔╝██╔██╗ ██║",
    "██╔══██╗██╔══╝  ██╔══██╗██║   ██║██╔══██╗██║╚██╗██║",
    "██║  ██║███████╗██████╔╝╚██████╔╝██║  ██║██║ ╚████║",
    "╚═╝  ╚═╝╚══════╝╚═════╝  ╚═════╝ ╚═╝  ╚═╝╚═╝  ╚═══╝",
];

/// One color of the 256-color palette per line, from dawn red to daylight yellow.
const DAWN: [u8; 6] = [196, 202, 208, 214, 220, 226];

const TAGLINE: &str = "Your session comes back after any crash, power cut or forced shutdown.";
const NEXT: &str = "It starts with your session. See what it saved: reborn status, reborn list.";

/// The banner, in color or not.
#[must_use]
pub fn render(color: bool) -> String {
    let letters: String = LETTERS
        .iter()
        .zip(DAWN)
        .map(|(line, shade)| {
            if color {
                format!("\u{1b}[38;5;{shade}m{line}\u{1b}[0m\n")
            } else {
                format!("{line}\n")
            }
        })
        .collect();
    format!("\n{letters}\n{TAGLINE}\n{NEXT}\n\n")
}

/// Whether the standard output is a terminal that takes colors: not when `NO_COLOR` is set,
/// see <https://no-color.org>, nor on a dumb terminal.
#[must_use]
pub fn wants_color() -> bool {
    let set = |key: &str| std::env::var_os(key).is_some_and(|v| !v.is_empty());
    io::stdout().is_terminal()
        && !set("NO_COLOR")
        && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
}

/// Shows the banner if the standard output is a terminal and it was never shown to this
/// user, as told by the file at `seen`, created then.
pub fn welcome(seen: &Path) {
    if !io::stdout().is_terminal() {
        return;
    }
    if let Some(dir) = seen.parent() {
        if fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .is_err()
        {
            return;
        }
    }
    let first_time = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(seen)
        .is_ok();
    if first_time {
        print!("{}", render(wants_color()));
    }
}
