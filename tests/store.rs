use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::store::Store;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "reborn-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temporary directory should be created");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn snapshot_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("store directory should be readable")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("snapshot-"))
        .collect();
    names.sort();
    names
}

#[test]
fn empty_store_has_no_latest_snapshot() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 3);
    assert_eq!(
        store.latest().expect("reading an empty store"),
        None,
        "nothing saved yet"
    );
}

#[test]
fn latest_returns_the_last_saved_snapshot() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 3);
    store.save(b"first").expect("first save");
    store.save(b"second").expect("second save");
    assert_eq!(
        store.latest().expect("reading the store"),
        Some(b"second".to_vec()),
        "the most recent save wins"
    );
}

#[test]
fn creates_the_directory_when_missing() {
    let dir = TempDir::new();
    let nested = dir.path().join("state").join("reborn");
    let store = Store::new(&nested, 3);
    store.save(b"data").expect("save into a missing directory");
    assert_eq!(
        store.latest().expect("read back"),
        Some(b"data".to_vec()),
        "directory is created on save"
    );
}

#[test]
fn keeps_only_the_configured_number_of_snapshots() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 2);
    for content in [b"a", b"b", b"c", b"d"] {
        store.save(content).expect("save");
    }
    assert_eq!(
        snapshot_files(dir.path()).len(),
        2,
        "older snapshots are rotated out"
    );
    assert_eq!(
        store.latest().expect("read"),
        Some(b"d".to_vec()),
        "rotation never drops the newest"
    );
}

#[test]
fn an_interrupted_write_never_hides_the_previous_snapshot() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 3);
    store.save(b"complete").expect("save");
    fs::write(
        dir.path().join(".snapshot-99999999999999999999.tmp"),
        b"half wri",
    )
    .expect("simulate a write cut by a power loss");
    assert_eq!(
        store.latest().expect("read after a cut"),
        Some(b"complete".to_vec()),
        "a leftover temporary file is ignored"
    );
}

#[test]
fn leftover_temporary_files_are_cleaned_on_next_save() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 3);
    let leftover = dir.path().join(".snapshot-00000000000000000007.tmp");
    fs::write(&leftover, b"half").expect("simulate a cut");
    store.save(b"next").expect("save after a cut");
    assert!(
        !leftover.exists(),
        "the next save removes temporary leftovers"
    );
}

#[test]
fn snapshots_are_private_to_the_user() {
    let dir = TempDir::new();
    let store = Store::new(dir.path(), 3);
    store.save(b"secret-ish").expect("save");
    for name in snapshot_files(dir.path()) {
        let mode = fs::metadata(dir.path().join(&name))
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "{name} must be readable by its owner only"
        );
    }
}

#[test]
fn unrelated_files_are_left_alone() {
    let dir = TempDir::new();
    let other = dir.path().join("notes.txt");
    fs::write(&other, b"mine").expect("user file");
    let store = Store::new(dir.path(), 1);
    store.save(b"x").expect("save");
    store.save(b"y").expect("save");
    assert!(other.exists(), "rotation only touches reborn snapshots");
}
