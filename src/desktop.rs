use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MAIN_GROUP: &str = "[Desktop Entry]";
const SUFFIX: &str = ".desktop";

/// An installed application, as described by its `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub exec: String,
    pub startup_wm_class: Option<String>,
}

impl DesktopEntry {
    /// The command of `Exec`, without its field codes: reborn never passes files, URLs or icons.
    #[must_use]
    pub fn command(&self) -> Vec<String> {
        tokens(&self.exec)
            .iter()
            .map(|token| without_field_codes(token))
            .filter(|token| !token.is_empty())
            .collect()
    }
}

/// Every launchable application found in the XDG data directories.
#[derive(Debug, Default)]
pub struct Index {
    entries: Vec<DesktopEntry>,
}

impl Index {
    /// Loads the `.desktop` files of `dirs`, given from highest to lowest precedence.
    ///
    /// For the same desktop file id only the first one counts, so a user's own entry,
    /// or a user's `Hidden=true` entry, replaces the system one.
    ///
    /// # Errors
    ///
    /// Fails if an existing directory cannot be read. Missing directories are skipped, and so
    /// is an entry that cannot be read: one bad file must not cost the whole session.
    pub fn load(dirs: &[PathBuf]) -> io::Result<Self> {
        let mut seen = HashSet::new();
        let mut entries = Vec::new();
        for dir in dirs {
            let mut files = Vec::new();
            collect(dir, dir, &mut files)?;
            files.sort();
            for (id, path) in files {
                if !seen.insert(id.clone()) {
                    continue;
                }
                if let Ok(Some(entry)) = parse(id, path) {
                    entries.push(entry);
                }
            }
        }
        Ok(Self { entries })
    }

    /// The installed entry with desktop file id `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&DesktopEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The entry of a window, from its names (Wayland `app_id`, X11 class and instance,
    /// most reliable first) and, failing that, from its running executable.
    #[must_use]
    pub fn find(&self, names: &[&str], exe: Option<&Path>) -> Option<&DesktopEntry> {
        names
            .iter()
            .find_map(|name| self.by_name(name))
            .or_else(|| exe.and_then(|exe| self.entries.iter().find(|e| runs(e, exe))))
    }

    fn by_name(&self, name: &str) -> Option<&DesktopEntry> {
        let stem = |e: &DesktopEntry| e.id.strip_suffix(SUFFIX).unwrap_or(&e.id).to_string();
        self.entries
            .iter()
            .find(|e| stem(e).eq_ignore_ascii_case(name))
            .or_else(|| {
                self.entries.iter().find(|e| {
                    e.startup_wm_class
                        .as_deref()
                        .is_some_and(|class| class.eq_ignore_ascii_case(name))
                })
            })
            .or_else(|| {
                self.entries.iter().find(|e| {
                    stem(e)
                        .rsplit('.')
                        .next()
                        .is_some_and(|last| last.eq_ignore_ascii_case(name))
                })
            })
    }
}

/// The `applications` directories to search, highest precedence first, from the values of
/// `HOME`, `XDG_DATA_HOME` and `XDG_DATA_DIRS` (empty values count as unset).
#[must_use]
pub fn data_dirs(
    home: Option<&str>,
    data_home: Option<&str>,
    data_dirs: Option<&str>,
) -> Vec<PathBuf> {
    let user = non_empty(data_home)
        .map(PathBuf::from)
        .or_else(|| non_empty(home).map(|h| Path::new(h).join(".local/share")));
    let system: Vec<PathBuf> = match non_empty(data_dirs) {
        Some(dirs) => dirs
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .collect(),
        None => vec![
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ],
    };
    user.into_iter()
        .chain(system)
        .map(|d| d.join("applications"))
        .collect()
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect(root, &path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "desktop") {
            if let Ok(relative) = path.strip_prefix(root) {
                let id = relative.to_string_lossy().replace('/', "-");
                out.push((id, path));
            }
        }
    }
    Ok(())
}

fn parse(id: String, path: PathBuf) -> io::Result<Option<DesktopEntry>> {
    let text = fs::read_to_string(&path)?;
    let mut in_main = false;
    let (mut kind, mut name, mut exec, mut class, mut hidden) = (None, None, None, None, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_main = line == MAIN_GROUP;
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_main) else {
            continue;
        };
        let value = value.trim().to_string();
        match key.trim() {
            "Type" => kind = Some(value),
            "Name" => name = Some(value),
            "Exec" => exec = Some(value),
            "StartupWMClass" => class = Some(value),
            "Hidden" => hidden = value == "true",
            _ => {}
        }
    }
    if hidden || kind.as_deref() != Some("Application") {
        return Ok(None);
    }
    Ok(exec.map(|exec| DesktopEntry {
        id,
        path,
        name: name.unwrap_or_default(),
        exec,
        startup_wm_class: class,
    }))
}

fn runs(entry: &DesktopEntry, exe: &Path) -> bool {
    let Some(program) = program(&entry.exec) else {
        return false;
    };
    if program.contains('/') {
        Path::new(&program) == exe
    } else {
        exe.file_name().is_some_and(|file| file == program.as_str())
    }
}

fn program(exec: &str) -> Option<String> {
    let mut tokens = tokens(exec).into_iter();
    let first = tokens.next()?;
    if first != "env" {
        return Some(first);
    }
    tokens.find(|t| !t.contains('=') && !t.starts_with('-'))
}

fn tokens(exec: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if quoted => current.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn without_field_codes(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
        } else if chars.next() == Some('%') {
            out.push('%');
        }
    }
    out
}
