use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::process::{self, Process};

struct FakeProc(PathBuf);

impl FakeProc {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-proc-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("fake /proc root");
        Self(root)
    }

    fn add(&self, pid: u32, args: &[&str], cwd: &str, exe: &str, uid: u32) {
        let dir = self.0.join(pid.to_string());
        fs::create_dir_all(&dir).expect("pid directory");
        let mut cmdline = args.join("\0");
        cmdline.push('\0');
        fs::write(dir.join("cmdline"), cmdline).expect("cmdline");
        symlink(cwd, dir.join("cwd")).expect("cwd link");
        symlink(exe, dir.join("exe")).expect("exe link");
        fs::write(
            dir.join("status"),
            format!("Name:\tapp\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\nGid:\t100\t100\t100\t100\n"),
        )
        .expect("status");
    }

    fn root(&self) -> &Path {
        &self.0
    }
}

impl Drop for FakeProc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reads_directory_executable_and_owner() {
    let proc = FakeProc::new();
    proc.add(
        4242,
        &["kitty", "--title", "work"],
        "/home/ash/projects",
        "/usr/bin/kitty",
        1000,
    );
    let p = process::read(proc.root(), 4242).expect("process should be readable");
    assert_eq!(
        p,
        Process {
            pid: 4242,
            cwd: PathBuf::from("/home/ash/projects"),
            exe: PathBuf::from("/usr/bin/kitty"),
            uid: 1000,
        },
        "every field comes from /proc/<pid>"
    );
}

#[test]
fn a_vanished_process_is_an_error() {
    let proc = FakeProc::new();
    assert!(
        process::read(proc.root(), 999).is_err(),
        "a process that exited cannot be read"
    );
}

#[test]
fn reads_the_current_process_from_the_real_proc() {
    let me =
        process::read(Path::new("/proc"), std::process::id()).expect("our own process is readable");
    assert_eq!(
        me.exe,
        std::env::current_exe().expect("current exe"),
        "exe matches the running binary"
    );
    assert_eq!(
        me.cwd,
        std::env::current_dir().expect("current dir"),
        "cwd matches the working directory"
    );
}

#[test]
fn the_current_user_owns_the_files_it_creates() {
    use std::os::unix::fs::MetadataExt;
    let proc = FakeProc::new();
    let file = proc.root().join("mine");
    fs::write(&file, b"x").expect("file");
    assert_eq!(
        process::current_user().expect("readable"),
        fs::metadata(&file).expect("metadata").uid(),
        "the user running reborn, never the owner of /proc"
    );
}

#[test]
fn a_socket_is_used_only_when_its_server_runs_as_the_user() {
    let proc = FakeProc::new();
    let path = proc.root().join("compositor.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&path).expect("listening");
    let me = process::current_user().expect("readable");
    assert!(
        process::connect_to(&path, me).is_ok(),
        "a server of the user is reached"
    );
    let error = process::connect_to(&path, me + 1).expect_err("another user's server");
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::PermissionDenied,
        "nobody else can pass for the compositor: {error}"
    );
}
