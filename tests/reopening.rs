use reborn::reopening::reopens_its_windows;

#[test]
fn browsers_reopen_their_own_windows() {
    for id in [
        "firefox.desktop",
        "firefox-esr.desktop",
        "org.mozilla.firefox.desktop",
        "firefox_firefox.desktop",
        "librewolf.desktop",
        "io.gitlab.librewolf-community.desktop",
        "chromium.desktop",
        "chromium-browser.desktop",
        "org.chromium.Chromium.desktop",
        "chromium_chromium.desktop",
        "google-chrome.desktop",
        "com.google.Chrome.desktop",
        "brave-browser.desktop",
        "com.brave.Browser.desktop",
        "microsoft-edge.desktop",
        "com.microsoft.Edge.desktop",
        "vivaldi-stable.desktop",
        "com.vivaldi.Vivaldi.desktop",
    ] {
        assert!(reopens_its_windows(id), "{id} restores its own tabs");
    }
}

#[test]
fn editors_reopen_their_own_windows() {
    for id in [
        "code.desktop",
        "codium.desktop",
        "com.visualstudio.code.desktop",
    ] {
        assert!(reopens_its_windows(id), "{id} reopens its folders");
    }
}

#[test]
fn other_applications_do_not() {
    for id in [
        "kitty.desktop",
        "org.gnome.Nautilus.desktop",
        "firefox-developer.txt",
    ] {
        assert!(
            !reopens_its_windows(id),
            "{id} needs reborn to place its windows by order"
        );
    }
}
