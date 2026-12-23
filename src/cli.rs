use std::collections::HashSet;
use std::fmt::Display;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::backend::{self, Compositor, WindowSystem};
use crate::banner;
use crate::capture::capture;
use crate::debounce::{self, Debounce};
use crate::desktop::{self, Index};
use crate::restore::{self, Assigner, Journal, Launch, Skipped};
use crate::session::{self, Previous, Session};
use crate::snapshot::Snapshot;
use crate::store::Store;
use crate::update::{self, Package};
use crate::wlroots;

const USAGE: &str = "Usage: reborn <command>

Bring your Linux session back after any crash, power cut or forced shutdown.

Commands:
  daemon               watch the session, and restore it first if the last one was cut off
  status               show the session, the last snapshot and the quarantine
  list                 list the applications of the last snapshot
  restore [--dry-run]  restore the last snapshot now, or only show what would happen
  forget               erase the snapshots, the restore journal and the quarantine
  end                  mark the session as ended properly, at logout or shutdown
  update [--once | --on | --off]
                       update reborn if there is a newer version, after asking;
                       --on asks by itself in the first terminal after each start of the
                       machine (--once is what that terminal runs), --off no longer does
  banner               show the REBORN banner

Options:
  -h, --help     show this help
  -V, --version  show the version
";

const KEEP: usize = 5;
const QUIET: Duration = Duration::from_secs(2);
const MAX_WAIT: Duration = Duration::from_secs(10);
const STAGGER: Duration = Duration::from_secs(1);
const PLACE_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(200);
const PROC: &str = "/proc";
const ROOT: u32 = 0;

struct Paths {
    lock: PathBuf,
    welcomed: PathBuf,
    asked: PathBuf,
    snapshots: PathBuf,
    marker: PathBuf,
    journal: PathBuf,
    quarantine: PathBuf,
    data_dirs: Vec<PathBuf>,
    compositors: Vec<Compositor>,
}

impl Paths {
    fn from_env() -> Result<Self, String> {
        let var = |key: &str| std::env::var(key).ok().filter(|v: &String| !v.is_empty());
        let home = var("HOME");
        let state = match var("XDG_STATE_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => Path::new(home.as_deref().ok_or("HOME is not set")?).join(".local/state"),
        }
        .join("reborn");
        Ok(Self {
            lock: state.join("daemon.lock"),
            welcomed: state.join("welcomed"),
            asked: state.join("asked"),
            snapshots: state.join("snapshots"),
            marker: state.join("session.json"),
            journal: state.join("restore.json"),
            quarantine: state.join("quarantine.json"),
            data_dirs: desktop::data_dirs(
                home.as_deref(),
                var("XDG_DATA_HOME").as_deref(),
                var("XDG_DATA_DIRS").as_deref(),
            ),
            compositors: compositors(&var),
        })
    }

    /// The Wayland socket of the session, if it is one.
    fn wayland(&self) -> Option<&Path> {
        self.compositors
            .iter()
            .find_map(|compositor| match compositor {
                Compositor::Wlroots { socket, .. } => Some(socket.as_path()),
                _ => None,
            })
    }

    fn window_system(&self) -> Result<Box<dyn WindowSystem>, String> {
        backend::connect(&self.compositors, None).map_err(text)
    }

    fn store(&self) -> Store {
        Store::new(&self.snapshots, KEEP)
    }

    fn latest(&self) -> Result<Option<Snapshot>, String> {
        self.store()
            .latest()
            .map_err(text)?
            .map(|bytes| Snapshot::from_json(&bytes).map_err(text))
            .transpose()
    }

    fn index(&self) -> Result<Index, String> {
        Index::load(&self.data_dirs).map_err(text)
    }
}

