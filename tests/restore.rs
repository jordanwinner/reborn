use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use reborn::desktop::Index;
use reborn::restore::{self, Assigner, Journal, Launch, Skipped};
use reborn::screen::{Geometry, Monitor, Placement};
use reborn::session::Previous;
use reborn::snapshot::{App, FORMAT_VERSION, SavedWindow, Snapshot};
use reborn::x11::Window;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "reborn-restore-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(path.join("applications")).expect("temporary directory");
        Self(path)
    }

    fn app(&self, id: &str, exec: &str) {
        fs::write(
            self.0.join("applications").join(id),
            format!("[Desktop Entry]\nType=Application\nName={id}\nExec={exec}\n"),
        )
        .expect("desktop entry");
    }

    fn index(&self) -> Index {
        Index::load(&[self.0.join("applications")]).expect("index")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rect(x: i32, y: i32, width: u32, height: u32) -> Geometry {
    Geometry {
        x,
        y,
        width,
        height,
    }
}

fn monitor(name: &str, area: Geometry) -> Monitor {
    Monitor {
        name: name.into(),
        area,
        primary: name == "eDP-1",
    }
}

fn placed(geometry: Geometry) -> Placement {
    Placement {
        geometry,
        desktop: Some(1),
        maximized: false,
    }
}

fn saved_app(id: &str, cwd: &Path, windows: &[(&str, Geometry)]) -> App {
    App {
        desktop_id: id.into(),
        name: id.into(),
        cwd: cwd.to_path_buf(),
        folders: Vec::new(),
        windows: windows
            .iter()
            .map(|(monitor, geometry)| SavedWindow {
                title: None,
                monitor: Some((*monitor).into()),
                placement: placed(*geometry),
            })
            .collect(),
    }
}

fn snapshot(apps: Vec<App>) -> Snapshot {
    Snapshot {
        version: FORMAT_VERSION,
        taken_at: 0,
        monitors: vec![
            monitor("eDP-1", rect(0, 0, 1920, 1080)),
            monitor("HDMI-1", rect(1920, 0, 1920, 1080)),
        ],
        apps,
    }
}

#[test]
fn applications_are_relaunched_from_their_installed_entry_only() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty --single-instance %F");
    let plan = restore::plan(
        &snapshot(vec![saved_app(
            "kitty.desktop",
            &tmp.0,
            &[("eDP-1", rect(10, 20, 800, 600))],
        )]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    assert_eq!(
        plan.launches,
        vec![Launch {
            desktop_id: "kitty.desktop".into(),
            name: "kitty.desktop".into(),
            command: vec!["kitty".into(), "--single-instance".into()],
            cwd: Some(tmp.0.clone()),
            titles: vec![None],
            windows: vec![placed(rect(10, 20, 800, 600))],
        }],
        "the Exec of the entry, never the saved arguments"
    );
    assert!(plan.skipped.is_empty(), "nothing skipped");
}

#[test]
fn windows_come_back_on_a_visible_screen() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty");
    let plan = restore::plan(
        &snapshot(vec![saved_app(
            "kitty.desktop",
            &tmp.0,
            &[("HDMI-1", rect(2000, 100, 800, 600))],
        )]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    assert_eq!(
        plan.launches[0].windows,
        vec![placed(rect(80, 100, 800, 600))],
        "the external screen is gone"
    );
}

#[test]
fn a_missing_working_directory_is_not_used() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty");
    let plan = restore::plan(
        &snapshot(vec![saved_app(
            "kitty.desktop",
            Path::new("/nonexistent/dir"),
            &[],
        )]),
        &tmp.index(),
        &[],
        &[],
    );
    assert_eq!(
        plan.launches[0].cwd, None,
        "start in the home directory instead"
    );
}

#[test]
fn uninstalled_and_quarantined_applications_are_skipped() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty");
    tmp.app("crashy.desktop", "crashy");
    let plan = restore::plan(
        &snapshot(vec![
            saved_app("gone.desktop", &tmp.0, &[]),
            saved_app("crashy.desktop", &tmp.0, &[]),
            saved_app("kitty.desktop", &tmp.0, &[]),
        ]),
        &tmp.index(),
        &[],
        &["crashy.desktop".to_string()],
    );
    let launched: Vec<_> = plan
        .launches
        .iter()
        .map(|l| l.desktop_id.as_str())
        .collect();
    assert_eq!(
        launched,
        ["kitty.desktop"],
        "only what is installed and trusted"
    );
    assert_eq!(
        plan.skipped,
        vec![
            Skipped::NotInstalled("gone.desktop".into()),
            Skipped::Quarantined("crashy.desktop".into())
        ],
        "and the user can be told why"
    );
}

fn journal(started_at: u64, launched: &[&str]) -> Journal {
    Journal {
        session_started_at: started_at,
        launched: launched.iter().map(|s| (*s).to_string()).collect(),
    }
}

#[test]
fn a_crash_soon_after_a_restore_points_at_the_last_application_launched() {
    let previous = Previous::Interrupted {
        started_at: 1000,
        alive_at: 1060,
    };
    assert_eq!(
        restore::suspect(
            previous,
            Some(&journal(1000, &["kitty.desktop", "crashy.desktop"]))
        ),
        Some("crashy.desktop"),
        "the machine went down a minute after crashy was started"
    );
}

#[test]
fn other_interruptions_accuse_nobody() {
    let j = journal(1000, &["kitty.desktop", "crashy.desktop"]);
    let cases = [
        (
            Previous::Interrupted {
                started_at: 1000,
                alive_at: 5000,
            },
            Some(&j),
            "a crash hours later is not the restore's fault",
        ),
        (
            Previous::Interrupted {
                started_at: 2000,
                alive_at: 2010,
            },
            Some(&j),
            "the journal is from an older session",
        ),
        (
            Previous::Interrupted {
                started_at: 1000,
                alive_at: 1010,
            },
            None,
            "nothing was restored",
        ),
        (Previous::Clean, Some(&j), "a clean shutdown"),
        (
            Previous::StillRunning,
            Some(&j),
            "the session is still open",
        ),
    ];
    for (previous, journal, why) in cases {
        assert_eq!(restore::suspect(previous, journal), None, "{why}");
    }
    let empty = journal(1000, &[]);
    assert_eq!(
        restore::suspect(
            Previous::Interrupted {
                started_at: 1000,
                alive_at: 1010
            },
            Some(&empty)
        ),
        None,
        "nothing was launched yet"
    );
}

#[test]
fn the_journal_and_the_quarantine_are_kept_on_disk() {
    let tmp = TempDir::new();
    let path = tmp.0.join("restore.json");
    assert_eq!(Journal::load(&path), None, "no journal yet");
    let j = journal(1000, &["kitty.desktop"]);
    j.save(&path).expect("saved");
    assert_eq!(Journal::load(&path), Some(j), "read back");

    let quarantine = tmp.0.join("quarantine.json");
    assert!(
        restore::load_quarantine(&quarantine).is_empty(),
        "nobody quarantined yet"
    );
    restore::quarantine(&quarantine, "crashy.desktop").expect("added");
    restore::quarantine(&quarantine, "crashy.desktop").expect("added twice");
    assert_eq!(
        restore::load_quarantine(&quarantine),
        vec!["crashy.desktop"],
        "kept once"
    );
}

fn window(id: u64, class: &str) -> Window {
    Window {
        id,
        instance: None,
        class: Some(class.into()),
        title: None,
        pid: None,
        desktop: None,
        geometry: rect(0, 0, 100, 100),
        maximized: false,
    }
}

#[test]
fn a_window_already_in_its_place_is_left_alone() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty");
    let index = tmp.index();
    let launches = vec![Launch {
        desktop_id: "kitty.desktop".into(),
        name: "kitty".into(),
        command: vec!["kitty".into()],
        cwd: None,
        titles: Vec::new(),
        windows: vec![placed(rect(0, 0, 100, 100)), placed(rect(2, 2, 20, 20))],
    }];
    let mut assigner = Assigner::new(&launches, &HashSet::new());
    let home = Window {
        desktop: Some(1),
        ..window(7, "kitty")
    };
    assert_eq!(
        assigner.assign(std::slice::from_ref(&home), &index),
        vec![],
        "the app or the compositor put it back itself: moving it again would only fight them"
    );
    assert!(
        !assigner.done(),
        "its place is taken, the other one is still awaited"
    );
    assert_eq!(
        assigner.assign(&[home, window(8, "kitty")], &index),
        vec![(8, placed(rect(2, 2, 20, 20)))]
    );
    assert!(assigner.done());
}

