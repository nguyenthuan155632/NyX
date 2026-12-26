use super::*;

pub(crate) use crate::capture::{Buttons, Capture};

/// Protocol code of a mouse button: 0 left, 1 middle, 2 right.
pub(super) fn button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        _ => None,
    }
}

/// Pixel offset of `p` from `origin` for the pixel reports of mode 1016,
/// kept inside a grid of `cells` cells of `cell` pixels: the size the PTY
/// reports. The pane rect can be up to a cell wider, as the grid is floored.
pub(crate) fn report_pixel(p: f32, origin: f32, cells: usize, cell: u16) -> usize {
    let last = (cells * usize::from(cell)).saturating_sub(1);
    ((p - origin).max(0.0) as usize).min(last)
}

/// Scrolls an open menu in a window at scale `s` with `height` points for
/// it; whether it moved.
pub(super) fn scroll_menu<T, R: sidebar_menu::Row>(menu: &mut sidebar_menu::Menu<T, R>, delta: MouseScrollDelta, s: f32, height: f32) -> bool {
    let steps = match delta {
        MouseScrollDelta::LineDelta(_, y) => {
            menu.scroll_px = 0.0;
            -y.round() as i32
        }
        MouseScrollDelta::PixelDelta(p) => wheel_steps(&mut menu.scroll_px, -p.y, (sidebar_menu::ITEM_H * s) as f64),
    };
    menu.scroll(steps as isize, height)
}

/// Whole `step`s in the pixel deltas added up in `acc`, which keeps the
/// rest for the next delta. A delta the other way drops the rest first, so
/// turning back scrolls after a full step, as going the first way did, and
/// a swipe never scrolls the wrong way at its start.
///
/// The rest is not dropped when a gesture starts: winit reports the start
/// of a swipe's momentum as a start too, and a swipe would then lose up to
/// a step where the finger lifts.
pub(crate) fn wheel_steps(acc: &mut f64, delta: f64, step: f64) -> i32 {
    if delta * *acc < 0.0 {
        *acc = 0.0;
    }
    *acc += delta;
    let n = (*acc / step).trunc();
    *acc -= n * step;
    n as i32
}

/// The wheel delta over a pane while Shift is held. macOS turns Shift+wheel
/// from an ordinary mouse into a horizontal scroll; panes only scroll
/// vertically, so a purely horizontal delta counts as a vertical one.
pub(crate) fn shift_wheel(delta: MouseScrollDelta) -> MouseScrollDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, 0.0) => MouseScrollDelta::LineDelta(0.0, x),
        MouseScrollDelta::PixelDelta(p) if p.y == 0.0 => {
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, p.x))
        }
        delta => delta,
    }
}

/// Whether Shift makes a click or drag select text in a pane whose program
/// wants the mouse, rather than go to the program. Not in an editor
/// (?5522): it gets Shift-clicks with the shift bit, to extend its own
/// selection.
pub(crate) fn shift_selects(mode: TermMode, mods: ModifiersState) -> bool {
    mods.shift_key() && !input::editor_mode(mode)
}

/// Whether Shift+click at `click` keeps the selection's `start` (and moves
/// its end), rather than keeping its `end`: the end farther from the click,
/// in text order, stays put.
pub(crate) fn extend_keeps_start(start: Point, end: Point, click: Point, cols: usize) -> bool {
    let at = |p: Point| i64::from(p.line) * cols as i64 + p.col as i64;
    (at(click) - at(start)).abs() >= (at(click) - at(end)).abs()
}