/// The compositors the session environment points to, in the order they are tried.
fn compositors(var: &dyn Fn(&str) -> Option<String>) -> Vec<Compositor> {
    let mut found = Vec::new();
    if let Some(socket) = var("SWAYSOCK") {
        found.push(Compositor::Sway(socket.into()));
    }
    let runtime = var("XDG_RUNTIME_DIR").map(PathBuf::from);
    if let Some(signature) = var("HYPRLAND_INSTANCE_SIGNATURE") {
        if let Some(runtime) = &runtime {
            found.push(Compositor::Hyprland(runtime.join("hypr").join(&signature)));
        }
    }
    let desktop = |name: &str| {
        var("XDG_CURRENT_DESKTOP").is_some_and(|desktops| desktops.split(':').any(|d| d == name))
    };
    let bus = var("DBUS_SESSION_BUS_ADDRESS").or_else(|| {
        let socket = runtime.as_ref()?.join("bus");
        Some(format!("unix:path={}", socket.display()))
    });
    if let (true, Some(bus)) = (desktop("GNOME"), &bus) {
        found.push(Compositor::Gnome { bus: bus.clone() });
    }
    if let (true, Some(_), Some(bus), Some(runtime)) =
        (desktop("KDE"), var("WAYLAND_DISPLAY"), &bus, &runtime)
    {
        found.push(Compositor::KWin {
            bus: bus.clone(),
            service: "org.kde.KWin".into(),
            scripts: runtime.join("reborn"),
        });
    }
    if let (Some(display), Some(runtime)) = (var("WAYLAND_DISPLAY"), &runtime) {
        found.push(Compositor::Wlroots {
            socket: runtime.join(display),
            proc_root: PathBuf::from("/proc"),
        });
    }
    found
}

/// Runs the command line `args` (without the program name) and returns the exit code.
pub fn main(args: &[String]) -> ExitCode {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if crate::process::current_user().is_ok_and(|user| user == ROOT) {
        if matches!(
            args.as_slice(),
            [] | ["--version" | "-V" | "--help" | "-h" | "banner"]
        ) {
            return run(&args);
        }
        eprintln!("reborn: never run as root; reborn saves and restores the session of a user");
        return ExitCode::FAILURE;
    }
    if !matches!(args.first(), Some(&("daemon" | "banner" | "update"))) {
        if let Ok(paths) = Paths::from_env() {
            banner::welcome(&paths.welcomed);
        }
    }
    run(&args)
}

/// Runs the command `args`, without the welcome banner.
fn run(args: &[&str]) -> ExitCode {
    let result = match args {
        ["--version" | "-V"] => {
            println!("reborn {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [] | ["--help" | "-h"] => {
            print!("{USAGE}");
            Ok(())
        }
        ["banner"] => {
            print!("{}", banner::render(banner::wants_color()));
            Ok(())
        }
        ["daemon"] => Paths::from_env().and_then(|p| daemon(&p)),
        ["status"] => Paths::from_env().and_then(|p| status(&p)),
        ["list"] => Paths::from_env().and_then(|p| list(&p)),
        ["restore"] => Paths::from_env().and_then(|p| restore_now(&p)),
        ["restore", "--dry-run"] => Paths::from_env().and_then(|p| dry_run(&p)),
        ["forget"] => Paths::from_env().and_then(|p| forget(&p)),
        ["end"] => Paths::from_env().and_then(|p| end(&p)),
        ["update"] => update_now(),
        ["update", "--once"] => Paths::from_env().and_then(|p| update_once(&p)),
        ["update", "--on"] => ask_at_start(true),
        ["update", "--off"] => ask_at_start(false),
        _ => {
            eprint!("reborn: unknown argument: {}\n\n{USAGE}", args.join(" "));
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("reborn: {e}");
            ExitCode::FAILURE
        }
    }
}

fn status(paths: &Paths) -> Result<(), String> {
    let session = match Session::new(&paths.marker).previous(&session::boot_id().map_err(text)?) {
        Previous::Unknown => "not started",
        Previous::Clean => "ended properly",
        Previous::StillRunning => "running",
        Previous::Interrupted { .. } => "interrupted, it will be restored at the next start",
    };
    println!("session: {session}");
    match paths.latest()? {
        None => println!("snapshot: no snapshot yet"),
        Some(snapshot) => println!(
            "snapshot: {} applications, {} windows, saved {} ago",
            snapshot.apps.len(),
            snapshot.apps.iter().map(|a| a.windows.len()).sum::<usize>(),
            age(now().saturating_sub(snapshot.taken_at)),
        ),
    }
    let quarantined = restore::load_quarantine(&paths.quarantine);
    if quarantined.is_empty() {
        println!("quarantine: none");
    } else {
        println!("quarantine: {}", quarantined.join(", "));
    }
    let sessions = match paths.wayland().map(wlroots::session_management) {
        None => "not a Wayland session".to_owned(),
        Some(Ok(Some(protocol))) => format!(
            "offered by the compositor ({protocol}); the apps that support it put their windows \
             back themselves"
        ),
        Some(Ok(None)) => "not offered by the compositor".to_owned(),
        Some(Err(e)) => format!("unknown, the compositor cannot be reached: {e}"),
    };
    println!("session management: {sessions}");
    Ok(())
}

fn list(paths: &Paths) -> Result<(), String> {
    let Some(snapshot) = paths.latest()? else {
        println!("no snapshot yet");
        return Ok(());
    };
    for app in &snapshot.apps {
        println!(
            "{} ({}): {}",
            escape_controls(&app.name),
            escape_controls(&app.desktop_id),
            count(app.windows.len(), "window")
        );
        println!("  {}", escape_controls(&app.cwd.display().to_string()));
    }
    Ok(())
}

fn dry_run(paths: &Paths) -> Result<(), String> {
    let Some(snapshot) = paths.latest()? else {
        println!("no snapshot yet");
        return Ok(());
    };
    let monitors = paths
        .window_system()
        .and_then(|system| system.monitors().map_err(text))
        .unwrap_or_else(|_| snapshot.monitors.clone());
    let plan = restore::plan(
        &snapshot,
        &paths.index()?,
        &monitors,
        &restore::load_quarantine(&paths.quarantine),
    );
    for launch in &plan.launches {
        println!(
            "would start: {}: {} in {}, {}",
            escape_controls(&launch.name),
            escape_controls(&shell_words(&launch.command)),
            launch.cwd.as_deref().map_or_else(
                || "the home directory".into(),
                |d| escape_controls(&d.display().to_string())
            ),
            count(launch.windows.len(), "window"),
        );
    }
    for skipped in &plan.skipped {
        println!("skipped: {}", escape_controls(&describe(skipped)));
    }
    Ok(())
}

fn forget(paths: &Paths) -> Result<(), String> {
    let forgotten = paths.store().clear().map_err(text)?;
    for file in [&paths.journal, &paths.quarantine] {
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(text(e)),
            _ => {}
        }
    }
    println!(
        "forgot {}, the restore journal and the quarantine",
        count(forgotten, "snapshot")
    );
    Ok(())
}

