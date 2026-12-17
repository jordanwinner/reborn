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
