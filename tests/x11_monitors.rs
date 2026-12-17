use reborn::screen::Geometry;
use reborn::x11::X11;
use x11rb::connection::Connection;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::ConnectionExt as _;

#[test]
#[ignore = "needs an X server: run with `xvfb-run -a cargo test -- --ignored`"]
fn monitors_come_from_randr() {
    let (conn, screen) = x11rb::connect(None).expect("an X server is running");
    let root = conn.setup().roots[screen].root;
    let name = conn
        .intern_atom(false, b"REBORN-TEST")
        .expect("intern request")
        .reply()
        .expect("intern reply")
        .atom;
    let virtual_monitor = randr::MonitorInfo {
        name,
        primary: false,
        automatic: false,
        x: 100,
        y: 50,
        width: 640,
        height: 480,
        width_in_millimeters: 0,
        height_in_millimeters: 0,
        outputs: vec![],
    };
    conn.randr_set_monitor(root, virtual_monitor)
        .expect("request")
        .check()
        .expect("RandR 1.5 monitors are supported");

    let monitors = X11::connect(None)
        .expect("reborn connects")
        .monitors()
        .expect("monitors are listed");
    conn.randr_delete_monitor(root, name)
        .expect("request")
        .check()
        .expect("monitor removed");

    let test = monitors
        .iter()
        .find(|m| m.name == "REBORN-TEST")
        .expect("the virtual monitor is listed");
    assert_eq!(
        test.area,
        Geometry {
            x: 100,
            y: 50,
            width: 640,
            height: 480
        },
        "position and size"
    );
    assert!(!test.primary, "not the primary monitor");
    assert!(
        monitors.len() >= 2,
        "the real screen is listed too: {monitors:?}"
    );
}
