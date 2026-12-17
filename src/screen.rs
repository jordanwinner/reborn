use serde::{Deserialize, Serialize};

/// Position on the desktop (top-left corner) and size, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A screen of the desktop, named after its output (`eDP-1`, `HDMI-1`…).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Monitor {
    pub name: String,
    pub area: Geometry,
    pub primary: bool,
}

/// Where a window should go back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub geometry: Geometry,
    /// The workspace, or `None` to leave it where the window manager put it.
    pub desktop: Option<u32>,
    pub maximized: bool,
}

/// The monitor showing the largest part of `window`, if any part is visible.
#[must_use]
pub fn locate(window: Geometry, monitors: &[Monitor]) -> Option<&Monitor> {
    monitors
        .iter()
        .map(|m| (overlap(window, m.area), m))
        .filter(|&(area, _)| area > 0)
        .max_by_key(|&(area, _)| area)
        .map(|(_, m)| m)
}

/// Where `window`, saved while on `was_on`, should go on today's `monitors`.
///
/// It follows its monitor if that one is still connected, even moved; otherwise it goes to
/// the primary monitor at the same relative place. It is then shrunk and moved as little
/// as needed to be fully visible. Without any monitor, nothing is changed.
#[must_use]
pub fn relocate(window: Geometry, was_on: Option<&Monitor>, monitors: &[Monitor]) -> Geometry {
    let fallback = || {
        monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| monitors.first())
    };
    let (from, to) = match was_on {
        Some(old) => (
            (old.area.x, old.area.y),
            monitors
                .iter()
                .find(|m| m.name == old.name)
                .or_else(fallback),
        ),
        None => match locate(window, monitors) {
            Some(current) => ((current.area.x, current.area.y), Some(current)),
            None => ((0, 0), fallback()),
        },
    };
    let Some(to) = to else {
        return window;
    };
    let (x, width) = fit(
        i64::from(window.x) - i64::from(from.0),
        window.width,
        to.area.x,
        to.area.width,
    );
    let (y, height) = fit(
        i64::from(window.y) - i64::from(from.1),
        window.height,
        to.area.y,
        to.area.height,
    );
    Geometry {
        x,
        y,
        width,
        height,
    }
}

fn fit(offset: i64, length: u32, start: i32, size: u32) -> (i32, u32) {
    let length = length.min(size);
    let start = i64::from(start);
    let last = start + i64::from(size) - i64::from(length);
    let position = (start + offset).clamp(start, last);
    (i32::try_from(position).unwrap_or(i32::MAX), length)
}

fn overlap(a: Geometry, b: Geometry) -> i64 {
    let span = |a0: i32, a_len: u32, b0: i32, b_len: u32| {
        let end = (i64::from(a0) + i64::from(a_len)).min(i64::from(b0) + i64::from(b_len));
        (end - i64::from(a0.max(b0))).max(0)
    };
    span(a.x, a.width, b.x, b.width) * span(a.y, a.height, b.y, b.height)
}

/// A top-level window as announced by the window manager or the compositor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u64,
    pub instance: Option<String>,
    pub class: Option<String>,
    pub title: Option<String>,
    pub pid: Option<u32>,
    /// The workspace, or `None` when the window is on all of them or the manager does not say.
    pub desktop: Option<u32>,
    /// The outer corner of the frame, decorations included, and the size of the window itself.
    pub geometry: Geometry,
    pub maximized: bool,
}
