use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use reborn::desktop::{self, Index};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "reborn-desktop-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("temporary directory");
        Self(path)
    }

    fn apps(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name).join("applications");
        fs::create_dir_all(&dir).expect("applications directory");
        dir
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(dir: &Path, file: &str, body: &str) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().expect("parent")).expect("entry directory");
    fs::write(path, format!("[Desktop Entry]\nType=Application\n{body}\n")).expect("desktop file");
}

fn found_id(index: &Index, names: &[&str], exe: Option<&Path>) -> Option<String> {
    index.find(names, exe).map(|e| e.id.clone())
}

#[test]
fn finds_by_wayland_app_id() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "org.gnome.Nautilus.desktop",
        "Name=Files\nExec=nautilus --new-window %U",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["org.gnome.Nautilus"], None).as_deref(),
        Some("org.gnome.Nautilus.desktop"),
        "an app_id is the desktop file id"
    );
}

#[test]
fn app_id_match_ignores_case() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(&sys, "firefox.desktop", "Name=Firefox\nExec=firefox %u");
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["Firefox"], None).as_deref(),
        Some("firefox.desktop"),
        "X11 classes are often capitalised"
    );
}

#[test]
fn finds_by_startup_wm_class() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "idea.desktop",
        "Name=IntelliJ IDEA\nExec=/opt/idea/bin/idea.sh\nStartupWMClass=jetbrains-idea",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["jetbrains-idea"], None).as_deref(),
        Some("idea.desktop"),
        "StartupWMClass links a window class to its entry"
    );
}

#[test]
fn finds_by_last_part_of_a_reverse_dns_id() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "org.alacritty.Alacritty.desktop",
        "Name=Alacritty\nExec=alacritty",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["Alacritty"], None).as_deref(),
        Some("org.alacritty.Alacritty.desktop"),
        "a class can match the last part of a reverse-DNS id"
    );
}

#[test]
fn finds_by_executable_when_names_do_not_help() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "tool.desktop",
        "Name=Tool\nExec=\"/opt/my tool/bin/toolbin\" --flag %F",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(
            &index,
            &["unrelated"],
            Some(Path::new("/opt/my tool/bin/toolbin"))
        )
        .as_deref(),
        Some("tool.desktop"),
        "the program of Exec matches the running executable"
    );
}

#[test]
fn user_entries_override_system_ones() {
    let tmp = TempDir::new();
    let user = tmp.apps("user");
    let sys = tmp.apps("sys");
    entry(
        &user,
        "kitty.desktop",
        "Name=My Kitty\nExec=kitty --single-instance",
    );
    entry(&sys, "kitty.desktop", "Name=kitty\nExec=kitty");
    let index = Index::load(&[user.clone(), sys]).expect("index");
    let found = index.find(&["kitty"], None).expect("kitty is known");
    assert_eq!(
        found.path,
        user.join("kitty.desktop"),
        "the first directory wins for the same id"
    );
    assert_eq!(
        found.exec, "kitty --single-instance",
        "the user's Exec is the one used"
    );
}

#[test]
fn hidden_entries_and_non_applications_are_ignored() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(&sys, "gone.desktop", "Name=Gone\nExec=gone\nHidden=true");
    fs::write(
        sys.join("site.desktop"),
        "[Desktop Entry]\nType=Link\nName=Site\nURL=https://example.com\n",
    )
    .expect("link entry");
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["gone"], None),
        None,
        "Hidden=true means deleted"
    );
    assert_eq!(
        found_id(&index, &["site"], None),
        None,
        "only applications can be relaunched"
    );
}

#[test]
fn a_hidden_user_entry_hides_the_system_one() {
    let tmp = TempDir::new();
    let user = tmp.apps("user");
    let sys = tmp.apps("sys");
    entry(
        &user,
        "spotify.desktop",
        "Name=Spotify\nExec=spotify\nHidden=true",
    );
    entry(&sys, "spotify.desktop", "Name=Spotify\nExec=spotify");
    let index = Index::load(&[user, sys]).expect("index");
    assert_eq!(
        found_id(&index, &["spotify"], None),
        None,
        "the user removed this application"
    );
}

