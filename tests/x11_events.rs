use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use reborn::x11::X11;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

fn atom(conn: &impl Connection, name: &str) -> u32 {
    conn.intern_atom(false, name.as_bytes())
        .expect("intern request")
        .reply()
        .expect("intern reply")
        .atom
}

fn settle(changes: &Receiver<()>) {
    while changes.recv_timeout(Duration::from_millis(200)).is_ok() {}
}

#[test]
#[ignore = "needs an X server: run with `xvfb-run -a cargo test -- --ignored`"]
fn desktop_changes_wake_the_watcher() {
    let (conn, screen) = x11rb::connect(None).expect("an X server is running");
    let root = conn.setup().roots[screen].root;
    let client_list = atom(&conn, "_NET_CLIENT_LIST");
    let wm_desktop = atom(&conn, "_NET_WM_DESKTOP");

    let window = conn.generate_id().expect("window id");
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        100,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )
    .expect("create window");
    conn.map_window(window).expect("map window");
    conn.change_property32(
        PropMode::REPLACE,
        root,
        client_list,
        AtomEnum::WINDOW,
        &[window],
    )
    .expect("_NET_CLIENT_LIST");
    conn.sync().expect("server caught up");

    let watcher = X11::connect(None).expect("reborn connects");
    watcher.subscribe().expect("subscribed to the desktop");
    let (tx, changes) = mpsc::channel();
    thread::spawn(
        move || {
            while watcher.next_change().is_ok() && tx.send(()).is_ok() {}
        },
    );
    let wait = Duration::from_secs(3);

    conn.configure_window(window, &ConfigureWindowAux::new().x(200).width(300))
        .expect("move");
    conn.sync().expect("moved");
    changes
        .recv_timeout(wait)
        .expect("a moved or resized window is a change");
    settle(&changes);

    conn.change_property32(
        PropMode::REPLACE,
        window,
        wm_desktop,
        AtomEnum::CARDINAL,
        &[1],
    )
    .expect("_NET_WM_DESKTOP");
    conn.sync().expect("workspace changed");
    changes
        .recv_timeout(wait)
        .expect("a window sent to another workspace is a change");
    settle(&changes);

    conn.change_property32(PropMode::REPLACE, root, client_list, AtomEnum::WINDOW, &[])
        .expect("empty _NET_CLIENT_LIST");
    conn.sync().expect("window list changed");
    changes
        .recv_timeout(wait)
        .expect("windows opened or closed are a change");
}
