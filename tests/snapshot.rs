use std::path::PathBuf;

use reborn::screen::{Geometry, Monitor, Placement};
use reborn::snapshot::{App, SavedWindow, Snapshot, SnapshotError};

fn sample() -> Snapshot {
    Snapshot {
        version: reborn::snapshot::FORMAT_VERSION,
        taken_at: 1_765_000_000,
        monitors: vec![
            Monitor {
                name: "eDP-1".into(),
                area: Geometry {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                primary: true,
            },
            Monitor {
                name: "HDMI-1".into(),
                area: Geometry {
                    x: -2560,
                    y: 0,
                    width: 2560,
                    height: 1440,
                },
                primary: false,
            },
        ],
        apps: vec![
            App {
                desktop_id: "kitty.desktop".into(),
                name: "kitty".into(),
                cwd: PathBuf::from("/home/ash/projects"),
                folders: vec![PathBuf::from("/home/ash/projects/reborn")],
                windows: vec![SavedWindow {
                    title: Some("Éditeur — notes".into()),
                    monitor: Some("HDMI-1".into()),
                    placement: Placement {
                        geometry: Geometry {
                            x: -2000,
                            y: 40,
                            width: 1200,
                            height: 800,
                        },
                        desktop: Some(2),
                        maximized: false,
                    },
                }],
            },
            App {
                desktop_id: "firefox.desktop".into(),
                name: "Firefox".into(),
                cwd: PathBuf::from("/home/ash"),
                folders: Vec::new(),
                windows: vec![SavedWindow {
                    title: None,
                    monitor: None,
                    placement: Placement {
                        geometry: Geometry {
                            x: 0,
                            y: 0,
                            width: 1920,
                            height: 1080,
                        },
                        desktop: None,
                        maximized: true,
                    },
                }],
            },
        ],
    }
}

#[test]
fn a_snapshot_survives_a_round_trip() {
    let snapshot = sample();
    let bytes = snapshot.to_json().expect("serializable");
    assert_eq!(
        Snapshot::from_json(&bytes).expect("readable"),
        snapshot,
        "nothing is lost or changed"
    );
}

#[test]
fn an_empty_session_is_a_valid_snapshot() {
    let empty = Snapshot {
        apps: vec![],
        monitors: vec![],
        ..sample()
    };
    let bytes = empty.to_json().expect("serializable");
    assert_eq!(
        Snapshot::from_json(&bytes).expect("readable"),
        empty,
        "no app is still a session"
    );
}

#[test]
fn the_file_is_plain_json_other_tools_can_read() {
    let bytes = sample().to_json().expect("serializable");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("standard JSON");
    assert_eq!(
        value["version"], 2,
        "the format version comes first in importance"
    );
    assert_eq!(
        value["apps"][0]["desktop_id"], "kitty.desktop",
        "readable with jq and friends"
    );
    assert_eq!(
        value["apps"][0]["windows"][0]["placement"]["geometry"]["x"], -2000,
        "negative positions kept"
    );
}

#[test]
fn a_snapshot_from_a_newer_reborn_is_refused_clearly() {
    let newer =
        br#"{"version": 3, "taken_at": 0, "monitors": [], "apps": [], "launch": "anything"}"#;
    match Snapshot::from_json(newer) {
        Err(SnapshotError::UnsupportedVersion(3)) => {}
        other => panic!("expected an unsupported version, got {other:?}"),
    }
}

#[test]
fn a_snapshot_of_reborn_0_0_1_with_command_lines_is_not_read() {
    let old = br#"{"version": 1, "taken_at": 0, "monitors": [], "apps": [
        {"desktop_id": "x.desktop", "name": "x", "args": ["x", "--token=abc"], "cwd": "/", "windows": []}
    ]}"#;
    match Snapshot::from_json(old) {
        Err(SnapshotError::UnsupportedVersion(1)) => {}
        other => panic!("format 1 held command lines, it is not read any more: {other:?}"),
    }
}

#[test]
fn unknown_fields_are_refused() {
    let smuggled = br#"{"version": 2, "taken_at": 0, "monitors": [], "apps": [
        {"desktop_id": "x.desktop", "name": "x", "args": [], "cwd": "/", "windows": [], "exec": "rm -rf ~"}
    ]}"#;
    assert!(
        matches!(
            Snapshot::from_json(smuggled),
            Err(SnapshotError::Invalid(_))
        ),
        "no field beyond the format, so nothing can be smuggled in"
    );
}

#[test]
fn broken_files_are_refused() {
    let full = sample().to_json().expect("serializable");
    for broken in [&full[..full.len() / 2], b"", b"not json", b"[]"] {
        assert!(
            matches!(Snapshot::from_json(broken), Err(SnapshotError::Invalid(_))),
            "{:?} is not a snapshot",
            String::from_utf8_lossy(broken)
        );
    }
}

#[test]
fn monitors_are_found_by_name() {
    let snapshot = sample();
    assert_eq!(
        snapshot.monitor("HDMI-1").map(|m| m.area.x),
        Some(-2560),
        "known monitor"
    );
    assert!(snapshot.monitor("DP-3").is_none(), "unknown monitor");
}

#[test]
fn an_app_without_folders_writes_and_reads_none() {
    let mut snapshot = sample();
    snapshot.apps = vec![sample().apps.remove(1)];
    let json = String::from_utf8(snapshot.to_json().expect("written")).expect("UTF-8");
    assert!(
        !json.contains("folders"),
        "only terminals carry folders: {json}"
    );
    assert_eq!(
        Snapshot::from_json(json.as_bytes()).expect("read back"),
        snapshot
    );
}