fn end(paths: &Paths) -> Result<(), String> {
    Session::new(&paths.marker).end().map_err(text)
}

fn update_now() -> Result<(), String> {
    let package = Package::find()
        .ok_or("neither APT nor DNF installed reborn: update it the way you installed it")?;
    if !package.offer().map_err(text)? {
        println!("no newer version of reborn is known to the package manager");
    }
    Ok(())
}

/// Offers an update in the first terminal opened since the machine started. The others,
/// even those reborn brings back at the same moment, stay silent.
fn update_once(paths: &Paths) -> Result<(), String> {
    if !update::in_terminal() {
        return Ok(());
    }
    let boot = session::boot_id().map_err(text)?;
    let Some(asking) = lock(&paths.asked).map_err(text)? else {
        return Ok(());
    };
    if fs::read_to_string(&paths.asked).is_ok_and(|asked| asked == boot) {
        return Ok(());
    }
    fs::write(&paths.asked, boot).map_err(text)?;
    drop(asking);
    if let Some(package) = Package::find() {
        package.offer().map_err(text)?;
    }
    Ok(())
}

fn ask_at_start(on: bool) -> Result<(), String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let shell = std::env::var("SHELL").unwrap_or_default();
    let zdotdir = std::env::var_os("ZDOTDIR").map(PathBuf::from);
    let file = update::shell_file(&shell, Path::new(&home), zdotdir.as_deref())?;
    update::ask_at_start(&file, on).map_err(text)?;
    if on {
        println!(
            "The first terminal after each start of the machine will offer the updates of reborn \
             (one line added to {}). To stop: reborn update --off",
            file.display()
        );
    } else {
        println!("Terminals no longer offer the updates of reborn.");
    }
    Ok(())
}

fn restore_now(paths: &Paths) -> Result<(), String> {
    restore_session(paths, &*paths.window_system()?, now())
}

