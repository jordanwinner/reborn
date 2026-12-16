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