#[test]
fn subdirectories_give_dashed_ids() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "kde/org.kde.konsole.desktop",
        "Name=Konsole\nExec=konsole",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        found_id(&index, &["kde-org.kde.konsole"], None).as_deref(),
        Some("kde-org.kde.konsole.desktop"),
        "kde/x.desktop has the id kde-x.desktop"
    );
}

#[test]
fn only_the_main_group_is_read() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    fs::write(
        sys.join("editor.desktop"),
        "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor %F\n\n[Desktop Action new-window]\nName=New Window\nExec=editor --new-window\n",
    )
    .expect("entry with an action");
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        index.find(&["editor"], None).expect("found").exec,
        "editor %F",
        "actions do not override the main Exec"
    );
}

#[test]
fn unknown_windows_find_nothing_and_missing_directories_are_skipped() {
    let tmp = TempDir::new();
    let index = Index::load(&[tmp.0.join("nowhere")]).expect("a missing directory is not an error");
    assert_eq!(
        found_id(&index, &["anything"], Some(Path::new("/usr/bin/anything"))),
        None,
        "nothing installed, nothing found"
    );
}

#[test]
fn an_entry_that_cannot_be_read_does_not_hide_the_others() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(&sys, "private.desktop", "Name=Private\nExec=private");
    fs::set_permissions(sys.join("private.desktop"), Permissions::from_mode(0o000))
        .expect("unreadable entry");
    symlink(tmp.0.join("gone"), sys.join("dangling.desktop")).expect("dangling link");
    fs::write(
        sys.join("latin1.desktop"),
        b"[Desktop Entry]\nType=Application\nName=\xe9diteur\nExec=latin1\n",
    )
    .expect("entry in Latin-1");
    entry(&sys, "readable.desktop", "Name=Readable\nExec=readable");
    let index = Index::load(&[sys]).expect("one bad entry is not the end of the index");
    assert_eq!(
        found_id(&index, &["readable"], None).as_deref(),
        Some("readable.desktop")
    );
    assert_eq!(found_id(&index, &["dangling"], None), None);
    assert_eq!(found_id(&index, &["latin1"], None), None);
}

#[test]
fn data_dirs_follow_the_xdg_defaults() {
    assert_eq!(
        desktop::data_dirs(Some("/home/ash"), None, None),
        vec![
            PathBuf::from("/home/ash/.local/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/usr/share/applications"),
        ],
        "XDG defaults when nothing is set"
    );
}

#[test]
fn data_dirs_use_the_xdg_variables() {
    assert_eq!(
        desktop::data_dirs(
            Some("/home/ash"),
            Some("/data/me"),
            Some("/var/lib/flatpak/exports/share::/usr/share")
        ),
        vec![
            PathBuf::from("/data/me/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            PathBuf::from("/usr/share/applications"),
        ],
        "XDG_DATA_HOME first, then each XDG_DATA_DIRS entry, empty ones skipped"
    );
    assert_eq!(
        desktop::data_dirs(None, Some(""), Some("")),
        vec![
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/usr/share/applications")
        ],
        "empty variables fall back to the defaults; no home means no user directory"
    );
}

#[test]
fn the_command_drops_field_codes_and_keeps_quoted_arguments() {
    let tmp = TempDir::new();
    let sys = tmp.apps("sys");
    entry(
        &sys,
        "code.desktop",
        "Name=Code\nExec=\"/opt/my code/code\" --new-window %F --icon=%i 100%%",
    );
    entry(
        &sys,
        "browser.desktop",
        "Name=Browser\nExec=env GDK_BACKEND=x11 browser --url=%u %U",
    );
    let index = Index::load(&[sys]).expect("index");
    assert_eq!(
        index.get("code.desktop").expect("installed").command(),
        vec!["/opt/my code/code", "--new-window", "--icon=", "100%"],
        "no file, URL or icon is passed; %% is a percent sign"
    );
    assert_eq!(
        index.get("browser.desktop").expect("installed").command(),
        vec!["env", "GDK_BACKEND=x11", "browser", "--url="],
        "field codes inside an argument are removed too"
    );
    assert!(
        index.get("missing.desktop").is_none(),
        "an uninstalled application is not found"
    );
}
