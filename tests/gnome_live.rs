use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::gnome::Gnome;
use reborn::screen::{Geometry, Placement, Window};

struct Terminal(Child);

impl Terminal {
    fn open(app_id: &str) -> Self {
        Self(
            Command::new("foot")
                .args(["--override", "resize-by-cells=no", "--app-id", app_id])
                .args(["sleep", "60"])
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

fn gnome() -> Gnome {
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("set by the session");
    Gnome::connect(&bus).expect("the reborn extension is running")
}

fn wait_for(gnome: &Gnome, what: &str, check: impl Fn(&Window) -> bool) -> Window {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let windows = gnome.windows().expect("windows read");
        if let Some(found) = windows.iter().find(|w| check(w)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; GNOME Shell shows {windows:#?}"
        );
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs GNOME Shell with the reborn extension, and foot"]
fn reads_the_monitors_by_their_connector() {
    let monitors = gnome().monitors().expect("monitors read");
    assert!(!monitors.is_empty(), "the virtual monitor");
    assert!(monitors.iter().any(|m| m.primary));
    assert!(
        monitors.iter().all(|m| !m.name.starts_with("monitor-")),
        "connector names: {monitors:?}"
    );
}

#[test]
#[ignore = "needs GNOME Shell with the reborn extension, and foot"]
fn places_and_maximizes_a_real_window() {
    let gnome = gnome();
    let _terminal = Terminal::open("reborn.live.place");
    let is_it = |w: &Window| w.class.as_deref() == Some("reborn.live.place");
    let opened = wait_for(&gnome, "the terminal", is_it);
    assert!(opened.pid.is_some(), "GNOME Shell knows the process");

    let mut target = Placement {
        geometry: Geometry {
            x: 120,
            y: 80,
            width: 500,
            height: 300,
        },
        desktop: opened.desktop,
        maximized: false,
    };
    gnome.place(opened.id, &target).expect("placed");
    wait_for(&gnome, "the place and size", |w| {
        is_it(w) && w.geometry == target.geometry
    });

    target.maximized = true;
    gnome.place(opened.id, &target).expect("maximized");
    wait_for(&gnome, "the maximized window", |w| is_it(w) && w.maximized);

    target.desktop = Some(2);
    gnome.place(opened.id, &target).expect("sent away");
    wait_for(&gnome, "the third workspace", |w| {
        is_it(w) && w.desktop == Some(2) && w.maximized
    });
}

#[test]
#[ignore = "needs GNOME Shell with the reborn extension, and foot"]
fn the_watch_wakes_up_when_a_window_opens() {
    let watch = gnome().watch().expect("watching");
    let (woken, wake) = mpsc::channel();
    thread::spawn(
        move || {
            while watch.next_change().is_ok() && woken.send(()).is_ok() {}
        },
    );
    thread::sleep(Duration::from_millis(500));
    while wake.try_recv().is_ok() {}
    let _terminal = Terminal::open("reborn.live.watch");
    wake.recv_timeout(Duration::from_secs(15))
        .expect("woken up by the new window");
}
