use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::process;
use reborn::screen::{Geometry, Placement, Window};
use reborn::wlroots::Wlroots;

struct Terminal(Child);

impl Terminal {
    fn open(title: &str) -> Self {
        Self(
            Command::new("foot")
                .args(["--title", title, "sleep", "60"])
                .spawn()
                .expect("foot starts"),
        )
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wlroots() -> Wlroots {
    let variable = |key| std::env::var(key).expect("set by the session");
    let socket = PathBuf::from(variable("XDG_RUNTIME_DIR")).join(variable("WAYLAND_DISPLAY"));
    let user = process::current_user().expect("/proc is mounted");
    Wlroots::connect(&socket, Path::new("/proc"), user)
        .expect("the compositor offers foreign-toplevel")
}

fn wait_for(wlroots: &Wlroots, what: &str, check: impl Fn(&Window) -> bool) -> Window {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let windows = wlroots.windows().expect("windows read");
        if let Some(found) = windows.iter().find(|w| check(w)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; seen {windows:#?}"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "needs a running wlroots compositor and foot"]
fn reads_a_real_window_and_restores_its_maximized_state() {
    let wlroots = wlroots();
    let _terminal = Terminal::open("reborn-live-wlroots");
    let is_it = |w: &Window| w.title.as_deref() == Some("reborn-live-wlroots");
    let opened = wait_for(&wlroots, "the terminal", is_it);
    assert_eq!(opened.class.as_deref(), Some("foot"));
    let pid = opened.pid.expect("the process is found by its name");
    let running = process::read(Path::new("/proc"), pid).expect("a running process");
    assert_eq!(
        running.exe.file_name().and_then(|n| n.to_str()),
        Some("foot")
    );
    let monitors = wlroots.monitors().expect("monitors read");
    assert!(
        monitors.iter().any(|m| m.area == opened.geometry),
        "the window stands on a screen"
    );

    let target = Placement {
        geometry: Geometry {
            x: 10,
            y: 10,
            width: 400,
            height: 300,
        },
        desktop: Some(1),
        maximized: true,
    };
    let refused = wlroots
        .place(opened.id, &target)
        .expect_err("only partly placed");
    assert!(
        refused.to_string().contains("only the maximized state"),
        "{refused}"
    );
    wait_for(&wlroots, "the maximized window", |w| {
        is_it(w) && w.maximized
    });
}

#[test]
#[ignore = "needs a running wlroots compositor and foot"]
fn the_watch_wakes_up_when_a_window_opens() {
    let watch = wlroots().watch().expect("watching");
    let (woken, wake) = mpsc::channel();
    thread::spawn(
        move || {
            while watch.next_change().is_ok() && woken.send(()).is_ok() {}
        },
    );
    thread::sleep(Duration::from_millis(300));
    while wake.try_recv().is_ok() {}
    let _terminal = Terminal::open("reborn-live-wlroots-watch");
    wake.recv_timeout(Duration::from_secs(10))
        .expect("woken up by the new window");
}
