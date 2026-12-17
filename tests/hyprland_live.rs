use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::hyprland::Hyprland;
use reborn::screen::{Geometry, Placement, Window};

struct Terminal(Child);

impl Terminal {
    fn open(app_id: &str) -> Self {
        Self(
            Command::new("foot")
                .args(["--app-id", app_id, "sleep", "60"])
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

fn hyprland() -> Hyprland {
    let variable = |key| PathBuf::from(std::env::var_os(key).expect("set by the session"));
    let instance = variable("XDG_RUNTIME_DIR")
        .join("hypr")
        .join(variable("HYPRLAND_INSTANCE_SIGNATURE"));
    Hyprland::new(&instance).expect("Hyprland is running")
}

fn wait_for(hyprland: &Hyprland, what: &str, check: impl Fn(&Window) -> bool) -> Window {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = hyprland
            .windows()
            .expect("clients read")
            .into_iter()
            .find(&check)
        {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

fn dispatch(lua: &str) {
    let output = Command::new("hyprctl")
        .args(["dispatch", lua])
        .output()
        .expect("hyprctl runs");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "ok",
        "{lua}"
    );
}

#[test]
#[ignore = "needs a running Hyprland and foot"]
fn places_a_real_window() {
    let hyprland = hyprland();
    let _terminal = Terminal::open("reborn.live.place");
    let is_it = |w: &Window| w.class.as_deref() == Some("reborn.live.place");
    let opened = wait_for(&hyprland, "the terminal", is_it);
    assert!(opened.pid.is_some(), "Hyprland knows the process");

    let mut target = Placement {
        geometry: Geometry {
            x: 120,
            y: 80,
            width: 500,
            height: 300,
        },
        desktop: Some(4),
        maximized: false,
    };
    hyprland
        .place(opened.id, &target)
        .expect("moved to workspace 5");
    wait_for(&hyprland, "workspace 5", |w| {
        is_it(w) && w.desktop == Some(4)
    });

    dispatch(&format!(
        "hl.dsp.window.float({{ action = 'set', window = 'address:0x{:x}' }})",
        opened.id
    ));
    target.desktop = Some(5);
    hyprland.place(opened.id, &target).expect("placed");
    let placed = wait_for(&hyprland, "the place and size", |w| {
        is_it(w) && w.desktop == Some(5) && w.geometry == target.geometry
    });
    assert_eq!(
        placed.geometry, target.geometry,
        "what is read is what was asked"
    );
}

#[test]
#[ignore = "needs a running Hyprland and foot"]
fn the_watch_wakes_up_when_a_window_opens() {
    let watch = hyprland().watch().expect("listening");
    let (woken, wake) = mpsc::channel();
    thread::spawn(
        move || {
            while watch.next_change().is_ok() && woken.send(()).is_ok() {}
        },
    );
    thread::sleep(Duration::from_millis(300));
    while wake.try_recv().is_ok() {}
    let _terminal = Terminal::open("reborn.live.watch");
    wake.recv_timeout(Duration::from_secs(10))
        .expect("woken up by the new window");
}
