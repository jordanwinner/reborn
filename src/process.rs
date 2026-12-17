use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const MASK: &str = "***";
const SECRET_WORDS: [&str; 8] = [
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "credential",
    "auth",
    "key",
];
const SECRET_FLAG_WORDS: [&str; 2] = ["pass", "pwd"];

/// What reborn needs to know about a running process to start it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub args: Vec<String>,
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
    let args = fs::read(dir.join("cmdline"))?
        .split(|&b| b == 0)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect();
    let uid = fs::read_to_string(dir.join("status"))?
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().next())
        .and_then(|real| real.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no Uid line in status"))?;
    Ok(Process {
        pid,
        args,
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

/// Returns `args` with every value that looks like a secret replaced by `***`.
#[must_use]
pub fn redact(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut mask_next = false;
    for arg in args {
        if mask_next && !arg.starts_with('-') {
            out.push(MASK.to_string());
            mask_next = false;
            continue;
        }
        mask_next = false;
        if let Some(flag) = arg.strip_prefix("--") {
            match flag.split_once('=') {
                Some((name, _)) if is_secret_name(name, true) => {
                    out.push(format!("--{name}={MASK}"));
                }
                Some(_) => out.push(arg.clone()),
                None => {
                    mask_next = is_secret_name(flag, true);
                    out.push(arg.clone());
                }
            }
        } else if let Some((name, _)) = arg.split_once('=').filter(|(name, _)| is_env_name(name)) {
            if is_secret_name(name, false) {
                out.push(format!("{name}={MASK}"));
            } else {
                out.push(arg.clone());
            }
        } else {
            out.push(mask_url_password(arg));
        }
    }
    out
}

fn is_secret_name(name: &str, is_flag: bool) -> bool {
    name.to_ascii_lowercase()
        .split(['-', '_', '.'])
        .any(|word| {
            SECRET_WORDS.contains(&word)
                || (is_flag && SECRET_FLAG_WORDS.contains(&word))
                || word.ends_with("password")
                || word.ends_with("token")
                || word.ends_with("secret")
        })
}

fn is_env_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn mask_url_password(arg: &str) -> String {
    let Some((scheme, rest)) = arg.split_once("://") else {
        return arg.to_string();
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let Some(at) = rest[..authority_end].rfind('@') else {
        return arg.to_string();
    };
    match rest[..at].split_once(':') {
        Some((user, _)) => format!("{scheme}://{user}:{MASK}{}", &rest[at..]),
        None => arg.to_string(),
    }
}
