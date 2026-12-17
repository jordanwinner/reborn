use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::kwin::KWin;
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

fn kwin() -> KWin {
    let variable = |key| std::env::var(key).expect("set by the session");
    let scripts = PathBuf::from(variable("XDG_RUNTIME_DIR")).join("reborn-tests");
    KWin::connect(
        &variable("DBUS_SESSION_BUS_ADDRESS"),
        "org.kde.KWin",
        &scripts,
    )
    .expect("KWin is running")
}

fn wait_for(kwin: &KWin, what: &str, check: impl Fn(&Window) -> bool) -> Window {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let windows = kwin.windows().expect("windows read");
        if let Some(found) = windows.iter().find(|w| check(w)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; KWin shows {windows:#?}"
        );
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs a running KWin 6 with 4 desktops, and foot"]
fn reads_the_monitors() {
    let monitors = kwin().monitors().expect("monitors read");
    assert!(!monitors.is_empty(), "the virtual screen");
    assert!(
        monitors
            .iter()
            .all(|m| !m.name.is_empty() && m.area.width > 0)
    );
}

#[test]
#[ignore = "needs a running KWin 6 with 4 desktops, and foot"]
fn places_and_maximizes_a_real_window() {
    let kwin = kwin();
    let _terminal = Terminal::open("reborn.live.place");
    let is_it = |w: &Window| w.class.as_deref() == Some("reborn.live.place");
    let opened = wait_for(&kwin, "the terminal", is_it);
    assert!(opened.pid.is_some(), "KWin knows the process");

    let mut target = Placement {
        geometry: Geometry {
            x: 120,
            y: 80,
            ..opened.geometry
        },
        desktop: opened.desktop,
        maximized: false,
    };
    kwin.place(opened.id, &target).expect("moved");
    wait_for(&kwin, "the place", |w| {
        is_it(w) && w.geometry == target.geometry
    });

    target.geometry.width = 500;
    target.geometry.height = 300;
    kwin.place(opened.id, &target).expect("resized");
    let placed = wait_for(&kwin, "the place and size", |w| {
        is_it(w) && w.geometry == target.geometry
    });
    assert_eq!(
        placed.desktop, opened.desktop,
        "still on the desktop in view"
    );

    target.maximized = true;
    kwin.place(opened.id, &target).expect("maximized");
    wait_for(&kwin, "the maximized window", |w| is_it(w) && w.maximized);

    target.desktop = Some(2);
    kwin.place(opened.id, &target).expect("sent away");
    wait_for(&kwin, "the third desktop", |w| {
        is_it(w) && w.desktop == Some(2) && w.maximized
    });
}

#[test]
#[ignore = "needs a running KWin 6 with 4 desktops, and foot"]
fn the_watch_wakes_up_when_a_window_opens() {
    let watch = kwin().watch().expect("watching");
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
