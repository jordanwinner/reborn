use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::capture::capture;
use reborn::desktop::Index;
use reborn::screen::{Geometry, Monitor};
use reborn::snapshot::{FORMAT_VERSION, Snapshot};
use reborn::x11::Window;

const ME: u32 = 1000;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "reborn-capture-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("proc")).expect("fake /proc");
        fs::create_dir_all(root.join("applications")).expect("applications");
        Self { root }
    }

    fn proc_root(&self) -> PathBuf {
        self.root.join("proc")
    }

    fn process(&self, pid: u32, args: &[&str], exe: &str, uid: u32) {
        let dir = self.proc_root().join(pid.to_string());
        fs::create_dir_all(&dir).expect("pid directory");
        fs::write(dir.join("cmdline"), format!("{}\0", args.join("\0"))).expect("cmdline");
        symlink("/home/ash/work", dir.join("cwd")).expect("cwd");
        symlink(exe, dir.join("exe")).expect("exe");
        fs::write(
            dir.join("status"),
            format!("Uid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
        )
        .expect("status");
    }

    /// A process started by `parent`, working in `cwd`.
    fn child(&self, pid: u32, parent: u32, cwd: &Path, uid: u32) {
        let dir = self.proc_root().join(pid.to_string());
        fs::create_dir_all(&dir).expect("pid directory");
        fs::write(dir.join("cmdline"), "bash\0").expect("cmdline");
        symlink(cwd, dir.join("cwd")).expect("cwd");
        symlink("/usr/bin/bash", dir.join("exe")).expect("exe");
        fs::write(
            dir.join("status"),
            format!("PPid:\t{parent}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n"),
        )
        .expect("status");
    }

    fn app(&self, id: &str, name: &str, exec: &str, wm_class: Option<&str>) {
        let class = wm_class
            .map(|c| format!("StartupWMClass={c}\n"))
            .unwrap_or_default();
        fs::write(
            self.root.join("applications").join(id),
            format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n{class}"),
        )
        .expect("desktop entry");
    }

    fn index(&self) -> Index {
        Index::load(&[self.root.join("applications")]).expect("index")
    }

    fn capture(&self, windows: &[Window]) -> Snapshot {
        capture(
            windows,
            &monitors(),
            &self.index(),
            &self.proc_root(),
            ME,
            1_765_000_000,
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn monitors() -> Vec<Monitor> {
    vec![
        Monitor {
            name: "eDP-1".into(),
            area: Geometry {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            primary: true,
        },
        Monitor {
            name: "HDMI-1".into(),
            area: Geometry {
                x: 1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
            primary: false,
        },
    ]
}

fn window(id: u64, class: &str, title: &str, pid: Option<u32>, x: i32) -> Window {
    Window {
        id,
        instance: Some(class.to_lowercase()),
        class: Some(class.to_string()),
        title: Some(title.to_string()),
        pid,
        desktop: Some(1),
        geometry: Geometry {
            x,
            y: 10,
            width: 800,
            height: 600,
        },
        maximized: false,
    }
}

fn ids(snapshot: &Snapshot) -> Vec<&str> {
    snapshot
        .apps
        .iter()
        .map(|a| a.desktop_id.as_str())
        .collect()
}

#[test]
fn an_application_is_saved_with_its_windows_and_never_its_arguments() {
    let f = Fixture::new();
    f.app("kitty.desktop", "kitty", "kitty", None);
    f.process(42, &["kitty", "--password=hunter2"], "/usr/bin/kitty", ME);
    let snapshot = f.capture(&[window(1, "kitty", "notes", Some(42), 2000)]);

    assert_eq!(snapshot.version, FORMAT_VERSION, "current format");
    assert_eq!(snapshot.taken_at, 1_765_000_000, "time of capture");
    assert_eq!(snapshot.monitors, monitors(), "the screen layout is saved");
    let app = &snapshot.apps[0];
    assert_eq!(
        (app.desktop_id.as_str(), app.name.as_str()),
        ("kitty.desktop", "kitty"),
        "found through its desktop entry"
    );
    let json = String::from_utf8(snapshot.to_json().expect("serializable")).expect("utf-8");
    assert!(
        !json.contains("hunter2") && !json.contains("\"args\""),
        "the command line never reaches the disk: {json}"
    );
    assert_eq!(
        app.cwd,
        Path::new("/home/ash/work"),
        "working directory from /proc"
    );
    let saved = &app.windows[0];
    assert_eq!(
        saved.title, None,
        "the title of an application that does not reopen its windows is not kept"
    );
    assert_eq!(
        saved.monitor.as_deref(),
        Some("HDMI-1"),
        "the monitor the window is on"
    );
    assert_eq!(
        saved.placement.geometry,
        Geometry {
            x: 2000,
            y: 10,
            width: 800,
            height: 600
        },
        "geometry kept"
    );
    assert_eq!(saved.placement.desktop, Some(1), "workspace kept");
}

#[test]
fn windows_of_one_process_are_one_application() {
    let f = Fixture::new();
    f.app(
        "org.gnome.Nautilus.desktop",
        "Files",
        "nautilus --new-window",
        Some("org.gnome.Nautilus"),
    );
    f.process(7, &["nautilus"], "/usr/bin/nautilus", ME);
    let snapshot = f.capture(&[
        window(1, "org.gnome.Nautilus", "Home", Some(7), 0),
        window(2, "org.gnome.Nautilus", "Downloads", Some(7), 100),
    ]);
    assert_eq!(
        ids(&snapshot),
        ["org.gnome.Nautilus.desktop"],
        "one application"
    );
    assert_eq!(snapshot.apps[0].windows.len(), 2, "with both windows");
}

#[test]
fn what_cannot_be_relaunched_safely_is_left_out() {
    let f = Fixture::new();
    f.app("kitty.desktop", "kitty", "kitty", None);
    f.process(42, &["kitty"], "/usr/bin/kitty", ME);
    f.process(43, &["mystery"], "/opt/mystery", ME);
    let snapshot = f.capture(&[
        window(1, "kitty", "no pid", None, 0),
        window(2, "kitty", "exited", Some(999), 0),
        window(3, "Mystery", "no desktop entry", Some(43), 0),
        window(4, "kitty", "kept", Some(42), 0),
    ]);
    assert_eq!(
        ids(&snapshot),
        ["kitty.desktop"],
        "only the window that can be relaunched"
    );
    assert_eq!(
        snapshot.apps[0].windows.len(),
        1,
        "a window without pid is not guessed"
    );
}

#[test]
fn processes_of_root_or_other_users_are_never_saved() {
    let f = Fixture::new();
    f.app("gparted.desktop", "GParted", "gparted", None);
    f.app("kitty.desktop", "kitty", "kitty", None);
    f.process(10, &["gparted"], "/usr/bin/gparted", 0);
    f.process(11, &["kitty"], "/usr/bin/kitty", 1001);
    let snapshot = f.capture(&[
        window(1, "GParted", "root", Some(10), 0),
        window(2, "kitty", "someone else", Some(11), 0),
    ]);
    assert!(
        snapshot.apps.is_empty(),
        "nothing runs as root or as someone else at restore"
    );
}

#[test]
fn password_managers_are_never_saved() {
    let f = Fixture::new();
    f.app(
        "org.keepassxc.KeePassXC.desktop",
        "KeePassXC",
        "keepassxc",
        None,
    );
    f.app(
        "bitwarden.desktop",
        "Bitwarden",
        "/opt/Bitwarden/bitwarden",
        Some("Bitwarden"),
    );
    f.app(
        "org.gnome.World.Secrets.desktop",
        "Secrets",
        "secrets",
        None,
    );
    f.process(20, &["keepassxc"], "/usr/bin/keepassxc", ME);
    f.process(21, &["bitwarden"], "/opt/Bitwarden/bitwarden", ME);
    f.process(22, &["secrets"], "/usr/bin/secrets", ME);
    let snapshot = f.capture(&[
        window(1, "KeePassXC", "vault.kdbx", Some(20), 0),
        window(2, "Bitwarden", "Bitwarden", Some(21), 0),
        window(3, "Secrets", "Secrets", Some(22), 0),
    ]);
    assert!(
        snapshot.apps.is_empty(),
        "password managers stay out of snapshots"
    );
}

#[test]
fn private_browsing_windows_are_never_saved() {
    let f = Fixture::new();
    f.app("firefox.desktop", "Firefox", "firefox %u", None);
    f.app(
        "google-chrome.desktop",
        "Google Chrome",
        "/usr/bin/google-chrome-stable %U",
        Some("Google-chrome"),
    );
    f.process(30, &["firefox"], "/usr/lib/firefox/firefox", ME);
    f.process(31, &["chrome"], "/opt/google/chrome/chrome", ME);
    let snapshot = f.capture(&[
        window(1, "firefox", "Docs — Mozilla Firefox", Some(30), 0),
        window(
            2,
            "firefox",
            "Mozilla Firefox — Navigation privée",
            Some(30),
            0,
        ),
        window(
            3,
            "firefox",
            "Mozilla Firefox Private Browsing",
            Some(30),
            0,
        ),
        window(
            4,
            "Google-chrome",
            "New Tab - Google Chrome (Incognito)",
            Some(31),
            0,
        ),
    ]);
    assert_eq!(
        ids(&snapshot),
        ["firefox.desktop"],
        "a browser with only private windows is left out"
    );
    let titles: Vec<_> = snapshot.apps[0]
        .windows
        .iter()
        .map(|w| w.title.as_deref())
        .collect();
    assert_eq!(
        titles,
        [Some("Docs — Mozilla Firefox")],
        "only the normal window is kept"
    );
}

#[test]
fn a_terminal_keeps_the_folder_of_each_of_its_shells() {
    let fixture = Fixture::new();
    fixture.app("kitty.desktop", "kitty", "kitty", None);
    fixture.app("firefox.desktop", "Firefox", "firefox %u", None);
    fixture.process(100, &["kitty"], "/usr/bin/kitty", ME);
    fixture.child(102, 100, Path::new("/home/ash/notes"), ME);
    fixture.child(101, 100, Path::new("/home/ash/code"), ME);
    fixture.child(103, 100, Path::new("/root"), 0);
    fixture.child(104, 101, Path::new("/home/ash/code/deep"), ME);
    fixture.process(200, &["firefox"], "/usr/lib/firefox/firefox", ME);
    fixture.child(201, 200, Path::new("/home/ash"), ME);
    let snapshot = fixture.capture(&[
        window(1, "kitty", "~/code", Some(100), 10),
        window(2, "kitty", "~/notes", Some(100), 20),
        window(3, "firefox", "Mozilla Firefox", Some(200), 30),
    ]);
    let kitty = snapshot
        .apps
        .iter()
        .find(|a| a.desktop_id == "kitty.desktop")
        .expect("kitty");
    assert_eq!(
        kitty.folders,
        [
            PathBuf::from("/home/ash/code"),
            PathBuf::from("/home/ash/notes")
        ],
        "its own shells only, oldest first: not root's, not their children"
    );
    let firefox = snapshot
        .apps
        .iter()
        .find(|a| a.desktop_id == "firefox.desktop")
        .expect("firefox");
    assert!(
        firefox.folders.is_empty(),
        "only terminals: {:?}",
        firefox.folders
    );
}

#[test]
fn titles_are_kept_only_for_applications_that_reopen_their_windows() {
    let f = Fixture::new();
    f.app("firefox.desktop", "Firefox", "firefox %u", None);
    f.app(
        "org.gnome.TextEditor.desktop",
        "Text Editor",
        "gnome-text-editor",
        None,
    );
    f.process(30, &["firefox"], "/usr/lib/firefox/firefox", ME);
    f.process(31, &["gnome-text-editor"], "/usr/bin/gnome-text-editor", ME);
    let snapshot = f.capture(&[
        window(1, "firefox", "Docs — Mozilla Firefox", Some(30), 0),
        window(2, "org.gnome.TextEditor", "salaires-2026.ods", Some(31), 0),
    ]);
    let titles: Vec<_> = snapshot
        .apps
        .iter()
        .map(|a| (a.desktop_id.as_str(), a.windows[0].title.as_deref()))
        .collect();
    assert_eq!(
        titles,
        [
            ("firefox.desktop", Some("Docs — Mozilla Firefox")),
            ("org.gnome.TextEditor.desktop", None),
        ],
        "a browser needs its titles to find its windows again, an editor does not"
    );
}

#[test]
fn private_windows_are_recognised_in_the_main_languages() {
    let f = Fixture::new();
    f.app("firefox.desktop", "Firefox", "firefox %u", None);
    f.process(30, &["firefox"], "/usr/lib/firefox/firefox", ME);
    let private = [
        "Mozilla Firefox — Privater Modus",
        "Navegación privada de Mozilla Firefox",
        "Navigazione anonima di Mozilla Firefox",
        "Navegação privada do Mozilla Firefox",
        "Mozilla Firefox — Privénavigatie",
        "Mozilla Firefox — Tryb prywatny",
        "Mozilla Firefox — Приватный просмотр",
        "Neuer Tab - Google Chrome (Inkognito)",
        "Nueva pestaña - Google Chrome (Incógnito)",
    ];
    let windows: Vec<_> = private
        .iter()
        .enumerate()
        .map(|(n, title)| window(n as u64 + 1, "firefox", title, Some(30), 0))
        .collect();
    assert!(
        f.capture(&windows).apps.is_empty(),
        "no private window is saved, whatever the language"
    );
}

#[test]
fn tor_browser_and_authenticators_are_never_saved() {
    let f = Fixture::new();
    f.app(
        "org.torproject.torbrowser-launcher.desktop",
        "Tor Browser",
        "torbrowser-launcher %u",
        Some("Tor Browser"),
    );
    f.app(
        "com.belmoussaoui.Authenticator.desktop",
        "Authenticator",
        "authenticator",
        None,
    );
    f.process(40, &["firefox.real"], "/opt/tor-browser/firefox.real", ME);
    f.process(41, &["authenticator"], "/usr/bin/authenticator", ME);
    let snapshot = f.capture(&[
        window(1, "Tor Browser", "Tor Browser", Some(40), 0),
        window(
            2,
            "com.belmoussaoui.Authenticator",
            "Authenticator",
            Some(41),
            0,
        ),
    ]);
    assert!(
        snapshot.apps.is_empty(),
        "every Tor Browser window is private, and one-time codes are secrets"
    );
}
