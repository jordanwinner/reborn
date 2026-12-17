use std::time::{Duration, Instant};

use reborn::x11::{Geometry, Placement, X11};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const PAGER: u32 = 2;
const NORTH_WEST_GRAVITY: u32 = 1;
const X_Y_WIDTH_HEIGHT: u32 = 0xF00;

struct FakeWindowManager {
    conn: RustConnection,
    root: Window,
}

impl FakeWindowManager {
    fn start() -> Self {
        let (conn, screen) = x11rb::connect(None).expect("an X server is running");
        let root = conn.setup().roots[screen].root;
        let redirect =
            ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_REDIRECT);
        conn.change_window_attributes(root, &redirect)
            .expect("request")
            .check()
            .expect("no other window manager is running");
        Self { conn, root }
    }

    fn window(&self) -> Window {
        let id = self.conn.generate_id().expect("window id");
        self.conn
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                id,
                self.root,
                0,
                0,
                10,
                10,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new(),
            )
            .expect("create window");
        self.conn.sync().expect("window created");
        id
    }

    fn atom(&self, name: &str) -> u32 {
        self.conn
            .intern_atom(false, name.as_bytes())
            .expect("intern request")
            .reply()
            .expect("intern reply")
            .atom
    }

    fn requests(&self, window: Window, count: usize) -> Vec<(String, [u32; 5])> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        while seen.len() < count && Instant::now() < deadline {
            match self.conn.poll_for_event().expect("event") {
                Some(Event::ClientMessage(e)) if e.window == window => {
                    let name = self
                        .conn
                        .get_atom_name(e.type_)
                        .expect("atom name request")
                        .reply()
                        .expect("atom name reply")
                        .name;
                    seen.push((
                        String::from_utf8(name).expect("ASCII atom"),
                        e.data.as_data32(),
                    ));
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        seen
    }
}

fn request(name: &str, data: [u32; 5]) -> (String, [u32; 5]) {
    (name.to_string(), data)
}

#[test]
#[ignore = "needs an X server: run with `xvfb-run -a cargo test -- --ignored`"]
fn placing_windows_asks_the_window_manager_in_a_safe_order() {
    let wm = FakeWindowManager::start();
    let (vert, horz) = (
        wm.atom("_NET_WM_STATE_MAXIMIZED_VERT"),
        wm.atom("_NET_WM_STATE_MAXIMIZED_HORZ"),
    );
    let reborn = X11::connect(None).expect("reborn connects");

    let maximized = wm.window();
    let target = Placement {
        geometry: Geometry {
            x: 30,
            y: 40,
            width: 500,
            height: 200,
        },
        desktop: Some(3),
        maximized: true,
    };
    reborn.place(maximized, &target).expect("placement is sent");
    assert_eq!(
        wm.requests(maximized, 3),
        vec![
            request("_NET_WM_DESKTOP", [3, PAGER, 0, 0, 0]),
            request(
                "_NET_MOVERESIZE_WINDOW",
                [
                    NORTH_WEST_GRAVITY | X_Y_WIDTH_HEIGHT | PAGER << 12,
                    30,
                    40,
                    500,
                    200
                ]
            ),
            request("_NET_WM_STATE", [1, vert, horz, PAGER, 0]),
        ],
        "workspace, then the normal geometry, then maximize"
    );

    let normal = wm.window();
    let target = Placement {
        geometry: Geometry {
            x: -20,
            y: 0,
            width: 300,
            height: 100,
        },
        desktop: None,
        maximized: false,
    };
    reborn.place(normal, &target).expect("placement is sent");
    assert_eq!(
        wm.requests(normal, 2),
        vec![
            request("_NET_WM_STATE", [0, vert, horz, PAGER, 0]),
            request(
                "_NET_MOVERESIZE_WINDOW",
                [
                    NORTH_WEST_GRAVITY | X_Y_WIDTH_HEIGHT | PAGER << 12,
                    u32::from_ne_bytes((-20i32).to_ne_bytes()),
                    0,
                    300,
                    100
                ]
            ),
        ],
        "no workspace request when unknown, unmaximize before moving, negative positions kept"
    );
}
