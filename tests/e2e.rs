use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use reborn::backend::WindowSystem;
use reborn::gnome::Gnome;
use reborn::hyprland::Hyprland;
use reborn::kwin::KWin;
use reborn::process;
use reborn::screen::{Geometry, Placement};
use reborn::store::Store;
use reborn::sway::Sway;
use reborn::wlroots::Wlroots;
use reborn::x11::{Window, X11};

const CLASS: &str = "RebornTerm";
const SPOT: (i32, i32) = (300, 200);

/// A machine of its own for one test. Machines share the one session under test, and
/// each reborn sees every window in it, so only one machine runs at a time.
struct Machine {
    root: PathBuf,
    children: Vec<Child>,
    _alone: MutexGuard<'static, ()>,
}

impl Machine {
    fn new(launcher: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        static SESSION: Mutex<()> = Mutex::new(());
        let alone = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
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
            format!("[Desktop Entry]\nType=Application\nName=Reborn Term\n{launcher}"),
        )
        .expect("desktop entry");
        Self {
            root,
            children: Vec::new(),
            _alone: alone,
        }
    }

    /// Installs one more desktop entry.
    fn entry(&self, id: &str, body: &str) {
        fs::write(
            self.root.join("data/applications").join(id),
            format!("[Desktop Entry]\nType=Application\nName={id}\n{body}"),
        )
        .expect("desktop entry");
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

    fn power_cut(&mut self, terminal: &mut Child) {
        for child in self.children.iter_mut().chain([terminal]) {
            child.kill().expect("the power goes off");
            child.wait().expect("reaped");
        }
        self.children.clear();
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

/// The nice value of a process, `self` for this one.
fn nice(pid: &str) -> i32 {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .expect("the process runs")
        .rsplit_once(") ")
        .expect("name")
        .1
        .split(' ')
        .nth(16)
        .expect("nice field")
        .parse()
        .expect("number")
}

fn assert_normal_priority(pid: Option<u32>) {
    let pid = pid.expect("the window has a process");
    assert_eq!(
        nice(&pid.to_string()),
        nice("self"),
        "a restored application runs at the priority of the session"
    );
}

#[test]
#[ignore = "needs an X server with an EWMH window manager and xterm"]
fn x11_a_session_cut_off_comes_back_where_it_was() {
    let mut machine = Machine::new(&format!(
        "Exec=xterm -class {CLASS} -e sleep 600\nStartupWMClass={CLASS}\n"
    ));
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
    x.place(u32::try_from(opened.id).expect("an X11 window"), &moved_to)
        .expect("moved");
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

    machine.power_cut(&mut term);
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
    assert_normal_priority(back.pid);
    kill(back.pid);
    assert_eq!(back.geometry, moved_to.geometry, "same place, same size");
}

const APP_ID: &str = "reborn-term";

fn foot(system: &dyn WindowSystem) -> Option<Window> {
    system
        .windows()
        .ok()?
        .into_iter()
        .find(|w| w.class.as_deref() == Some(APP_ID))
}

/// Under a Wayland compositor: a terminal sent to workspace 3 comes back on workspace 3.
fn a_session_cut_off_comes_back_on_its_workspace(system: &dyn WindowSystem) {
    let mut machine = Machine::new(&format!("Exec=foot --app-id={APP_ID} sleep 600\n"));
    let mut term = Command::new("foot")
        .args(["--app-id", APP_ID, "sleep", "600"])
        .spawn()
        .expect("foot starts");
    let opened = wait_for("the terminal", Duration::from_secs(10), || foot(system));
    let workspace_3 = Placement {
        geometry: opened.geometry,
        desktop: Some(2),
        maximized: false,
    };
    system
        .place(opened.id, &workspace_3)
        .expect("sent to workspace 3");
    wait_for("the move", Duration::from_secs(5), || {
        foot(system).filter(|w| w.desktop == Some(2))
    });

    machine.reborn(&["daemon"]);
    wait_for(
        "a snapshot with the terminal",
        Duration::from_secs(15),
        || {
            machine
                .snapshot()
                .filter(|s| s.contains("reborn-term.desktop") && s.contains("\"desktop\": 2"))
        },
    );

    machine.power_cut(&mut term);
    wait_for("the terminal to disappear", Duration::from_secs(5), || {
        foot(system).is_none().then_some(())
    });
    machine.pretend_the_machine_rebooted();

    machine.reborn(&["daemon"]);
    let back = wait_for(
        "the terminal back on workspace 3",
        Duration::from_secs(30),
        || foot(system).filter(|w| w.desktop == Some(2)),
    );
    assert_normal_priority(back.pid);
    kill(back.pid);
}

fn environment(key: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(key).unwrap_or_else(|| panic!("{key} is set")))
}

const FOLDER_APP: &str = "reborn-folder";

fn with_class(system: &dyn WindowSystem, class: &str) -> Option<Window> {
    system
        .windows()
        .ok()?
        .into_iter()
        .find(|w| w.class.as_deref() == Some(class))
}

/// The folder the first shell of a terminal works in.
fn shell_folder(terminal: u32) -> Option<PathBuf> {
    let shell = *process::children(Path::new("/proc"), terminal).first()?;
    fs::read_link(format!("/proc/{shell}/cwd")).ok()
}

/// A terminal cut off while its shell works in a folder comes back in that folder.
fn a_terminal_comes_back_in_its_folder(system: &dyn WindowSystem) {
    let mut machine = Machine::new("Exec=true\n");
    machine.entry(
        "foot.desktop",
        &format!("Exec=foot --app-id={FOLDER_APP}\nStartupWMClass={FOLDER_APP}\n"),
    );
    let folder = machine.root.join("home/projects");
    fs::create_dir_all(&folder).expect("a project folder");
    let mut term = Command::new("foot")
        .args(["--app-id", FOLDER_APP])
        .arg(format!("--working-directory={}", folder.display()))
        .spawn()
        .expect("foot starts");
    wait_for("the terminal", Duration::from_secs(10), || {
        with_class(system, FOLDER_APP)
    });

    machine.reborn(&["daemon"]);
    let saved = folder.display().to_string();
    wait_for(
        "a snapshot with the folder",
        Duration::from_secs(15),
        || {
            machine
                .snapshot()
                .filter(|s| s.contains("foot.desktop") && s.contains(&saved))
        },
    );

    machine.power_cut(&mut term);
    wait_for("the terminal to disappear", Duration::from_secs(5), || {
        with_class(system, FOLDER_APP).is_none().then_some(())
    });
    machine.pretend_the_machine_rebooted();

    machine.reborn(&["daemon"]);
    let back = wait_for("the terminal back", Duration::from_secs(30), || {
        with_class(system, FOLDER_APP)
    });
    let pid = back.pid.expect("the compositor knows the process");
    wait_for("its shell in the folder", Duration::from_secs(10), || {
        shell_folder(pid).filter(|f| *f == folder)
    });
    kill(back.pid);
}

#[test]
#[ignore = "needs a running sway and foot"]
fn sway_a_terminal_comes_back_in_its_folder() {
    let sway = Sway::connect(&environment("SWAYSOCK")).expect("sway is running");
    a_terminal_comes_back_in_its_folder(&sway);
}

#[test]
#[ignore = "needs GNOME Shell with the reborn extension, and foot"]
fn gnome_a_terminal_comes_back_in_its_folder() {
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("DBUS_SESSION_BUS_ADDRESS is set");
    let gnome = Gnome::connect(&bus).expect("the reborn extension is running");
    a_terminal_comes_back_in_its_folder(&gnome);
}

#[test]
#[ignore = "needs a running sway and foot"]
fn sway_a_session_cut_off_comes_back_on_its_workspace() {
    let sway = Sway::connect(&environment("SWAYSOCK")).expect("sway is running");
    a_session_cut_off_comes_back_on_its_workspace(&sway);
}

#[test]
#[ignore = "needs a running Hyprland and foot"]
fn hyprland_a_session_cut_off_comes_back_on_its_workspace() {
    let instance = environment("XDG_RUNTIME_DIR")
        .join("hypr")
        .join(environment("HYPRLAND_INSTANCE_SIGNATURE"));
    let hyprland = Hyprland::new(&instance).expect("Hyprland is running");
    a_session_cut_off_comes_back_on_its_workspace(&hyprland);
}

#[test]
#[ignore = "needs GNOME Shell with the reborn extension, and foot"]
fn gnome_a_session_cut_off_comes_back_on_its_workspace() {
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("DBUS_SESSION_BUS_ADDRESS is set");
    let gnome = Gnome::connect(&bus).expect("the reborn extension is running");
    a_session_cut_off_comes_back_on_its_workspace(&gnome);
}

#[test]
#[ignore = "needs a running KWin 6 with 4 desktops, and foot"]
fn kwin_a_session_cut_off_comes_back_on_its_workspace() {
    let scripts = environment("XDG_RUNTIME_DIR").join("reborn-tests");
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("DBUS_SESSION_BUS_ADDRESS is set");
    let kwin = KWin::connect(&bus, "org.kde.KWin", &scripts).expect("KWin is running");
    a_session_cut_off_comes_back_on_its_workspace(&kwin);
}

const WLROOTS_TITLE: &str = "reborn-e2e-wlroots";

fn titled(system: &dyn WindowSystem) -> Option<Window> {
    system
        .windows()
        .ok()?
        .into_iter()
        .find(|w| w.title.as_deref() == Some(WLROOTS_TITLE))
}

/// Under a wlroots compositor, which tells neither place nor workspace: a maximized
/// terminal comes back, maximized.
#[test]
#[ignore = "needs a running wlroots compositor that maximizes, and foot"]
fn wlroots_a_session_cut_off_comes_back_maximized() {
    let socket = environment("XDG_RUNTIME_DIR").join(environment("WAYLAND_DISPLAY"));
    let user = process::current_user().expect("/proc is mounted");
    let system = Wlroots::connect(&socket, Path::new("/proc"), user).expect("foreign-toplevel");
    let mut machine = Machine::new(&format!(
        "Exec=foot --title {WLROOTS_TITLE} sleep 600\nStartupWMClass=foot\n"
    ));
    let mut term = Command::new("foot")
        .args(["--title", WLROOTS_TITLE, "sleep", "600"])
        .spawn()
        .expect("foot starts");
    let opened = wait_for("the terminal", Duration::from_secs(10), || titled(&system));
    let maximized = Placement {
        geometry: opened.geometry,
        desktop: None,
        maximized: true,
    };
    let _ = system.place(opened.id, &maximized);
    wait_for("the maximized terminal", Duration::from_secs(5), || {
        titled(&system).filter(|w| w.maximized)
    });

    machine.reborn(&["daemon"]);
    wait_for(
        "a snapshot with the terminal",
        Duration::from_secs(15),
        || {
            machine
                .snapshot()
                .filter(|s| s.contains("reborn-term.desktop") && s.contains("\"maximized\": true"))
        },
    );

    machine.power_cut(&mut term);
    wait_for("the terminal to disappear", Duration::from_secs(5), || {
        titled(&system).is_none().then_some(())
    });
    machine.pretend_the_machine_rebooted();

    machine.reborn(&["daemon"]);
    let back = wait_for(
        "the terminal back, maximized",
        Duration::from_secs(30),
        || titled(&system).filter(|w| w.maximized),
    );
    kill(back.pid);
}
