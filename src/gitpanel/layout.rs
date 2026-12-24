//! The sizes of the panel and of its parts, and the heights and stops
//! of a list's rows.

use super::*;

/// Width of the panel in points, and below which window width it is
/// narrower.
pub const WIDTH: f32 = 640.0;
pub const NARROW_WIDTH: f32 = 520.0;
pub const NARROW_BELOW: f32 = 1180.0;
/// Below this window width the panel lies over the panes instead of
/// taking width from them.
pub const OVERLAY_BELOW: f32 = 1000.0;
/// The sections' rail on the panel's left.
pub const RAIL_W: f32 = 56.0;
/// The header (name, branch, sync) and its rule; the footer of key
/// hints.
pub const HEADER_H: f32 = 50.0;
pub const FOOTER_H: f32 = 34.0;
/// Around the body, and between its parts (filter, banner, list).
pub const PAD: f32 = 14.0;
pub const GAP: f32 = 12.0;
pub const FILTER_H: f32 = 30.0;
pub const BANNER_H: f32 = 40.0;
/// The line under stale rows saying what still works.
pub const FOOTNOTE_H: f32 = 40.0;

/// The shortcuts sheet: its title, a group's title and one row.
pub const SHEET_HEAD: f32 = 64.0;
pub const SHEET_GROUP: f32 = 45.0;
pub const SHEET_ROW: f32 = 24.0;
pub const SHEET_GAP: f32 = 18.0;

/// The panel's width in a window `window` points wide (not expanded).
pub fn width(window: f32) -> f32 {
    let w = if window < NARROW_BELOW { NARROW_WIDTH } else { WIDTH };
    w.min(window.max(0.0))
}

/// How the panel sits in a window `window` points wide.
pub fn mode(window: f32, expanded: bool) -> Mode {
    if expanded {
        Mode::Full
    } else if window < OVERLAY_BELOW {
        Mode::Overlay
    } else {
        Mode::Docked
    }
}

/// Points the panes give up to the panel: its width while it is open in a
/// window wide enough to dock it, else 0. Expanding it covers the panes
/// rather than taking more from them, so they keep their size.
pub fn docked(open: bool, window: f32) -> f32 {
    if open && window >= OVERLAY_BELOW { width(window) } else { 0.0 }
}

/// Height of the panel in a window `window` points tall: between the
/// title bar and the status bar.
pub fn panel_height(window: f32) -> f32 {
    crate::ui::content_rect(0.0, window, 1.0).h
}

/// Height of the body (right of the rail, between header and footer).
pub fn body_height(window: f32) -> f32 {
    (panel_height(window) - HEADER_H - FOOTER_H).max(0.0)
}

/// What a screen puts above its list: the filter field and the banner.
pub fn above_list(view: &ScreenView) -> f32 {
    view.filter.as_ref().map_or(0.0, |_| FILTER_H + GAP) + view.banner.as_ref().map_or(0.0, |_| BANNER_H + GAP)
}

/// Height of the list of `view` in a window `window` points tall.
pub fn list_height(window: f32, view: &ScreenView) -> f32 {
    let below = view.footnote.as_ref().map_or(0.0, |_| FOOTNOTE_H) + view.bar.as_ref().map_or(0.0, |b| b.height());
    // The Commits screen's detail is under its list.
    let below = below + if let Body::Commits(c) = &view.body { c.below } else { 0.0 };
    (body_height(window) - 2.0 * PAD - above_list(view) - below).max(0.0)
}

/// The heights of the rows of `view`, in points; none unless it lists rows.
pub fn heights(view: &ScreenView) -> Vec<f32> {
    match &view.body {
        Body::Rows(rows) => rows.iter().map(|r| r.height()).collect(),
        Body::Window(w) => w.heights.clone(),
        Body::Commits(c) => c.heights.clone(),
        _ => Vec::new(),
    }
}

/// Which rows of `view` can be selected (not a group's label, not a card).
pub fn stops(view: &ScreenView) -> Vec<bool> {
    match &view.body {
        Body::Rows(rows) => rows.iter().map(|r| r.selectable()).collect(),
        Body::Window(w) => w.stops.clone(),
        Body::Commits(c) => c.stops.clone(),
        _ => Vec::new(),
    }
}

/// The body is a list the panel moves in (else keys and the wheel go to
/// the screen: a diff scrolls itself).
pub fn has_list(view: &ScreenView) -> bool {
    matches!(view.body, Body::Rows(_) | Body::Window(_)) || matches!(&view.body, Body::Commits(c) if c.list_keys)
}

/// Height of the shortcuts sheet's content.
pub fn sheet_height(groups: &[SheetGroup]) -> f32 {
    let n = groups.len();
    SHEET_HEAD + groups.iter().map(|g| SHEET_GROUP + g.rows.iter().map(|r| sheet_row_height(&r.1)).sum::<f32>()).sum::<f32>() + SHEET_GAP * n.saturating_sub(1) as f32
}

/// A line of a sheet's row past its first.
pub const SHEET_LINE: f32 = 18.0;

/// Height of a sheet's row saying `what` (its lines split by `\n`).
pub fn sheet_row_height(what: &str) -> f32 {
    SHEET_ROW + what.matches('\n').count() as f32 * SHEET_LINE
}

/// The sheet's rows too long for their column (the narrow panel) wrapped
/// onto more lines (`\n`), never cut with "…": the column after the keys
/// in a body `width` points wide, as `ui::git::draw_sheet` lays it out
/// (keys by the mono font's advance `mono`).
pub(super) fn sheet_wrap(groups: &mut [SheetGroup], width: f32, mono: f32) {
    // A keycap: its keys at 11 pt, 10 pt of room, at least 20 wide; 3
    // between two.
    let keys_w = |keys: &[String]| keys.iter().map(|k| (markdown::width(k, 11.0, Some(mono)) + 10.0).max(20.0)).sum::<f32>() + 3.0 * keys.len().saturating_sub(1) as f32;
    let widest = groups.iter().flat_map(|g| &g.rows).map(|(k, _)| keys_w(k)).fold(0.0, f32::max);
    let col = 84.0f32.max(widest + 12.0).min(width * 0.5);
    let room = width - 32.0 - col;
    if room <= 40.0 {
        return;
    }
    for (_, what) in groups.iter_mut().flat_map(|g| g.rows.iter_mut()) {
        let lines = markdown::wrap_plain(what, 13.0, room);
        if lines.len() > 1 {
            *what = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n");
        }
    }
}
