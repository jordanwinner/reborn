use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const PREFIX: &str = "snapshot-";
const TEMP_PREFIX: &str = ".snapshot-";
const TEMP_SUFFIX: &str = ".tmp";

/// Snapshots on disk, written so that a power cut can never leave a broken one behind.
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
    /// Fails if the directory cannot be created or any file cannot be written, flushed or renamed.
    pub fn save(&self, content: &[u8]) -> io::Result<PathBuf> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        let seq = self.sequences()?.last().map_or(0, |last| last + 1);
        let temp = self
            .dir
            .join(format!("{TEMP_PREFIX}{seq:020}{TEMP_SUFFIX}"));
        let target = self.dir.join(format!("{PREFIX}{seq:020}"));

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(&temp, &target)?;
        File::open(&self.dir)?.sync_all()?;

        self.clean(seq)?;
        Ok(target)
    }

    /// The content of the newest complete snapshot, if any.
    ///
    /// # Errors
    ///
    /// Fails if the directory exists but cannot be listed, or the snapshot cannot be read.
    pub fn latest(&self) -> io::Result<Option<Vec<u8>>> {
        match self.sequences()?.last() {
            Some(seq) => fs::read(self.dir.join(format!("{PREFIX}{seq:020}"))).map(Some),
            None => Ok(None),
        }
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
