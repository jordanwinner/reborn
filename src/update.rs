//! Updates of reborn, through the package manager that installed it. reborn never touches
//! the network: it reads what APT or DNF already knows, and they do the update.

use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::store::write_atomically;

/// The line that `reborn update --on` puts at the top of the shell file. At the top, so
/// that it still has the terminal when a prompt theme takes it over further down.
const LINE: &str = "case $- in *i*) command -v reborn >/dev/null && reborn update --once;; esac \
                    # added by reborn update --on";

#[derive(Clone, Copy)]
enum Manager {
    Apt,
    Dnf,
}

/// The reborn a package manager installed, and the newer one it knows, if any.
pub struct Package {
    manager: Manager,
    installed: String,
    newer: Option<String>,
}

impl Package {
    /// Asks APT, then DNF, for the reborn they installed, without the network.
    #[must_use]
    pub fn find() -> Option<Self> {
        apt().or_else(dnf)
    }

    /// Tells about a newer version, and installs it if the person at the terminal agrees.
    /// Returns whether there is a newer version.
    ///
    /// # Errors
    ///
    /// Fails if the terminal cannot be used, or if the package manager fails.
    pub fn offer(&self) -> io::Result<bool> {
        let Some(newer) = &self.newer else {
            return Ok(false);
        };
        print!("reborn {newer} is available, you have {}.", self.installed);
        if !in_terminal() {
            println!(" Run `reborn update` in a terminal to install it.");
            return Ok(true);
        }
        print!(" Update now? [Y/n] ");
        io::stdout().flush()?;
        let mut answer = String::new();
        let typed = io::stdin().read_line(&mut answer)?;
        let yes = matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "" | "y" | "yes"
        );
        if typed == 0 || !yes {
            println!("Not now. To update later: reborn update");
            return Ok(true);
        }
        self.manager.update()?;
        println!("reborn is updated. The new version takes over at your next login.");
        Ok(true)
    }
}

impl Manager {
    fn update(self) -> io::Result<()> {
        let done = match self {
            Self::Apt => {
                sudo(&["apt-get", "update"])?;
                sudo(&["apt-get", "install", "--only-upgrade", "reborn"])?
            }
            Self::Dnf => sudo(&["dnf", "upgrade", "--refresh", "-y", "reborn"])?,
        };
        if done {
            Ok(())
        } else {
            Err(io::Error::other("the update failed"))
        }
    }
}

/// Whether a person can read the question and answer it.
#[must_use]
pub fn in_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

fn sudo(command: &[&str]) -> io::Result<bool> {
    Command::new("sudo")
        .args(command)
        .status()
        .map(|status| status.success())
        .map_err(|e| io::Error::new(e.kind(), format!("sudo: {e}")))
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn apt() -> Option<Package> {
    let policy = output("apt-cache", &["policy", "reborn"])?;
    let version = |key: &str| {
        policy
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .map(|version| version.trim().to_owned())
            .filter(|version| version != "(none)")
    };
    let installed = version("Installed:")?;
    let newer = version("Candidate:").filter(|candidate| *candidate != installed);
    Some(Package {
        manager: Manager::Apt,
        installed,
        newer,
    })
}

fn dnf() -> Option<Package> {
    let installed = output("rpm", &["-q", "--qf", "%{VERSION}-%{RELEASE}", "reborn"])?;
    let newer = output(
        "dnf",
        &[
            "-C",
            "-q",
            "repoquery",
            "--upgrades",
            "--latest-limit=1",
            "--qf",
            "%{version}-%{release}\n",
            "reborn",
        ],
    )
    .filter(|version| !version.is_empty());
    Some(Package {
        manager: Manager::Dnf,
        installed,
        newer,
    })
}

/// The file that the shell of the user reads when a terminal opens.
///
/// # Errors
///
/// Fails for a shell other than bash and zsh, with what to do by hand.
pub fn shell_file(shell: &str, home: &Path, zdotdir: Option<&Path>) -> Result<PathBuf, String> {
    match Path::new(shell).file_name().and_then(|name| name.to_str()) {
        Some("bash") => Ok(home.join(".bashrc")),
        Some("zsh") => Ok(zdotdir.unwrap_or(home).join(".zshrc")),
        _ => Err(
            "only bash and zsh are set up automatically; for another shell, run \
             `reborn update --once` from the file it reads when a terminal opens"
                .into(),
        ),
    }
}

/// Makes each new terminal run `reborn update --once`, or no longer, and leaves the rest of
/// the shell file as it is.
///
/// # Errors
///
/// Fails if the shell file cannot be read or written.
pub fn ask_at_start(file: &Path, on: bool) -> io::Result<()> {
    let (file, before) = match fs::canonicalize(file) {
        Ok(real) => {
            let content = fs::read(&real)?;
            (real, content)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound && !file.is_symlink() => {
            (file.to_path_buf(), Vec::new())
        }
        Err(e) => return Err(e),
    };
    let others: Vec<&[u8]> = before
        .split_inclusive(|byte| *byte == b'\n')
        .filter(|line| line.trim_ascii_end() != LINE.as_bytes())
        .collect();
    let mut after = others.concat();
    if on {
        after = [LINE.as_bytes(), b"\n", &after].concat();
    }
    if after == before {
        return Ok(());
    }
    let permissions = fs::metadata(&file).map(|meta| meta.permissions());
    write_atomically(&file, &after)?;
    match permissions {
        Ok(permissions) => fs::set_permissions(&file, permissions),
        Err(_) => Ok(()),
    }
}