#[test]
fn new_windows_get_the_saved_places_of_their_application_in_order() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty");
    let index = tmp.index();
    let launches = vec![Launch {
        desktop_id: "kitty.desktop".into(),
        name: "kitty".into(),
        command: vec!["kitty".into()],
        cwd: None,
        titles: Vec::new(),
        windows: vec![placed(rect(1, 1, 10, 10)), placed(rect(2, 2, 20, 20))],
    }];
    let mut assigner = Assigner::new(&launches, &HashSet::from([1]));
    assert!(!assigner.done(), "two windows to place");

    let first = assigner.assign(
        &[window(1, "kitty"), window(2, "kitty"), window(3, "Other")],
        &index,
    );
    assert_eq!(
        first,
        vec![(2, placed(rect(1, 1, 10, 10)))],
        "old and unknown windows are left alone"
    );

    let second = assigner.assign(
        &[
            window(1, "kitty"),
            window(2, "kitty"),
            window(4, "kitty"),
            window(5, "kitty"),
        ],
        &index,
    );
    assert_eq!(
        second,
        vec![(4, placed(rect(2, 2, 20, 20)))],
        "each window once, extra windows untouched"
    );
    assert!(assigner.done(), "everything placed");
}

#[test]
fn a_launch_runs_the_command_in_its_directory_without_waiting() {
    let tmp = TempDir::new();
    let out = tmp.0.join("pwd.txt");
    let launch = Launch {
        desktop_id: "probe.desktop".into(),
        name: "probe".into(),
        command: vec![
            "sh".into(),
            "-c".into(),
            // Written aside then renamed, so that the file never shows up empty.
            format!(
                "sleep 0.3; pwd > '{0}.part'; mv '{0}.part' '{0}'",
                out.display()
            ),
        ],
        cwd: Some(tmp.0.clone()),
        titles: Vec::new(),
        windows: vec![],
    };
    let started = Instant::now();
    restore::launch(&launch).expect("started");
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "reborn does not wait for the application"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !out.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let pwd = fs::read_to_string(&out).expect("the command ran");
    assert_eq!(
        Path::new(pwd.trim()),
        tmp.0.canonicalize().expect("canonical"),
        "in the saved directory"
    );
}

