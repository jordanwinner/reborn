use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const PREFIX: &str = "snapshot-";
const TEMP_PREFIX: &str = ".snapshot-";
const TEMP_SUFFIX: &str = ".tmp";
const WRITABLE_BY_OTHERS: u32 = 0o022;
/// Far above any real snapshot: hundreds of windows take a few hundred KiB.
const MAX_SNAPSHOT: u64 = 16 << 20;
/// Far above any of the small state files: the session marker, the journal, the quarantine.
pub(crate) const MAX_STATE_FILE: u64 = 64 << 10;

/// Snapshots on disk, written so that a power cut can never leave a broken one behind.
///
/// The directory and every snapshot must be the user's own, not writable by anyone else
/// and not symbolic links; otherwise reading and writing are refused with
/// [`io::ErrorKind::PermissionDenied`], so another account can never plant a session.
pub struct Store {
    dir: PathBuf,
    keep: usize,
}

impl Store {
    /// A store in `dir` that keeps the `keep` most recent snapshots (at least one).
    #[must_use]
    pub fn new(dir: &Path, keep: usize) -> Self {
        Self {
            dir: dir.to_path_buf(),
            keep: keep.max(1),
        }
    }

    /// Writes `content` as the newest snapshot, then removes leftovers and old snapshots.
    ///
    /// The data goes to a private temporary file, is flushed to disk, and only then
    /// renamed into place; the directory is flushed too, so the rename survives a cut.
    ///
    /// # Errors
    ///
    /// Fails if the directory is not private to the user, cannot be created, or any file
    /// cannot be written, flushed or renamed.
    pub fn save(&self, content: &[u8]) -> io::Result<PathBuf> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        ensure_private(&self.dir, true)?;
        let seq = self.sequences()?.last().map_or(0, |last| last + 1);
        let target = self.dir.join(format!("{PREFIX}{seq:020}"));
        write_atomically(&target, content)?;
        self.clean(seq)?;
        Ok(target)
    }

    /// The content of the newest complete snapshot, if any.
    ///
    /// # Errors
    ///
    /// Fails if the directory or the snapshot is not private to the user, or cannot be read.
    pub fn latest(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::symlink_metadata(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            Ok(_) => ensure_private(&self.dir, true)?,
        }
        let Some(seq) = self.sequences()?.last().copied() else {
            return Ok(None);
        };
        read_private(&self.dir.join(format!("{PREFIX}{seq:020}")), MAX_SNAPSHOT).map(Some)
    }

    /// Removes every snapshot and leftover temporary file, and returns how many snapshots
    /// there were. Other files are left alone.
    ///
    /// # Errors
    ///
    /// Fails if the directory is not private to the user or a file cannot be removed.
    pub fn clear(&self) -> io::Result<usize> {
        if fs::symlink_metadata(&self.dir).is_err() {
            return Ok(0);
        }
        ensure_private(&self.dir, true)?;
        let mut count = 0;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let snapshot = name
                .strip_prefix(PREFIX)
                .is_some_and(|digits| digits.parse::<u64>().is_ok());
            let temporary = name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX);
            if snapshot || temporary {
                fs::remove_file(entry.path())?;
                count += usize::from(snapshot);
            }
        }
        Ok(count)
    }

    fn sequences(&self) -> io::Result<Vec<u64>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut seqs = Vec::new();
        for entry in entries {
            if let Some(seq) = entry?
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(PREFIX))
                .and_then(|digits| digits.parse().ok())
            {
                seqs.push(seq);
            }
        }
        seqs.sort_unstable();
        Ok(seqs)
    }

    fn clean(&self, newest: u64) -> io::Result<()> {
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let stale = if name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX) {
                true
            } else if let Some(seq) = name
                .strip_prefix(PREFIX)
                .and_then(|d| d.parse::<u64>().ok())
            {
                newest - seq >= self.keep as u64
            } else {
                false
            };
            if stale {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

/// Fails unless `path` is a directory, or a file, that is no link, belongs to the user and
/// cannot be changed by others.
pub(crate) fn ensure_private(path: &Path, directory: bool) -> io::Result<()> {
    check_private(path, &fs::symlink_metadata(path)?, directory)
}

/// Reads the file at `path` if it is private to the user, as [`ensure_private`] says, and
/// no longer than `limit` bytes. A link is never followed. Any of these is refused with
/// [`io::ErrorKind::PermissionDenied`].
pub(crate) fn read_private(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let opened = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    );
    let file = File::from(match opened {
        Err(rustix::io::Errno::LOOP) => return Err(refused(path, "is a link")),
        other => other?,
    });
    check_private(path, &file.metadata()?, false)?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(refused(path, "is longer than reborn ever writes"));
    }
    Ok(bytes)
}

fn refused(path: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{}: {why}", path.display()),
    )
}

fn check_private(path: &Path, meta: &fs::Metadata, directory: bool) -> io::Result<()> {
    let expected_kind = if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    };
    let problem = if !expected_kind {
        Some("is a link or not the expected kind of file")
    } else if meta.uid() != crate::process::current_user()? {
        Some("belongs to another user")
    } else if meta.mode() & WRITABLE_BY_OTHERS != 0 {
        Some("can be changed by other users")
    } else {
        None
    };
    problem.map_or(Ok(()), |why| Err(refused(path, why)))
}

/// Writes `content` to `path` so that a power cut leaves either the old file or the new one.
///
/// The data goes to a private temporary file next to `path` (`.name.tmp`), is flushed,
/// renamed into place, and the directory is flushed so the rename survives too.
pub(crate) fn write_atomically(path: &Path, content: &[u8]) -> io::Result<()> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: not a file path", path.display()),
        ));
    };
    let temp = dir.join(format!(".{}{TEMP_SUFFIX}", name.to_string_lossy()));
    match fs::remove_file(&temp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    file.write_all(content)?;
    file.sync_all()?;
    fs::rename(&temp, path)?;
    File::open(dir)?.sync_all()
}
