//! Applications that reopen their own windows when started without paths, the way they were
//! when they last saved their state. reborn starts them once and gives each window back the
//! place of the saved window with the same title, never another one's by order.

/// Visual Studio Code and VSCodium, as packaged by their makers, distributions, Flathub and
/// the Snap Store.
const REOPENING: [&str; 8] = [
    "code",
    "code-insiders",
    "code-oss",
    "code_code",
    "codium",
    "codium_codium",
    "com.visualstudio.code",
    "com.vscodium.codium",
];

/// Whether the application of `desktop_id` reopens its own windows.
#[must_use]
pub fn reopens_its_windows(desktop_id: &str) -> bool {
    let name = desktop_id.strip_suffix(".desktop").unwrap_or(desktop_id);
    REOPENING.contains(&name)
}
