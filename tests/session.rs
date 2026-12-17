use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::session::{self, Previous, Session};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "reborn-session-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temporary directory");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("private");
        Self(path)
    }

    fn marker(&self) -> PathBuf {
        self.0.join("session.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn nothing_is_known_the_first_time() {
    let tmp = TempDir::new();
    let session = Session::new(&tmp.marker());
    assert_eq!(
        session.begin("boot-a", 100).expect("begin"),
        Previous::Unknown,
        "no marker yet"
    );
    let mode = fs::metadata(tmp.marker())
        .expect("marker written")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "the marker is private");
}

#[test]
fn a_session_ended_properly_is_clean() {
    let tmp = TempDir::new();
    let session = Session::new(&tmp.marker());
    session.begin("boot-a", 100).expect("begin");
    session.end().expect("end");
    assert_eq!(
        session.begin("boot-b", 500).expect("begin"),
        Previous::Clean,
        "a voluntary shutdown is not restored"
    );
}

#[test]
fn a_machine_that_went_down_while_running_was_interrupted() {
    let tmp = TempDir::new();
    let session = Session::new(&tmp.marker());
    session.begin("boot-a", 100).expect("begin");
    session.alive(160).expect("alive");
    assert_eq!(
        session.begin("boot-b", 500).expect("begin"),
        Previous::Interrupted {
            started_at: 100,
            alive_at: 160
        },
        "crash, power cut or forced shutdown: the session must come back"
    );
}

#[test]
fn reborn_restarting_during_the_same_boot_is_not_an_interruption() {
    let tmp = TempDir::new();
    let session = Session::new(&tmp.marker());
    session.begin("boot-a", 100).expect("begin");
    assert_eq!(
        session.begin("boot-a", 130).expect("begin"),
        Previous::StillRunning,
        "the session is still open, restoring would open everything twice"
    );
}

#[test]
fn an_unreadable_marker_restores_nothing() {
    let tmp = TempDir::new();
    fs::write(tmp.marker(), b"{ broken").expect("corrupt marker");
    let session = Session::new(&tmp.marker());
    assert_eq!(
        session.begin("boot-a", 100).expect("begin"),
        Previous::Unknown,
        "when in doubt, do nothing"
    );
    session.end().expect("end");
    assert_eq!(
        session.begin("boot-b", 200).expect("begin"),
        Previous::Clean,
        "and the marker is sound again"
    );
}

#[test]
fn the_boot_id_comes_from_the_kernel() {
    let id = session::boot_id().expect("readable boot id");
    assert_eq!(id.len(), 36, "a UUID: {id}");
    assert_eq!(
        session::boot_id().expect("again"),
        id,
        "the same for the whole boot"
    );
}

#[test]
fn the_first_session_creates_a_private_state_directory() {
    let tmp = TempDir::new();
    let dir = tmp.0.join("state").join("reborn");
    let session = Session::new(&dir.join("session.json"));
    assert_eq!(
        session
            .begin("boot-a", 100)
            .expect("begin on a fresh install"),
        Previous::Unknown,
        "nothing known yet"
    );
    let mode = fs::metadata(&dir)
        .expect("directory created")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o700,
        "only the user can see the state of the session"
    );
}
