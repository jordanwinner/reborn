use reborn::x11::{self, Geometry};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode, Window,
    WindowClass,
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

fn set_text(conn: &impl Connection, id: Window, name: &str, kind: &str, value: &[u8]) {
    let (name, kind) = (atom(conn, name), atom(conn, kind));
    conn.change_property8(PropMode::REPLACE, id, name, kind, value)
        .expect("text property");
}

fn set_cardinal(conn: &impl Connection, id: Window, name: &str, value: u32) {
    let name = atom(conn, name);
    conn.change_property32(PropMode::REPLACE, id, name, AtomEnum::CARDINAL, &[value])
        .expect("cardinal property");
}

fn set_window_type(conn: &impl Connection, id: Window, kind: &str) {
    let name = atom(conn, "_NET_WM_WINDOW_TYPE");
    let kind = atom(conn, kind);
    conn.change_property32(PropMode::REPLACE, id, name, AtomEnum::ATOM, &[kind])
        .expect("_NET_WM_WINDOW_TYPE");
}

#[test]
#[ignore = "needs an X server: run with `xvfb-run -a cargo test -- --ignored`"]
fn lists_the_windows_announced_by_the_window_manager() {
    let (conn, screen) = x11rb::connect(None).expect("an X server is running");
    let root = conn.setup().roots[screen].root;

    let editor = window(&conn, root, 100, 50, 400, 300);
    set_text(
        &conn,
        editor,
        "WM_CLASS",
        "STRING",
        b"reborn-test\0RebornTest\0",
    );
    set_text(
        &conn,
        editor,
        "_NET_WM_NAME",
        "UTF8_STRING",
        "Éditeur — notes".as_bytes(),
    );
    set_cardinal(&conn, editor, "_NET_WM_PID", 4242);
    set_cardinal(&conn, editor, "_NET_WM_DESKTOP", 2);
    let extents = atom(&conn, "_NET_FRAME_EXTENTS");
    conn.change_property32(
        PropMode::REPLACE,
        editor,
        extents,
        AtomEnum::CARDINAL,
        &[3, 3, 24, 3],
    )
    .expect("_NET_FRAME_EXTENTS");
    let maximized = [
        atom(&conn, "_NET_WM_STATE_MAXIMIZED_VERT"),
        atom(&conn, "_NET_WM_STATE_MAXIMIZED_HORZ"),
    ];
    let state = atom(&conn, "_NET_WM_STATE");
    conn.change_property32(PropMode::REPLACE, editor, state, AtomEnum::ATOM, &maximized)
        .expect("_NET_WM_STATE");

    let sticky = window(&conn, root, 0, 0, 50, 20);
    conn.configure_window(sticky, &ConfigureWindowAux::new().border_width(5))
        .expect("border");
    set_text(&conn, sticky, "WM_NAME", "STRING", b"legacy title");
    set_cardinal(&conn, sticky, "_NET_WM_DESKTOP", 0xFFFF_FFFF);

    let panel = window(&conn, root, 0, 0, 1920, 28);
    set_window_type(&conn, panel, "_NET_WM_WINDOW_TYPE_DOCK");

    let desktop = window(&conn, root, 0, 0, 1920, 1080);
    set_window_type(&conn, desktop, "_NET_WM_WINDOW_TYPE_DESKTOP");

    set_window_type(&conn, editor, "_NET_WM_WINDOW_TYPE_NORMAL");

    let vanished = conn.generate_id().expect("an id never created");
    let client_list = atom(&conn, "_NET_CLIENT_LIST");
    conn.change_property32(
        PropMode::REPLACE,
        root,
        client_list,
        AtomEnum::WINDOW,
        &[panel, editor, desktop, vanished, sticky],
    )
    .expect("_NET_CLIENT_LIST");
    conn.sync().expect("server caught up");

    let windows = x11::X11::connect(None)
        .expect("reborn connects to the same display")
        .windows()
        .expect("windows are listed");

    assert_eq!(
        windows.len(),
        2,
        "dock, desktop and vanished windows are skipped"
    );
    let first = &windows[0];
    assert_eq!(first.id, u64::from(editor), "the client list order is kept");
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
    assert!(
        first.maximized,
        "maximized in both directions from _NET_WM_STATE"
    );
    assert_eq!(
        first.geometry,
        Geometry {
            x: 97,
            y: 26,
            width: 400,
            height: 300
        },
        "the outer corner of the frame, decorations included, and the size of the window"
    );

    check_window_with_few_properties(&windows[1]);
}

fn check_window_with_few_properties(second: &x11::Window) {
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
    assert!(!second.maximized, "no _NET_WM_STATE means not maximized");
    assert_eq!(
        second.geometry,
        Geometry {
            x: 0,
            y: 0,
            width: 50,
            height: 20
        },
        "the position is the outer corner of the border, where window managers put it back"
    );
}
