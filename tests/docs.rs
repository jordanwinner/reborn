use std::fs;

fn guide() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/adapters.md"))
        .expect("the adapters guide")
}

#[test]
fn the_guide_lists_every_terminal_with_its_option() {
    let guide = guide();
    for (id, option) in reborn::terminal::TERMINALS {
        let row = format!("| `{id}.desktop` | `{option}=` |");
        assert!(guide.contains(&row), "missing row: {row}");
    }
}

#[test]
fn the_guide_lists_every_application_that_reopens_its_windows() {
    let guide = guide();
    for id in reborn::reopening::REOPENING {
        let entry = format!("`{id}.desktop`");
        assert!(guide.contains(&entry), "missing: {entry}");
    }
}

#[test]
fn the_readme_points_to_the_guide() {
    let readme =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).expect("the README");
    assert!(
        readme.contains("(docs/adapters.md)"),
        "no link to the adapters guide"
    );
}

#[test]
fn the_readme_tells_how_to_install_from_the_apt_repository() {
    let readme =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).expect("the README");
    for needed in [
        "https://pro1gramer-hic.github.io/reborn/reborn.asc",
        "URIs: https://pro1gramer-hic.github.io/reborn",
        "Signed-By: /etc/apt/keyrings/reborn.asc",
        "sudo apt install reborn",
        "000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7",
    ] {
        assert!(readme.contains(needed), "missing from the README: {needed}");
    }
}

#[test]
fn the_uninstall_guide_covers_every_package_and_what_stays_at_home() {
    let guide = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/uninstall.md"))
        .expect("the uninstall guide");
    for needed in [
        "sudo apt purge reborn",
        "sudo dnf remove reborn",
        "sudo pacman -Rns reborn",
        "systemctl --user disable --now reborn.service",
        "gnome-extensions disable reborn@pro1gramer-hic.github.io",
        "rm -rf ~/.local/state/reborn",
    ] {
        assert!(
            guide.contains(needed),
            "missing from the uninstall guide: {needed}"
        );
    }
    let readme =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/README.md")).expect("the README");
    assert!(
        readme.contains("(docs/uninstall.md)"),
        "no link to the uninstall guide"
    );
}
