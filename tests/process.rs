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

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn reads_command_directory_executable_and_owner() {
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
            args: strings(&["kitty", "--title", "work"]),
            cwd: PathBuf::from("/home/ash/projects"),
            exe: PathBuf::from("/usr/bin/kitty"),
            uid: 1000,
        },
        "every field comes from /proc/<pid>"
    );
}

#[test]
fn arguments_with_spaces_are_kept_whole() {
    let proc = FakeProc::new();
    proc.add(
        7,
        &["code", "/home/ash/My Project"],
        "/home/ash",
        "/usr/bin/code",
        1000,
    );
    let p = process::read(proc.root(), 7).expect("readable");
    assert_eq!(
        p.args,
        strings(&["code", "/home/ash/My Project"]),
        "NUL separates arguments, not spaces"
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
fn secrets_in_flags_are_masked() {
    let redacted = process::redact(&strings(&[
        "app",
        "--password=hunter2",
        "--api-key",
        "abc123",
        "--token=t0k",
        "--client-secret",
        "s3cr3t",
        "--auth=Bearer x",
    ]));
    assert_eq!(
        redacted,
        strings(&[
            "app",
            "--password=***",
            "--api-key",
            "***",
            "--token=***",
            "--client-secret",
            "***",
            "--auth=***",
        ]),
        "values of secret-looking flags are replaced"
    );
}

#[test]
fn credentials_in_urls_are_masked() {
    let redacted = process::redact(&strings(&[
        "git",
        "clone",
        "https://ash:pa55@example.com/repo.git",
    ]));
    assert_eq!(
        redacted,
        strings(&["git", "clone", "https://ash:***@example.com/repo.git"]),
        "the password part of a URL is replaced"
    );
}

#[test]
fn environment_style_secrets_are_masked() {
    let redacted = process::redact(&strings(&["env", "GITHUB_TOKEN=ghp_x", "LANG=fr_FR.UTF-8"]));
    assert_eq!(
        redacted,
        strings(&["env", "GITHUB_TOKEN=***", "LANG=fr_FR.UTF-8"]),
        "only secret-looking variables are masked"
    );
}

#[test]
fn ordinary_arguments_are_untouched() {
    let args = strings(&[
        "firefox",
        "--new-window",
        "https://example.com",
        "--keyboard-layout",
        "fr",
        "--port",
        "8080",
    ]);
    assert_eq!(
        process::redact(&args),
        args,
        "nothing secret, nothing changed"
    );
}

#[test]
fn a_secret_flag_followed_by_another_flag_masks_nothing_else() {
    let redacted = process::redact(&strings(&["app", "--password", "--verbose"]));
    assert_eq!(
        redacted,
        strings(&["app", "--password", "--verbose"]),
        "a flag is never mistaken for a value"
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
    assert!(
        !me.args.is_empty(),
        "a running process has at least its program name"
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
