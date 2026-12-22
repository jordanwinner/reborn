use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::screen::{Geometry, Placement, Window};
use reborn::sway::Sway;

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

fn sway() -> Sway {
    Sway::connect(
        std::env::var_os("SWAYSOCK")
            .expect("SWAYSOCK is set")
            .as_ref(),
    )
    .expect("sway is running")
}

fn wait_for(sway: &Sway, what: &str, check: impl Fn(&Window) -> bool) -> Window {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let windows = sway.windows().expect("tree read");
        if let Some(found) = windows.iter().find(|w| check(w)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; sway shows {windows:#?}"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn swaymsg(command: &str) {
    assert!(
        Command::new("swaymsg")
            .arg(command)
            .status()
            .expect("swaymsg runs")
            .success(),
        "{command}"
    );
}

#[test]
#[ignore = "needs a running sway and foot"]
fn places_a_real_window() {
    let sway = sway();
    // Floating from the start, as a restored window is: a window that has just been made
    // floating takes its own size again, whatever was asked meanwhile.
    swaymsg("for_window [app_id=\"reborn.live.place\"] floating enable");
    let _terminal = Terminal::open("reborn.live.place");
    let is_it = |w: &Window| w.class.as_deref() == Some("reborn.live.place");
    let opened = wait_for(&sway, "the terminal", is_it);
    assert!(opened.pid.is_some(), "sway knows the process");

    let target = Placement {
        geometry: Geometry {
            x: 120,
            y: 80,
            width: 500,
            height: 300,
        },
        desktop: Some(5),
        maximized: false,
    };
    sway.place(opened.id, &target).expect("placed");
    let placed = wait_for(&sway, "the place and size", |w| {
        is_it(w) && w.desktop == Some(5) && w.geometry == target.geometry
    });
    assert_eq!(
        placed.geometry, target.geometry,
        "what is read is what was asked"
    );
}

#[test]
#[ignore = "needs a running sway and foot"]
fn a_real_tiled_window_goes_to_its_workspace() {
    let sway = sway();
    let _terminal = Terminal::open("reborn.live.tiled");
    let is_it = |w: &Window| w.class.as_deref() == Some("reborn.live.tiled");
    let opened = wait_for(&sway, "the terminal", is_it);
    let target = Placement {
        geometry: opened.geometry,
        desktop: Some(4),
        maximized: false,
    };
    sway.place(opened.id, &target)
        .expect("moved to workspace 5");
    wait_for(&sway, "workspace 5", |w| is_it(w) && w.desktop == Some(4));
}

#[test]
#[ignore = "needs a running sway and foot"]
fn the_watch_wakes_up_when_a_window_opens() {
    let watch = sway().watch().expect("subscribed");
    let (woken, wake) = mpsc::channel();
    thread::spawn(
        move || {
            while watch.next_change().is_ok() && woken.send(()).is_ok() {}
        },
    );
    assert!(
        wake.recv_timeout(Duration::from_millis(300)).is_err(),
        "nothing happens while nothing changes"
    );
    let _terminal = Terminal::open("reborn.live.watch");
    wake.recv_timeout(Duration::from_secs(10))
        .expect("woken up by the new window");
}
