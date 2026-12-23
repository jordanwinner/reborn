//! Terminals, which reborn brings back in the folders their shells were working in.

/// Terminals by desktop entry, with the option that opens them in a folder. Each takes
/// the folder in the same argument, after an `=`.
pub const TERMINALS: [(&str, &str); 12] = [
    ("Alacritty", "--working-directory"),
    ("com.mitchellh.ghostty", "--working-directory"),
    ("foot", "--working-directory"),
    ("kitty", "--directory"),
    ("mate-terminal", "--working-directory"),
    ("org.codeberg.dnkl.foot", "--working-directory"),
    ("org.gnome.Console", "--working-directory"),
    ("org.gnome.Ptyxis", "--working-directory"),
    ("org.gnome.Terminal", "--working-directory"),
    ("org.kde.konsole", "--workdir"),
    ("qterminal", "--workdir"),
    ("xfce4-terminal", "--working-directory"),
];

/// The option that opens the terminal of `desktop_id` in a folder, if it is a terminal
/// reborn knows.
#[must_use]
pub fn folder_option(desktop_id: &str) -> Option<&'static str> {
    let name = desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id);
    TERMINALS
        .iter()
        .find(|(terminal, _)| *terminal == name)
        .map(|&(_, option)| option)
}
