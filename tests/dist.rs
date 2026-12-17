use std::fs;

fn file(path: &str) -> String {
    fs::read_to_string(format!("{}/dist/{path}", env!("CARGO_MANIFEST_DIR"))).expect(path)
}

fn has(text: &str, line: &str) -> bool {
    text.lines().any(|l| l.trim() == line)
}

#[test]
fn the_user_service_starts_with_the_graphical_session() {
    let unit = file("systemd/reborn.service");
    for line in [
        "ExecStart=/usr/bin/reborn daemon",
        "PartOf=graphical-session.target",
        "After=graphical-session.target",
        "WantedBy=graphical-session.target",
    ] {
        assert!(has(&unit, line), "missing: {line}");
    }
}

#[test]
fn the_user_service_marks_a_proper_end() {
    let unit = file("systemd/reborn.service");
    assert!(
        has(&unit, "ExecStop=/usr/bin/reborn end"),
        "a logout or a shutdown must not look like a power cut"
    );
}

#[test]
fn stopping_the_service_never_closes_the_restored_applications() {
    let unit = file("systemd/reborn.service");
    assert!(
        has(&unit, "KillMode=process"),
        "the applications reborn started live in its cgroup"
    );
    for inherited in [
        "NoNewPrivileges=",
        "MemoryDenyWriteExecute=",
        "RestrictNamespaces=",
    ] {
        assert!(
            !unit.contains(inherited),
            "{inherited} would also bind every restored application"
        );
    }
}

#[test]
fn the_autostart_entry_starts_the_daemon_where_systemd_does_not() {
    let entry = file("autostart/reborn.desktop");
    for line in [
        "[Desktop Entry]",
        "Type=Application",
        "Exec=/usr/bin/reborn daemon",
        "NoDisplay=true",
        "X-systemd-skip=true",
    ] {
        assert!(has(&entry, line), "missing: {line}");
    }
}
