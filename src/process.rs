use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// What reborn needs to know about a running process to start it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub cwd: PathBuf,
    pub exe: PathBuf,
    pub uid: u32,
}

/// Reads process `pid` from a procfs mounted at `proc_root` (normally `/proc`).
///
/// # Errors
///
/// Fails if the process has exited, belongs to someone whose `/proc` entries cannot be read,
/// or its `status` file has no real user id.
pub fn read(proc_root: &Path, pid: u32) -> io::Result<Process> {
    let dir = proc_root.join(pid.to_string());
    let uid = fs::read_to_string(dir.join("status"))?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().next())
        .and_then(|real| real.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no Uid line in status"))?;
    Ok(Process {
        pid,
        cwd: fs::read_link(dir.join("cwd"))?,
        exe: fs::read_link(dir.join("exe"))?,
        uid,
    })
}

/// The processes started by `parent`, oldest first.
#[must_use]
pub fn children(proc_root: &Path, parent: u32) -> Vec<u32> {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return Vec::new();
    };
    let mut found: Vec<u32> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .filter(|&pid: &u32| {
            fs::read_to_string(proc_root.join(pid.to_string()).join("status")).is_ok_and(|status| {
                status
                    .lines()
                    .filter_map(|line| line.strip_prefix("PPid:"))
                    .any(|value| value.trim().parse() == Ok(parent))
            })
        })
        .collect();
    found.sort_unstable();
    found
}

/// The user running reborn: the owner of its own `/proc/self` directory.
///
/// # Errors
///
/// Fails if `/proc` is not mounted.
pub fn current_user() -> io::Result<u32> {
    Ok(fs::metadata("/proc/self")?.uid())
}

/// Connects to the Unix socket at `path`, if the process serving it runs as `user`: another
/// account that put a socket there cannot pass for the compositor.
///
/// # Errors
///
/// Fails if nothing listens on `path`, or with [`io::ErrorKind::PermissionDenied`] if its
/// server runs as someone else.
pub fn connect_to(path: &Path, user: u32) -> io::Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    let server = rustix::net::sockopt::socket_peercred(&stream)?.uid.as_raw();
    if server != user {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{}: served by user {server}, not {user}", path.display()),
        ));
    }
    Ok(stream)
}

/// [`connect_to`] for the user running reborn.
///
/// # Errors
///
/// As [`connect_to`], or if `/proc` is not mounted.
pub fn connect_to_own(path: &Path) -> io::Result<UnixStream> {
    connect_to(path, current_user()?)
}
