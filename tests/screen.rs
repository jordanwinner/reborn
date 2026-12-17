use reborn::screen::{self, Geometry, Monitor};

fn rect(x: i32, y: i32, width: u32, height: u32) -> Geometry {
    Geometry {
        x,
        y,
        width,
        height,
    }
}

fn monitor(name: &str, area: Geometry, primary: bool) -> Monitor {
    Monitor {
        name: name.to_string(),
        area,
        primary,
    }
}

fn laptop_and_external() -> Vec<Monitor> {
    vec![
        monitor("eDP-1", rect(0, 0, 1920, 1080), true),
        monitor("HDMI-1", rect(1920, 0, 1920, 1080), false),
    ]
}

#[test]
fn a_window_is_on_the_monitor_it_overlaps_most() {
    let monitors = laptop_and_external();
    let found = screen::locate(rect(1700, 100, 800, 600), &monitors).expect("on a monitor");
    assert_eq!(
        found.name, "HDMI-1",
        "580 px on HDMI-1 beats 220 px on eDP-1"
    );
}

#[test]
fn a_window_off_every_monitor_is_nowhere() {
    assert_eq!(
        screen::locate(rect(5000, 5000, 100, 100), &laptop_and_external()),
        None,
        "no overlap, no monitor"
    );
}

#[test]
fn a_visible_window_stays_where_it_was() {
    let monitors = laptop_and_external();
    let window = rect(2000, 100, 800, 600);
    assert_eq!(
        screen::relocate(window, Some(&monitors[1]), &monitors),
        window,
        "same monitor, same place"
    );
}

#[test]
fn an_unplugged_monitor_sends_its_windows_to_the_primary_one() {
    let before = laptop_and_external();
    let now = vec![monitor("eDP-1", rect(0, 0, 1920, 1080), true)];
    assert_eq!(
        screen::relocate(rect(2000, 100, 800, 600), Some(&before[1]), &now),
        rect(80, 100, 800, 600),
        "same place relative to the monitor, on the primary one"
    );
}

#[test]
fn a_moved_monitor_takes_its_windows_along() {
    let before = laptop_and_external();
    let now = vec![
        monitor("eDP-1", rect(0, 0, 1920, 1080), true),
        monitor("HDMI-1", rect(-1920, 0, 1920, 1080), false),
    ];
    assert_eq!(
        screen::relocate(rect(2000, 100, 800, 600), Some(&before[1]), &now),
        rect(-1840, 100, 800, 600),
        "the external monitor is now on the left"
    );
}

#[test]
fn a_window_larger_than_the_remaining_screen_is_shrunk_to_fit() {
    let before = [monitor("DP-1", rect(0, 0, 2560, 1440), true)];
    let now = vec![monitor("eDP-1", rect(0, 0, 1366, 768), true)];
    assert_eq!(
        screen::relocate(rect(0, 0, 2560, 1440), Some(&before[0]), &now),
        rect(0, 0, 1366, 768),
        "never larger than the screen"
    );
}

#[test]
fn a_window_hanging_off_the_edge_is_pulled_back_inside() {
    let monitors = vec![monitor("eDP-1", rect(0, 0, 1920, 1080), true)];
    assert_eq!(
        screen::relocate(rect(1800, -50, 800, 600), Some(&monitors[0]), &monitors),
        rect(1120, 0, 800, 600),
        "fully visible, as close as possible to where it was"
    );
}

#[test]
fn without_a_saved_monitor_the_window_stays_on_the_one_it_overlaps() {
    let monitors = laptop_and_external();
    let window = rect(2000, 100, 800, 600);
    assert_eq!(
        screen::relocate(window, None, &monitors),
        window,
        "already visible on HDMI-1"
    );
    assert_eq!(
        screen::relocate(rect(9000, 100, 800, 600), None, &monitors),
        rect(1120, 100, 800, 600),
        "lost windows come back on the primary monitor"
    );
}

#[test]
fn without_a_primary_monitor_the_first_one_is_used() {
    let before = laptop_and_external();
    let now = vec![monitor("DP-2", rect(0, 0, 1920, 1080), false)];
    assert_eq!(
        screen::relocate(rect(2000, 100, 800, 600), Some(&before[1]), &now),
        rect(80, 100, 800, 600),
        "some monitor is better than none"
    );
}

#[test]
fn without_any_monitor_nothing_is_changed() {
    let window = rect(2000, 100, 800, 600);
    assert_eq!(
        screen::relocate(window, None, &[]),
        window,
        "unknown layout, keep the geometry"
    );
}
