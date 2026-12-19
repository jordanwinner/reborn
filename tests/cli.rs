use std::process::Command;

fn reborn(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_reborn"))
        .args(args)
        .output()
        .expect("the reborn binary should run")
}

#[test]
fn version_prints_name_and_version() {
    let out = reborn(&["--version"]);
    assert!(out.status.success(), "--version should succeed");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("reborn {}\n", env!("CARGO_PKG_VERSION")),
        "--version should print the name and version"
    );
}

#[test]
fn help_lists_usage() {
    let out = reborn(&["--help"]);
    assert!(out.status.success(), "--help should succeed");
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with("Usage: reborn"),
        "--help should print the usage"
    );
}

#[test]
fn unknown_argument_fails_with_usage_on_stderr() {
    let out = reborn(&["--nope"]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "an unknown argument is a usage error"
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("unknown argument: --nope"),
        "the bad argument should be named"
    );
    assert!(
        err.contains("Usage: reborn"),
        "the usage should follow the error"
    );
}

#[test]
#[ignore = "needs passwordless sudo, as in the CI"]
fn root_gets_only_the_banner_the_help_and_the_version() {
    let home = std::env::temp_dir().join(format!("reborn-root-{}", std::process::id()));
    std::fs::create_dir_all(&home).expect("home");
    let as_root = |args: &[&str]| {
        Command::new("sudo")
            .args(["-n", "env"])
            .arg(format!("HOME={}", home.display()))
            .arg(env!("CARGO_BIN_EXE_reborn"))
            .args(args)
            .output()
            .expect("sudo runs")
    };
    for allowed in [&["--version"][..], &["--help"], &["banner"]] {
        let out = as_root(allowed);
        assert!(out.status.success(), "{allowed:?} as root: {out:?}");
    }
    let out = as_root(&["status"]);
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("root"),
        "reborn never runs as root: {out:?}"
    );
    assert!(
        !home.join(".local").exists(),
        "and leaves no folder owned by root in the user's home"
    );
    let _ = Command::new("sudo")
        .args(["-n", "rm", "-rf"])
        .arg(&home)
        .status();
}
