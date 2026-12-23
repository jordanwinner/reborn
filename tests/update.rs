use std::fs::{self, Permissions};
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const QUESTION: &str = "reborn 0.2.0-1 is available, you have 0.1.1-1. Update now? [Y/n]";

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-update-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in ["home", "bin"] {
            fs::create_dir_all(root.join(dir)).expect("fake home");
        }
        let home = Self(root);
        home.program("apt-cache", "exit 0");
        home.program("rpm", "exit 1");
        home.program("dnf", "exit 1");
        home.program(
            "sudo",
            &format!("echo \"$*\" >> '{}'", home.ran().display()),
        );
        home
    }

    /// A machine where APT installed `installed` and knows `candidate`.
    fn with_apt(installed: &str, candidate: &str) -> Self {
        let home = Self::new();
        home.program(
            "apt-cache",
            &format!(
                "[ \"$LC_ALL $*\" = 'C policy reborn' ] || exit 1\n\
                 printf 'reborn:\\n  Installed: {installed}\\n  Candidate: {candidate}\\n'"
            ),
        );
        home
    }

    fn program(&self, name: &str, script: &str) {
        let path = self.0.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("fake program");
        fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("executable");
    }

    fn ran(&self) -> PathBuf {
        self.0.join("ran")
    }

    fn commands(&self) -> String {
        fs::read_to_string(self.ran()).unwrap_or_default()
    }

    fn rc(&self, name: &str) -> PathBuf {
        self.0.join("home").join(name)
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_remove("ZDOTDIR")
            .env("SHELL", "/usr/bin/zsh")
            .env("HOME", self.0.join("home"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.0.join("bin").display()),
            );
        command
    }

    fn reborn(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_reborn"))
            .args(args)
            .output()
            .expect("the reborn binary runs")
    }

    /// Runs reborn in a terminal where a person types `answer`.
    fn in_terminal(&self, args: &str, answer: &str) -> String {
        let mut script = self
            .command("script")
            .env("SHELL", "/bin/sh")
            .args([
                "-qec",
                &format!("{} {args}", env!("CARGO_BIN_EXE_reborn")),
                "/dev/null",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("script(1) runs");
        script
            .stdin
            .take()
            .expect("piped")
            .write_all(answer.as_bytes())
            .expect("typed");
        let out = script.wait_with_output().expect("script(1) ends");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_yes_updates_with_apt() {
    for answer in ["y\n", "\n", "YES\n"] {
        let home = Home::with_apt("0.1.1-1", "0.2.0-1");
        let text = home.in_terminal("update", answer);
        assert!(text.contains(QUESTION), "{text}");
        assert_eq!(
            home.commands(),
            "apt-get update\napt-get install --only-upgrade reborn\n",
            "answer {answer:?}"
        );
    }
}

#[test]
fn a_yes_updates_with_dnf() {
    let home = Home::new();
    home.program(
        "rpm",
        "[ \"$1 $4\" = '-q reborn' ] && printf 0.1.1-1 || exit 1",
    );
    home.program(
        "dnf",
        "case \"$*\" in '-C -q repoquery --upgrades'*reborn) printf '\\n0.2.0-1\\n' ;; *) exit 1 ;; esac",
    );
    let text = home.in_terminal("update", "y\n");
    assert!(text.contains(QUESTION), "{text}");
    assert_eq!(home.commands(), "dnf upgrade --refresh -y reborn\n");
}

#[test]
fn anything_but_a_yes_changes_nothing() {
    for answer in ["n\n", "what?\n", "\u{4}"] {
        let home = Home::with_apt("0.1.1-1", "0.2.0-1");
        let text = home.in_terminal("update", answer);
        assert!(text.contains(QUESTION), "{text}");
        assert_eq!(home.commands(), "", "answer {answer:?}");
    }
}

#[test]
fn without_a_terminal_it_tells_and_does_not_ask() {
    let home = Home::with_apt("0.1.1-1", "0.2.0-1");
    let out = home.reborn(&["update"]);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("reborn 0.2.0-1 is available"), "{text}");
    assert!(!text.contains("[Y/n]"), "{text}");
    assert_eq!(home.commands(), "");
}

#[test]
fn an_up_to_date_reborn_says_so() {
    let home = Home::with_apt("0.1.1-1", "0.1.1-1");
    let text = home.in_terminal("update", "");
    assert!(text.contains("no newer version"), "{text}");
    assert_eq!(home.commands(), "");
}

#[test]
fn a_reborn_no_package_manager_installed_is_not_updated() {
    for home in [Home::new(), Home::with_apt("(none)", "0.2.0-1")] {
        let out = home.reborn(&["update"]);
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("neither APT nor DNF"),
            "{out:?}"
        );
    }
}

#[test]
fn a_failed_update_is_reported() {
    let home = Home::with_apt("0.1.1-1", "0.2.0-1");
    home.program("sudo", "exit 1");
    let text = home.in_terminal("update", "y\n");
    assert!(text.contains("the update failed"), "{text}");
}

#[test]
fn the_first_terminal_after_a_start_asks_and_the_next_ones_do_not() {
    let home = Home::with_apt("0.1.1-1", "0.2.0-1");
    let first = home.in_terminal("update --once", "n\n");
    assert!(first.contains(QUESTION), "{first}");
    assert_eq!(home.in_terminal("update --once", "").trim(), "");

    fs::write(home.0.join("state/reborn/asked"), "another start").expect("restarted");
    let restarted = home.in_terminal("update --once", "n\n");
    assert!(restarted.contains(QUESTION), "{restarted}");
}

#[test]
fn a_shell_that_is_no_terminal_does_not_use_up_the_question() {
    let home = Home::with_apt("0.1.1-1", "0.2.0-1");
    assert_eq!(stdout(&home.reborn(&["update", "--once"])), "");
    let text = home.in_terminal("update --once", "n\n");
    assert!(text.contains(QUESTION), "{text}");
}

#[test]
fn a_new_terminal_stays_silent_when_there_is_nothing_to_ask() {
    for home in [Home::new(), Home::with_apt("0.1.1-1", "0.1.1-1")] {
        assert_eq!(home.in_terminal("update --once", "").trim(), "");
    }
}

#[test]
fn on_and_off_leave_the_rest_of_the_shell_file_alone() {
    let home = Home::new();
    let before = b"# caf\xe9\nexport EDITOR=vim\nalias ll='ls -l'".to_vec();
    let real = home.rc("dotfiles-zshrc");
    fs::write(&real, &before).expect("zshrc");
    fs::set_permissions(&real, Permissions::from_mode(0o640)).expect("mode");
    symlink(&real, home.rc(".zshrc")).expect("dotfiles link");

    for _ in 0..2 {
        assert!(home.reborn(&["update", "--on"]).status.success());
        let on = fs::read(&real).expect("zshrc");
        assert!(on.ends_with(&before), "the user's lines are kept");
        assert_eq!(on.split(|b| *b == b'\n').count(), 4, "one line");
    }
    let mode = fs::metadata(&real).expect("zshrc").permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    assert!(home.rc(".zshrc").is_symlink(), "the link is kept");

    for _ in 0..2 {
        assert!(home.reborn(&["update", "--off"]).status.success());
        assert_eq!(fs::read(&real).expect("zshrc"), before);
    }
}

#[test]
fn on_creates_a_missing_shell_file_and_off_does_not() {
    let home = Home::new();
    assert!(home.reborn(&["update", "--off"]).status.success());
    assert!(!home.rc(".zshrc").exists());
    assert!(home.reborn(&["update", "--on"]).status.success());
    assert!(home.rc(".zshrc").exists());
}

#[test]
fn the_line_asks_in_bash_and_zsh_and_survives_an_uninstall() {
    for (shell, rc) in [("bash", ".bashrc"), ("zsh", ".zshrc")] {
        let home = Home::new();
        let on = home
            .command(env!("CARGO_BIN_EXE_reborn"))
            .env("SHELL", format!("/bin/{shell}"))
            .args(["update", "--on"])
            .status()
            .expect("reborn runs");
        assert!(on.success());
        let line = fs::read_to_string(home.rc(rc)).expect("shell file");
        if Command::new(shell).arg("-c").arg(":").status().is_err() {
            continue;
        }
        let run = || {
            home.command(shell)
                .args([if shell == "zsh" { "-fic" } else { "-ic" }, line.trim_end()])
                .stdin(Stdio::null())
                .output()
                .expect("the shell runs")
        };
        if !PathBuf::from("/usr/bin/reborn").exists() {
            assert!(!String::from_utf8_lossy(&run().stderr).contains("not found"));
        }
        home.program("reborn", "echo \"asked: $*\"");
        assert!(stdout(&run()).contains("asked: update --once"), "{shell}");
    }
}

#[test]
fn another_shell_is_told_what_to_add() {
    let home = Home::new();
    let out = home
        .command(env!("CARGO_BIN_EXE_reborn"))
        .env("SHELL", "/usr/bin/fish")
        .args(["update", "--on"])
        .output()
        .expect("reborn runs");
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("reborn update --once"),
        "{out:?}"
    );
}
