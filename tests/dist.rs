use std::fs;

fn file(path: &str) -> String {
    fs::read_to_string(format!("{}/dist/{path}", env!("CARGO_MANIFEST_DIR"))).expect(path)
}

fn workflow(name: &str) -> String {
    let path = format!(
        "{}/.github/workflows/{name}.yml",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read_to_string(&path).expect(&path)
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

fn pkgver(pkgbuild: &str) -> Option<&str> {
    pkgbuild
        .lines()
        .find_map(|line| line.strip_prefix("pkgver="))
}

#[test]
fn every_package_carries_the_version_of_the_crate() {
    let version = env!("CARGO_PKG_VERSION");
    for pkgbuild in ["aur/reborn/PKGBUILD", "aur/reborn-bin/PKGBUILD"] {
        assert_eq!(pkgver(&file(pkgbuild)), Some(version), "{pkgbuild}");
    }
    let spec = file("rpm/reborn.spec");
    assert!(
        spec.lines()
            .any(|l| l.split_whitespace().eq(["Version:", version])),
        "the Version of dist/rpm/reborn.spec is {version}"
    );
    let changelog = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/debian/changelog"))
        .expect("the Debian changelog");
    assert!(
        changelog.starts_with(&format!("reborn ({version}-")),
        "the first entry of debian/changelog is for {version}"
    );
}

#[test]
fn the_arch_packages_leave_enabling_the_service_to_the_user() {
    let install = file("aur/reborn.install");
    assert!(
        !install.contains("systemctl --global enable"),
        "Arch packages never enable a service themselves"
    );
    assert!(
        install.contains("systemctl --user enable reborn.service"),
        "but they tell how"
    );
    assert!(install.contains("reborn banner"));
}

/// The jobs of a workflow, by name, each with its lines.
fn jobs(workflow: &str) -> Vec<(String, String)> {
    let mut jobs: Vec<(String, String)> = Vec::new();
    let mut inside = false;
    for line in workflow.lines() {
        if !line.starts_with(' ') {
            inside = line == "jobs:";
        } else if inside
            && line.starts_with("  ")
            && !line.starts_with("   ")
            && line.ends_with(':')
        {
            jobs.push((line.trim().trim_end_matches(':').to_owned(), String::new()));
        } else if let Some((_, body)) = jobs.last_mut().filter(|_| inside) {
            body.push_str(line);
            body.push('\n');
        }
    }
    jobs
}

#[test]
fn the_publishing_secrets_reach_only_jobs_of_protected_environments() {
    for name in ["apt", "copr", "release", "ci", "packages", "demo"] {
        for (job, body) in jobs(&workflow(name)) {
            if body.contains("secrets.") {
                assert!(
                    has(&body, "environment: release") || body.contains("name: github-pages"),
                    "{name}.yml: the job {job} reads a secret outside an environment open to tags only"
                );
            }
        }
    }
}

#[test]
fn a_release_is_never_built_from_the_cache() {
    let packages = workflow("packages");
    let cache = packages
        .lines()
        .position(|line| line.contains("Swatinem/rust-cache"))
        .expect("the cache, for the CI");
    assert!(
        packages
            .lines()
            .nth(cache - 1)
            .is_some_and(|line| line.contains("if: github.ref_type != 'tag'")),
        "what a branch left in the cache must not end up in a release"
    );
}

#[test]
fn the_arch_packages_check_what_they_download() {
    for pkgbuild in ["aur/reborn/PKGBUILD", "aur/reborn-bin/PKGBUILD"] {
        let text = file(pkgbuild);
        let sums: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("sha256sums"))
            .collect();
        assert!(!sums.is_empty(), "{pkgbuild} has checksums");
        assert!(
            sums.iter().all(|line| !line.contains("SKIP")),
            "{pkgbuild}: a download that is not checked could be swapped: {sums:?}"
        );
    }
}