/// Takes the lock held by the daemon of the user while it runs, if no other daemon holds it.
fn lock(path: &Path) -> io::Result<Option<fs::File>> {
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let file = fs::File::from(
        rustix::fs::open(
            path,
            rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::from_raw_mode(0o600),
        )
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?,
    );
    match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn daemon(paths: &Paths) -> Result<(), String> {
    let Some(_lock) = lock(&paths.lock).map_err(text)? else {
        eprintln!("reborn: the daemon is already running for this user");
        return Ok(());
    };
    let started_at = now();
    let session = Session::new(&paths.marker);
    let previous = session
        .begin(&session::boot_id().map_err(text)?, started_at)
        .map_err(text)?;
    if let Some(suspect) = restore::suspect(previous, Journal::load(&paths.journal).as_ref()) {
        restore::quarantine(&paths.quarantine, suspect).map_err(text)?;
        eprintln!(
            "reborn: {suspect} was started just before the machine went down; \
             it is not restored any more (`reborn forget` to undo)"
        );
    }
    let x = paths.window_system()?;
    if matches!(previous, Previous::Interrupted { .. }) {
        restore_session(paths, &*x, started_at)?;
    }

    let watcher = x.watch().map_err(text)?;
    let (tx, changes) = mpsc::channel();
    let events = Arc::clone(&watcher);
    thread::spawn(move || while events.next_change().is_ok() && tx.send(()).is_ok() {});

    let user = crate::process::current_user().map_err(text)?;
    let store = paths.store();
    let mut last: Option<Snapshot> = None;
    let mut save = || -> Result<(), String> {
        watcher.refresh().map_err(text)?;
        let snapshot = capture(
            &x.windows().map_err(text)?,
            &x.monitors().map_err(text)?,
            &paths.index()?,
            Path::new(PROC),
            user,
            now(),
        );
        let is_new = last
            .as_ref()
            .is_none_or(|l| l.apps != snapshot.apps || l.monitors != snapshot.monitors);
        if is_new {
            store
                .save(&snapshot.to_json().map_err(text)?)
                .map_err(text)?;
            last = Some(snapshot);
        }
        session.alive(now()).map_err(text)
    };
    report(save());
    debounce::run(&changes, Debounce::new(QUIET, MAX_WAIT), || report(save()));
    Ok(())
}

fn restore_session(paths: &Paths, x: &dyn WindowSystem, started_at: u64) -> Result<(), String> {
    let Some(snapshot) = paths.latest()? else {
        return Ok(());
    };
    let index = paths.index()?;
    let plan = restore::plan(
        &snapshot,
        &index,
        &x.monitors().map_err(text)?,
        &restore::load_quarantine(&paths.quarantine),
    );
    for skipped in &plan.skipped {
        eprintln!("reborn: not restoring {}", describe(skipped));
    }
    let existing: HashSet<u64> = x.windows().map_err(text)?.iter().map(|w| w.id).collect();
    let mut assigner = Assigner::new(&plan.launches, &existing);
    let mut journal = Journal {
        session_started_at: started_at,
        launched: Vec::new(),
    };
    for launch in &plan.launches {
        journal.launched.push(launch.desktop_id.clone());
        journal.save(&paths.journal).map_err(text)?;
        start(launch);
        place_new_windows(x, &index, &mut assigner, Instant::now() + STAGGER)?;
    }
    place_new_windows(x, &index, &mut assigner, Instant::now() + PLACE_TIMEOUT)
}

fn start(launch: &Launch) {
    if let Err(e) = restore::launch(launch) {
        eprintln!("reborn: cannot start {}: {e}", launch.name);
    }
}

fn place_new_windows(
    x: &dyn WindowSystem,
    index: &Index,
    assigner: &mut Assigner,
    until: Instant,
) -> Result<(), String> {
    loop {
        for (id, place) in assigner.assign(&x.windows().map_err(text)?, index) {
            if let Err(e) = x.place(id, &place) {
                eprintln!("reborn: cannot place window {id}: {e}");
            }
        }
        if assigner.done() || Instant::now() >= until {
            return Ok(());
        }
        thread::sleep(POLL);
    }
}

fn report(result: Result<(), String>) {
    if let Err(e) = result {
        eprintln!("reborn: {e}");
    }
}

fn describe(skipped: &Skipped) -> String {
    match skipped {
        Skipped::NotInstalled(id) => format!("{id} (not installed)"),
        Skipped::Quarantined(id) => format!("{id} (quarantined)"),
    }
}

fn shell_words(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if w.is_empty() || w.contains(char::is_whitespace) || w.contains('\'') {
                format!("'{}'", w.replace('\'', "'\\''"))
            } else {
                w.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_control() {
            escaped.extend(ch.escape_default());
        } else {
            escaped.push(ch);
        }
    }
    escaped
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn age(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn text(e: impl Display) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::shell_words;

    #[test]
    fn dry_run_shell_words_escape_apostrophes() {
        let command = vec![
            "reborn".to_owned(),
            "it's here".to_owned(),
            "it's".to_owned(),
        ];
        assert_eq!(shell_words(&command), "reborn 'it'\\''s here' 'it'\\''s'");
    }
}