#[test]
fn a_missing_program_is_an_error() {
    let launch = Launch {
        desktop_id: "gone.desktop".into(),
        name: "gone".into(),
        command: vec!["/nonexistent/program".into()],
        cwd: None,
        titles: Vec::new(),
        windows: vec![],
    };
    assert!(restore::launch(&launch).is_err(), "reported, not ignored");
}

#[test]
fn a_terminal_comes_back_once_per_window_each_in_its_folder() {
    let tmp = TempDir::new();
    tmp.app("kitty.desktop", "kitty --single-instance %F");
    tmp.app("org.gnome.Terminal.desktop", "gnome-terminal");
    let (code, notes) = (tmp.0.join("code"), tmp.0.join("notes"));
    fs::create_dir_all(&code).expect("code");
    fs::create_dir_all(&notes).expect("notes");
    let three = [
        ("eDP-1", rect(0, 0, 800, 600)),
        ("eDP-1", rect(100, 0, 800, 600)),
        ("eDP-1", rect(200, 0, 800, 600)),
    ];
    let kitty = App {
        folders: vec![code.clone(), tmp.0.join("gone"), notes.clone()],
        ..saved_app("kitty.desktop", &tmp.0, &three)
    };
    let gnome = App {
        folders: vec![notes.clone()],
        ..saved_app("org.gnome.Terminal.desktop", &tmp.0, &three[..1])
    };
    let plan = restore::plan(
        &snapshot(vec![kitty, gnome]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    let commands: Vec<(Vec<String>, usize)> = plan
        .launches
        .iter()
        .map(|l| (l.command.clone(), l.windows.len()))
        .collect();
    let with = |args: &[&str]| args.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        commands,
        [
            (
                with(&[
                    "kitty",
                    "--single-instance",
                    &format!("--directory={}", code.display())
                ]),
                1
            ),
            (with(&["kitty", "--single-instance"]), 1),
            (
                with(&[
                    "kitty",
                    "--single-instance",
                    &format!("--directory={}", notes.display())
                ]),
                1
            ),
            (
                with(&[
                    "gnome-terminal",
                    &format!("--working-directory={}", notes.display())
                ]),
                1
            ),
        ],
        "one launch per window; a folder that is gone is not asked for"
    );
    assert_eq!(plan.launches[1].windows, [placed(rect(100, 0, 800, 600))]);
}

#[test]
fn mate_terminal_comes_back_in_its_folder() {
    let tmp = TempDir::new();
    tmp.app("mate-terminal.desktop", "mate-terminal");
    let work = tmp.0.join("work");
    fs::create_dir_all(&work).expect("work");
    let mate = App {
        folders: vec![work.clone()],
        ..saved_app(
            "mate-terminal.desktop",
            &tmp.0,
            &[("eDP-1", rect(0, 0, 800, 600))],
        )
    };
    let plan = restore::plan(
        &snapshot(vec![mate]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    assert_eq!(plan.launches.len(), 1);
    assert_eq!(
        plan.launches[0].command,
        vec![
            "mate-terminal".to_string(),
            format!("--working-directory={}", work.display()),
        ],
        "mate-terminal opens in the saved shell folder"
    );
}

#[test]
fn qterminal_comes_back_once_per_window_each_in_its_folder() {
    let tmp = TempDir::new();
    tmp.app("qterminal.desktop", "qterminal");
    tmp.app("qterminal-drop.desktop", "qterminal --drop");
    let (code, notes) = (tmp.0.join("my code"), tmp.0.join("notes"));
    fs::create_dir_all(&code).expect("code");
    fs::create_dir_all(&notes).expect("notes");
    let qterminal = App {
        folders: vec![code.clone(), notes.clone()],
        ..saved_app(
            "qterminal.desktop",
            &tmp.0,
            &[
                ("eDP-1", rect(0, 0, 800, 600)),
                ("eDP-1", rect(900, 0, 800, 600)),
            ],
        )
    };
    let plan = restore::plan(
        &snapshot(vec![qterminal]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    let commands: Vec<Vec<String>> = plan.launches.iter().map(|l| l.command.clone()).collect();
    let opened_in = |folder: &std::path::Path| {
        vec![
            "qterminal".to_string(),
            format!("--workdir={}", folder.display()),
        ]
    };
    assert_eq!(commands, [opened_in(&code), opened_in(&notes)]);
}

const PROJECT_A: &str = "main.rs — alpha — Visual Studio Code";
const PROJECT_B: &str = "notes.md — beta — Visual Studio Code";

fn titled(id: u64, class: &str, title: &str) -> Window {
    Window {
        title: Some(title.into()),
        ..window(id, class)
    }
}

#[test]
fn an_editor_that_reopens_its_folders_is_started_once_without_paths() {
    let tmp = TempDir::new();
    tmp.app("code.desktop", "/usr/share/code/code %F");
    let mut vscode = saved_app(
        "code.desktop",
        &tmp.0,
        &[
            ("eDP-1", rect(0, 0, 800, 600)),
            ("eDP-1", rect(900, 0, 800, 600)),
        ],
    );
    vscode.windows[0].title = Some(PROJECT_A.into());
    vscode.windows[1].title = Some(PROJECT_B.into());
    let plan = restore::plan(
        &snapshot(vec![vscode]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    assert_eq!(plan.launches.len(), 1, "one start reopens every folder");
    let launch = &plan.launches[0];
    assert_eq!(
        launch.command,
        ["/usr/share/code/code"],
        "a path would make it open that path instead of its last session"
    );
    assert_eq!(
        launch.titles,
        [Some(PROJECT_A.into()), Some(PROJECT_B.into())]
    );
}

#[test]
fn an_editor_window_gets_the_place_of_the_window_with_its_title() {
    let tmp = TempDir::new();
    tmp.app("code.desktop", "/usr/share/code/code %F");
    let index = tmp.index();
    let launches = vec![Launch {
        desktop_id: "code.desktop".into(),
        name: "Visual Studio Code".into(),
        command: vec!["/usr/share/code/code".into()],
        cwd: None,
        titles: vec![Some(PROJECT_A.into()), Some(PROJECT_B.into())],
        windows: vec![placed(rect(0, 0, 800, 600)), placed(rect(900, 0, 800, 600))],
    }];
    let mut assigner = Assigner::new(&launches, &HashSet::new());
    assert_eq!(
        assigner.assign(&[titled(1, "code", "Visual Studio Code")], &index),
        vec![],
        "still loading: which folder it shows is not known yet"
    );
    assert_eq!(
        assigner.assign(
            &[
                titled(1, "code", "Visual Studio Code"),
                titled(2, "code", PROJECT_B)
            ],
            &index
        ),
        vec![(2, placed(rect(900, 0, 800, 600)))],
        "the editor reopens its windows in its own order"
    );
    assert_eq!(
        assigner.assign(
            &[titled(1, "code", PROJECT_A), titled(2, "code", PROJECT_B)],
            &index
        ),
        vec![(1, placed(rect(0, 0, 800, 600)))]
    );
    assert!(assigner.done());
}

#[test]
fn an_editor_window_with_no_saved_title_is_left_where_the_editor_put_it() {
    let tmp = TempDir::new();
    tmp.app("code.desktop", "/usr/share/code/code %F");
    let index = tmp.index();
    let launches = vec![Launch {
        desktop_id: "code.desktop".into(),
        name: "Visual Studio Code".into(),
        command: vec!["/usr/share/code/code".into()],
        cwd: None,
        titles: vec![Some(PROJECT_A.into()), None],
        windows: vec![placed(rect(0, 0, 800, 600)), placed(rect(900, 0, 800, 600))],
    }];
    let mut assigner = Assigner::new(&launches, &HashSet::new());
    assert_eq!(
        assigner.assign(
            &[titled(3, "code", "untitled — Visual Studio Code")],
            &index
        ),
        vec![],
        "never given another window's place by order: the editor knows where it was"
    );
    assert!(!assigner.done(), "the window of alpha is still awaited");
    assert_eq!(
        assigner.assign(&[titled(4, "code", PROJECT_A)], &index),
        vec![(4, placed(rect(0, 0, 800, 600)))]
    );
    assert!(
        assigner.done(),
        "a window with no title to match is not awaited"
    );
}

#[test]
fn a_browser_is_started_once_without_a_page_and_its_windows_found_by_title() {
    let tmp = TempDir::new();
    tmp.app("firefox.desktop", "firefox %u");
    let mut firefox = saved_app(
        "firefox.desktop",
        &tmp.0,
        &[
            ("eDP-1", rect(0, 0, 800, 600)),
            ("eDP-1", rect(900, 0, 800, 600)),
        ],
    );
    firefox.windows[0].title = Some("Mail — Mozilla Firefox".into());
    firefox.windows[1].title = Some("News — Mozilla Firefox".into());
    let index = tmp.index();
    let plan = restore::plan(
        &snapshot(vec![firefox]),
        &index,
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    assert_eq!(
        plan.launches.len(),
        1,
        "a second start would open a second session"
    );
    assert_eq!(
        plan.launches[0].command,
        ["firefox"],
        "no page to open: the browser brings back its own tabs"
    );
    let mut assigner = Assigner::new(&plan.launches, &HashSet::new());
    assert_eq!(
        assigner.assign(&[titled(5, "firefox", "News — Mozilla Firefox")], &index),
        vec![(5, placed(rect(900, 0, 800, 600)))]
    );
}

#[test]
fn a_journal_or_quarantine_that_is_a_link_or_too_big_is_not_read() {
    let tmp = TempDir::new();
    let planted = tmp.0.join("planted.json");
    journal(1000, &["kitty.desktop"])
        .save(&planted)
        .expect("saved");
    let path = tmp.0.join("restore.json");
    std::os::unix::fs::symlink(&planted, &path).expect("link");
    assert_eq!(Journal::load(&path), None, "a link is never followed");

    let quarantine = tmp.0.join("quarantine.json");
    let huge: Vec<String> = (0..10_000).map(|n| format!("app-{n}.desktop")).collect();
    fs::write(&quarantine, serde_json::to_vec(&huge).expect("JSON")).expect("written");
    assert!(
        restore::load_quarantine(&quarantine).is_empty(),
        "a quarantine list over 64 KiB is not one reborn wrote"
    );
}

#[test]
fn an_absurd_workspace_number_is_not_restored() {
    let tmp = TempDir::new();
    tmp.app("org.gnome.Nautilus.desktop", "nautilus --new-window");
    let mut app = saved_app(
        "org.gnome.Nautilus.desktop",
        &tmp.0,
        &[
            ("eDP-1", rect(10, 20, 800, 600)),
            ("eDP-1", rect(10, 20, 800, 600)),
        ],
    );
    app.windows[0].placement.desktop = Some(4_000_000_000);
    app.windows[1].placement.desktop = Some(restore::MAX_DESKTOPS - 1);
    let plan = restore::plan(
        &snapshot(vec![app]),
        &tmp.index(),
        &[monitor("eDP-1", rect(0, 0, 1920, 1080))],
        &[],
    );
    let desktops: Vec<_> = plan.launches[0].windows.iter().map(|w| w.desktop).collect();
    assert_eq!(
        desktops,
        [None, Some(restore::MAX_DESKTOPS - 1)],
        "a damaged or forged snapshot cannot make the compositor create billions of workspaces"
    );
}
