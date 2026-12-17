use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const FIRST_LINE: &str = "██████╗ ███████╗██████╗  ██████╗ ██████╗ ███╗   ██╗";
const ESCAPE: char = '\u{1b}';

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-banner-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("home")).expect("fake home");
        Self(root)
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("NO_COLOR")
            .env("HOME", self.0.join("home"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_DATA_DIRS", self.0.join("sysdata"));
        command
    }

    fn reborn(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_reborn"))
            .args(args)
            .output()
            .expect("the reborn binary runs")
    }

    /// Runs reborn in a terminal, as a person typing it would.
    fn in_terminal(&self, args: &str, no_color: bool) -> String {
        let mut command = self.command("script");
        if no_color {
            command.env("NO_COLOR", "1");
        }
        let out = command
            .args([
                "-qec",
                &format!("{} {args}", env!("CARGO_BIN_EXE_reborn")),
                "/dev/null",
            ])
            .output()
            .expect("script(1) runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_banner_command_shows_reborn_in_big_letters() {
    let home = Home::new();
    let out = home.reborn(&["banner"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains(FIRST_LINE), "{text}");
    assert!(
        !text.contains(ESCAPE),
        "no colors outside a terminal: {text:?}"
    );
}

#[test]
fn the_first_command_typed_in_a_terminal_shows_the_banner_once() {
    let home = Home::new();
    let first = home.in_terminal("status", false);
    assert!(first.contains("██████"), "{first}");
    assert!(first.contains(ESCAPE), "in color in a terminal");
    assert!(
        first.contains("session:"),
        "and the command still runs: {first}"
    );
    let second = home.in_terminal("status", false);
    assert!(!second.contains("██████"), "only once: {second}");
}

#[test]
fn no_color_is_respected() {
    let home = Home::new();
    let text = home.in_terminal("banner", true);
    assert!(text.contains(FIRST_LINE), "{text}");
    assert!(!text.contains(ESCAPE), "NO_COLOR is set: {text:?}");
}

#[test]
fn scripts_and_services_never_see_it() {
    let home = Home::new();
    let out = home.reborn(&["status"]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("██████"));
    let first = home.in_terminal("status", false);
    assert!(
        first.contains("██████"),
        "a run outside a terminal does not count as the first one: {first}"
    );
}
