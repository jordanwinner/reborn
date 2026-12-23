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
        "reborn update --off",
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

fn root_file(name: &str) -> String {
    fs::read_to_string(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))).expect(name)
}

#[test]
fn the_community_files_exist_and_the_readme_links_them() {
    let readme = root_file("README.md");
    for name in ["CONTRIBUTING.md", "CODE_OF_CONDUCT.md", "SECURITY.md"] {
        assert!(!root_file(name).trim().is_empty(), "{name} is written");
        assert!(
            readme.contains(&format!("({name})")),
            "the README links {name}"
        );
    }
}

#[test]
fn the_readme_tells_how_to_install_on_fedora() {
    let readme = root_file("README.md");
    for needed in [
        "sudo dnf copr enable god-h1c/reborn",
        "sudo dnf install reborn",
    ] {
        assert!(readme.contains(needed), "missing from the README: {needed}");
    }
}

#[test]
fn the_readme_shows_every_command() {
    let readme = root_file("README.md");
    for command in [
        "status",
        "list",
        "restore --dry-run",
        "restore",
        "forget",
        "update",
        "update --on",
    ] {
        assert!(
            readme.contains(&format!("reborn {command}")),
            "the README shows `reborn {command}`"
        );
    }
}

#[test]
fn the_security_policy_says_how_to_report_privately() {
    let policy = root_file("SECURITY.md");
    for needed in [
        "https://github.com/pro1gramer-hic/reborn/security/advisories/new",
        "000C E354 19BB DF49 A038  8277 7A89 DD1A 1788 20E7",
    ] {
        assert!(
            policy.contains(needed),
            "missing from SECURITY.md: {needed}"
        );
    }
}

#[test]
fn the_contributing_guide_holds_the_rules_the_ci_enforces() {
    let guide = root_file("CONTRIBUTING.md");
    for needed in [
        "cargo fmt",
        "cargo clippy --all-targets",
        "cargo test",
        "(docs/adapters.md)",
        "good first issue",
    ] {
        assert!(
            guide.contains(needed),
            "missing from CONTRIBUTING.md: {needed}"
        );
    }
}

#[test]
fn the_readme_shows_the_demo() {
    let readme = root_file("README.md");
    assert!(
        readme.contains("![reborn bringing a session back after a power cut](docs/demo.gif)"),
        "the README shows the demo"
    );
    let gif = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/demo.gif")).expect("demo");
    assert!(gif.starts_with(b"GIF89a"), "the demo is a GIF");
    assert!(
        gif.len() < 512 * 1024,
        "the demo stays light: {} bytes",
        gif.len()
    );
}

#[test]
fn the_issue_forms_ask_what_a_fix_needs_and_warn_about_privacy() {
    for form in ["restore", "adapter", "distribution"] {
        let form = root_file(&format!(".github/ISSUE_TEMPLATE/{form}.yml"));
        for asked in ["name:", "description:", "Distribution", "reborn --version"] {
            assert!(form.contains(asked), "{asked} is missing:\n{form}");
        }
    }
    let restore = root_file(".github/ISSUE_TEMPLATE/restore.yml");
    assert!(restore.contains("reborn status"), "the state of reborn");
    assert!(
        restore.contains("Remove anything private"),
        "folder names are private"
    );
    let config = root_file(".github/ISSUE_TEMPLATE/config.yml");
    assert!(
        config.contains("https://github.com/pro1gramer-hic/reborn/security/advisories/new"),
        "a security flaw is reported privately"
    );
}

#[test]
fn the_readme_names_the_contributors() {
    let readme = root_file("README.md");
    let (_, contributors) = readme
        .split_once("## Contributors")
        .expect("a section for the contributors");
    assert!(contributors.contains("https://github.com/vashisht-k"));
}
