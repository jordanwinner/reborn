use reborn::x11::{self, Geometry};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, Window, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

#[test]
fn wm_class_gives_instance_then_class() {
    assert_eq!(
        x11::parse_wm_class(b"code\0Code\0"),
        (Some("code".to_string()), Some("Code".to_string())),
        "WM_CLASS is two NUL-terminated strings"
    );
}

#[test]
fn wm_class_tolerates_missing_parts() {
    assert_eq!(
        x11::parse_wm_class(b""),
        (None, None),
        "an empty property has no names"
    );
    assert_eq!(
        x11::parse_wm_class(b"only\0"),
        (Some("only".to_string()), None),
        "a property with only the instance"
    );
    assert_eq!(
        x11::parse_wm_class(b"no-terminator"),
        (Some("no-terminator".to_string()), None),
        "a missing final NUL is accepted"
    );
}

fn atom(conn: &impl Connection, name: &str) -> u32 {
    conn.intern_atom(false, name.as_bytes())
        .expect("intern request")
        .reply()
        .expect("intern reply")
        .atom
}

fn window(conn: &impl Connection, root: Window, x: i16, y: i16, width: u16, height: u16) -> Window {
    let id = conn.generate_id().expect("window id");
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        id,
        root,
        x,
        y,
        width,
        height,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )
    .expect("create window");
    conn.map_window(id).expect("map window");
    id
}

#[test]
#[ignore = "needs an X server: run with `xvfb-run -a cargo test -- --ignored`"]
fn lists_the_windows_announced_by_the_window_manager() {
    let (conn, screen) = x11rb::connect(None).expect("an X server is running");
    let root = conn.setup().roots[screen].root;
    let utf8 = atom(&conn, "UTF8_STRING");

    let editor = window(&conn, root, 100, 50, 400, 300);
    conn.change_property8(
        PropMode::REPLACE,
        editor,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"reborn-test\0RebornTest\0",
    )
    .expect("WM_CLASS");
    conn.change_property8(
        PropMode::REPLACE,
        editor,
        atom(&conn, "_NET_WM_NAME"),
        utf8,
        "Éditeur — notes".as_bytes(),
    )
    .expect("_NET_WM_NAME");
    conn.change_property32(
        PropMode::REPLACE,
        editor,
        atom(&conn, "_NET_WM_PID"),
        AtomEnum::CARDINAL,
        &[4242],
    )
    .expect("_NET_WM_PID");
    conn.change_property32(
        PropMode::REPLACE,
        editor,
        atom(&conn, "_NET_WM_DESKTOP"),
        AtomEnum::CARDINAL,
        &[2],
    )
    .expect("_NET_WM_DESKTOP");

    let sticky = window(&conn, root, 0, 0, 50, 20);
    conn.change_property8(
        PropMode::REPLACE,
        sticky,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"legacy title",
    )
    .expect("WM_NAME");
    conn.change_property32(
        PropMode::REPLACE,
        sticky,
        atom(&conn, "_NET_WM_DESKTOP"),
        AtomEnum::CARDINAL,
        &[0xFFFF_FFFF],
    )
    .expect("sticky desktop");

    let vanished = conn.generate_id().expect("an id never created");
    conn.change_property32(
        PropMode::REPLACE,
        root,
        atom(&conn, "_NET_CLIENT_LIST"),
        AtomEnum::WINDOW,
        &[editor, vanished, sticky],
    )
    .expect("_NET_CLIENT_LIST");
    conn.sync().expect("server caught up");

    let session = x11::X11::connect(None).expect("reborn connects to the same display");
    let windows = session.windows().expect("windows are listed");

    assert_eq!(
        windows.len(),
        2,
        "a window that no longer exists is skipped"
    );
    let first = &windows[0];
    assert_eq!(first.id, editor, "the client list order is kept");
    assert_eq!(
        first.instance.as_deref(),
        Some("reborn-test"),
        "instance from WM_CLASS"
    );
    assert_eq!(
        first.class.as_deref(),
        Some("RebornTest"),
        "class from WM_CLASS"
    );
    assert_eq!(
        first.title.as_deref(),
        Some("Éditeur — notes"),
        "UTF-8 title from _NET_WM_NAME"
    );
    assert_eq!(first.pid, Some(4242), "pid from _NET_WM_PID");
    assert_eq!(first.desktop, Some(2), "workspace from _NET_WM_DESKTOP");
    assert_eq!(
        first.geometry,
        Geometry {
            x: 100,
            y: 50,
            width: 400,
            height: 300
        },
        "position on the root window and size"
    );

    let second = &windows[1];
    assert_eq!(
        second.title.as_deref(),
        Some("legacy title"),
        "WM_NAME when there is no _NET_WM_NAME"
    );
    assert_eq!(
        second.desktop, None,
        "a window on all workspaces has no single workspace"
    );
    assert_eq!(
        (second.instance.as_ref(), second.pid),
        (None, None),
        "missing properties are None"
    );
}
