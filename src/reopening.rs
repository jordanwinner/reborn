//! Applications that reopen their own windows when started without paths, the way they were
//! when they last saved their state. reborn starts them once and gives each window back the
//! place of the saved window with the same title, never another one's by order.

/// Visual Studio Code and VSCodium, which reopen their folders, and the browsers, which
/// restore their tabs, as packaged by their makers, distributions, Flathub and the Snap Store.
pub const REOPENING: [&str; 26] = [
    "brave-browser",
    "chromium",
    "chromium-browser",
    "chromium_chromium",
    "code",
    "code-insiders",
    "code-oss",
    "code_code",
    "codium",
    "codium_codium",
    "com.brave.Browser",
    "com.google.Chrome",
    "com.microsoft.Edge",
    "com.visualstudio.code",
    "com.vivaldi.Vivaldi",
    "com.vscodium.codium",
    "firefox",
    "firefox-esr",
    "firefox_firefox",
    "google-chrome",
    "io.gitlab.librewolf-community",
    "librewolf",
    "microsoft-edge",
    "org.chromium.Chromium",
    "org.mozilla.firefox",
    "vivaldi-stable",
];

/// Whether the application of `desktop_id` reopens its own windows.
#[must_use]
pub fn reopens_its_windows(desktop_id: &str) -> bool {
    desktop_id
        .strip_suffix(".desktop")
        .is_some_and(|name| REOPENING.contains(&name))
}
