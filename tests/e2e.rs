use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use reborn::screen::{Geometry, Placement};
use reborn::store::Store;
use reborn::x11::{Window, X11};

const CLASS: &str = "RebornTerm";
const SPOT: (i32, i32) = (300, 200);

struct Machine {
    root: PathBuf,
    children: Vec<Child>,
}

impl Machine {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-e2e-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        for dir in ["home", "state", "data/applications", "sysdata"] {
            fs::create_dir_all(root.join(dir)).expect("fake home");
        }
        fs::write(
            root.join("data/applications/reborn-term.desktop"),
            format!("[Desktop Entry]\nType=Application\nName=Reborn Term\nExec=xterm -class {CLASS} -e sleep 600\nStartupWMClass={CLASS}\n"),
        )
        .expect("desktop entry");
        Self {
            root,
            children: Vec::new(),
        }
    }

    fn reborn(&mut self, args: &[&str]) -> &mut Child {
        let child = Command::new(env!("CARGO_BIN_EXE_reborn"))
            .args(args)
            .env("HOME", self.root.join("home"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_DATA_HOME", self.root.join("data"))
            .env("XDG_DATA_DIRS", self.root.join("sysdata"))
            .stdin(Stdio::null())
            .spawn()
            .expect("reborn starts");
        self.children.push(child);
        self.children.last_mut().expect("just pushed")
    }

    fn snapshot(&self) -> Option<String> {
        Store::new(&self.root.join("state/reborn/snapshots"), 5)
            .latest()
            .ok()
            .flatten()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn pretend_the_machine_rebooted(&self) {
        let marker = self.root.join("state/reborn/session.json");
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&marker).expect("marker")).expect("json");
        assert_eq!(
            value["running"], true,
            "the session was running when the power went off"
        );
        value["boot_id"] = "a-previous-boot".into();
        fs::write(&marker, serde_json::to_vec(&value).expect("json")).expect("marker rewritten");
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn wait_for<T>(what: &str, timeout: Duration, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn terminal(x: &X11) -> Option<Window> {
    x.windows()
        .ok()?
        .into_iter()
        .find(|w| w.class.as_deref() == Some(CLASS))
}

fn kill(pid: Option<u32>) {
    if let Some(pid) = pid {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).status();
    }
}

#[test]
#[ignore = "needs an X server with an EWMH window manager and xterm"]
fn a_session_cut_off_comes_back_where_it_was() {
    let mut machine = Machine::new();
    let x = X11::connect(None).expect("an X server is running");

    let mut term = Command::new("xterm")
        .args(["-class", CLASS, "-e", "sleep", "600"])
        .spawn()
        .expect("xterm starts");
    let opened = wait_for("the terminal", Duration::from_secs(10), || terminal(&x));
    let moved_to = Placement {
        geometry: Geometry {
            x: SPOT.0,
            y: SPOT.1,
            ..opened.geometry
        },
        desktop: None,
        maximized: false,
    };
    x.place(opened.id, &moved_to).expect("moved");
    wait_for("the move", Duration::from_secs(5), || {
        terminal(&x).filter(|w| (w.geometry.x, w.geometry.y) == SPOT)
    });

    machine.reborn(&["daemon"]);
    let saved = wait_for(
        "a snapshot with the terminal",
        Duration::from_secs(15),
        || {
            machine
                .snapshot()
                .filter(|s| s.contains("reborn-term.desktop") && s.contains("\"x\": 300"))
        },
    );
    assert!(saved.contains("\"y\": 200"), "the place is saved:\n{saved}");

    for child in &mut machine.children {
        child.kill().expect("the power goes off");
        child.wait().expect("reaped");
    }
    machine.children.clear();
    term.kill().expect("the terminal dies with the machine");
    term.wait().expect("reaped");
    wait_for("the terminal to disappear", Duration::from_secs(5), || {
        terminal(&x).is_none().then_some(())
    });
    machine.pretend_the_machine_rebooted();

    machine.reborn(&["daemon"]);
    let back = wait_for(
        "the terminal back in its place",
        Duration::from_secs(30),
        || terminal(&x).filter(|w| (w.geometry.x, w.geometry.y) == SPOT),
    );
    kill(back.pid);
    assert_eq!(back.geometry, moved_to.geometry, "same place, same size");
}
