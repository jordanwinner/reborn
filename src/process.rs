use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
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
