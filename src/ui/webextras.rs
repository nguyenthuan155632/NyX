//! More bands of a web pane: address suggestions, find in page, downloads,
//! a page's own dialogs, the lists of history, bookmarks and downloads, and
//! the small buttons these add to the toolbar.
//!
//! Each band has a function that says how high it is in the room there is
//! (0 when it does not fit) and one that draws it into a rect of that
//! height. A band drawn into less takes less, or nothing. All of it is
//! docked: a web view lies over everything NyX draws. Names, titles,
//! messages and addresses come from pages and servers, so they are cleaned
//! and cut as `webpane` does it.
//!
//! What was drawn answers to a `Hit` of this file; `ui::Hit` knows the pane.

use super::git::widgets::{
    self, AMBER, BLUE, BORDER, ButtonSize, DANGER, DIM, DIM_RAISED, DIM_SELECTED, HOVER, MINT, ORANGE, PURPLE, SELECTED, SELECTED_BORDER, SURFACE_1,
    SURFACE_2, TEXT, TEXT_2, WINDOW, checkbox, cut_middle, framed, quad, text, text_cut,
};
use super::git::{ButtonView, Icon};
use super::webpane::{BUTTON_H, Button, DISABLED, Glyph, LINE_CHARS, Look, NARROW, Pen, Runs, clean, draw_runs, glyph, head, keep_end, parts, wrap};
use super::{Hit as UiHit, TabEdit, Ui, tab_field};
use crate::browsing::Engine;
use crate::scene::{Font, Measure, Prim, Rect, Rgba};
use crate::webview::browser::MOST_COUNTED;

mod bands;
mod dialog;
mod list;
#[cfg(test)]
mod tests;

pub use bands::*;
pub use dialog::*;
pub use list::*;

// Design sizes, in points; they are multiplied by the scale at use.

/// Under this width a band is not drawn: no words would fit.
const LEAST_W: f32 = 90.0;
/// Space above and below the rows of a band.
const BAND_PAD: f32 = 6.0;
const SUGGESTION_ROW: f32 = 30.0;
const SUGGESTIONS: usize = 6;
const FIND_H: f32 = 40.0;
const DOWNLOAD_ROW: f32 = 34.0;
const DOWNLOADS: usize = 3;
/// The line that counts the downloads not shown.
const MORE_ROW: f32 = 20.0;
/// Space around the words of a dialog, as around a prompt's.
const PAD: f32 = 15.0;
const TOP: f32 = 13.0;
const LINE: f32 = 20.0;
const FIELD_H: f32 = 28.0;
const TICK_ROW: f32 = 26.0;
const MESSAGE_LINES: usize = 8;
/// Most characters of a page's message that are looked at.
const MESSAGE_CHARS: usize = 4096;
const LIST_HEADER: f32 = 52.0;
/// The title and the filter on lines of their own.
const LIST_HEADER_NARROW: f32 = 84.0;
const LIST_ROW: f32 = 32.0;
const DAY_ROW: f32 = 30.0;
const LIST_TOP: f32 = 6.0;
const LIST_BOTTOM: f32 = 8.0;

/// What answers a click in these bands. Rows are counted from 0 through
/// the whole list, also when only some of them show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hit {
    #[default]
    None,
    Suggestion(usize),
    FindField,
    FindPrevious,
    FindNext,
    FindClose,
    DownloadCancel(usize),
    /// Show in Finder.
    DownloadShow(usize),
    /// The × that clears the band.
    DownloadsClear,
    DialogField,
    DialogCancel,
    DialogOk,
    /// The box "Stop this page asking".
    DialogStop,
    ListFilter,
    ListRow(usize),
    /// Show in Finder, for a row of the downloads.
    ListShow(usize),
    /// "Clear…" of the history (opens the sheet), "Clear" of the downloads.
    ListClear,
    ClearHistory,
    ClearCookies,
    ClearCache,
    ClearAgents,
    ClearChrome,
    ClearCancel,
    ClearGo,
    Star,
    Shield,
    Bigger,
}

/// Hit regions, none over another.
pub type Hits = Vec<(Rect, Hit)>;

// Pieces --------------------------------------------------------------------

/// Whether a band `h` high can be drawn in `r`.
fn fits(ui: &Ui, r: Rect, h: f32) -> bool {
    h > 0.0 && r.w >= LEAST_W * ui.s && r.h + 0.5 >= h
}

/// The fill behind a button that is only its glyph, and the glyph's colour.
fn button_ink(ui: &Ui, out: &mut Vec<Prim>, r: Rect, hover: bool, on: bool) -> Rgba {
    if hover && on {
        quad(out, r, 7.0 * ui.s, HOVER);
    }
    match (on, hover) {
        (false, _) => DISABLED,
        (true, false) => TEXT_2,
        (true, true) => TEXT,
    }
}

/// The toolbar's 26 point button, its left edge at `x`; dead when not `on`.
fn icon_button(ui: &Ui, out: &mut Vec<Prim>, hits: &mut Hits, (x, cy): (f32, f32), g: Glyph, (hit, hover): (Hit, Hit), on: bool) {
    let s = ui.s;
    let r = Rect::new(x, cy - 13.0 * s, 26.0 * s, 26.0 * s);
    let c = button_ink(ui, out, r, hover == hit, on);
    glyph(out, g, r.x + 5.5 * s, cy - 7.5 * s, 15.0 * s, c);
    if on {
        hits.push((r, hit));
    }
}

/// A small button that is one word.
fn word_button(label: &str) -> ButtonView {
    ButtonView { label: label.to_string(), ..ButtonView::default() }
}

/// Draws an answer of a prompt that belongs to this file's `Hit`; `None`:
/// it does not work now.
fn answer(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, b: &Button, r: Rect, (hit, hover): (Option<Hit>, Hit), keys: bool) {
    // The button asks `ui` whether the mouse is on it, and registers itself
    // there, in the window's own terms: both are said for it here.
    let (was, count) = (ui.hover, ui.hits.len());
    ui.hover = if hit == Some(hover) { (b.hit)(0) } else { UiHit::None };
    b.draw(ui, out, r, 0, keys);
    ui.hover = was;
    ui.hits.truncate(count);
    if let Some(hit) = hit {
        hits.push((r, hit));
    }
}

/// Where `buttons` go in a band `w` wide, from the top of their row: side
/// by side at the right, or each on a row of its own; and their height.
fn answer_rows(ui: &mut Ui, w: f32, buttons: &[Button]) -> (Vec<Rect>, f32) {
    let s = ui.s;
    let (pad, gap, h) = (PAD * s, 8.0 * s, BUTTON_H * s);
    let inner = (w - 2.0 * pad).max(0.0);
    let widths: Vec<f32> = buttons.iter().map(|b| b.width(ui).min(inner)).collect();
    let all = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    let mut out = Vec::new();
    if all <= inner {
        let mut x = w - pad - all;
        for bw in widths {
            out.push(Rect::new(x, 0.0, bw, h));
            x += bw + gap;
        }
        return (out, h);
    }
    let mut y = 0.0;
    for bw in widths {
        out.push(Rect::new(w - pad - bw, y, bw, h));
        y += h + gap;
    }
    (out, (y - gap).max(0.0))
}

/// `edit` with its text cleaned: a page can fill a field in.
fn cleaned(edit: &TabEdit) -> TabEdit {
    let at = |i: usize| clean(edit.text.get(..i).unwrap_or(&edit.text)).len();
    TabEdit { text: clean(&edit.text), caret: at(edit.caret), selected: edit.selected, preedit: edit.preedit.map(|(a, b)| (at(a), at(b))) }
}

/// A text field with its caret, and `empty` in it while it has no text.
/// Without the `keys` it is only its text: a caret says where letters go,
/// and an input method composes at it.
/// The tabs' field draws in the layer itself, so `out` goes there first.
fn field(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, edit: &TabEdit, r: Rect, (hit, keys): (Hit, bool), empty: &str) {
    let s = ui.s;
    if r.w < 24.0 * s {
        return;
    }
    if !keys {
        still_field(ui, out, edit, r, empty);
        hits.push((r, hit));
        return;
    }
    ui.under.append(out);
    let count = ui.hits.len();
    tab_field(ui, &cleaned(edit), r, 13.0 * s);
    ui.hits.truncate(count);
    if edit.text.is_empty() {
        text_cut(ui, out, r.x + 9.0 * s, r.y + r.h / 2.0, empty, (Font::Ui, 12.5 * s, DIM), r.w - 18.0 * s);
    }
    hits.push((r, hit));
}

/// A field that does not have the keys.
pub(super) fn still_field(ui: &mut Ui, out: &mut Vec<Prim>, edit: &TabEdit, r: Rect, empty: &str) {
    let s = ui.s;
    framed(out, r, 6.0 * s, WINDOW, BORDER, ui.hair);
    let (says, c) = if edit.text.is_empty() { (empty.to_string(), DIM) } else { (head(&clean(&edit.text), LINE_CHARS), TEXT_2) };
    text_cut(ui, out, r.x + 9.0 * s, r.y + r.h / 2.0, &says, (Font::Ui, 12.5 * s, c), r.w - 18.0 * s);
}

/// Where a page or a file is from.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A whole address; its host is drawn bold.
    Address(String),
    /// Only a host.
    Host(String),
}

impl Default for Place {
    fn default() -> Self {
        Place::Address(String::new())
    }
}

impl Place {
    /// The host, and what follows it. Without a host (`about:blank`) the
    /// second is the whole address.
    fn host_and_rest(&self) -> (String, String) {
        match self {
            Place::Address(url) => {
                let url = clean(url);
                let p = parts(&url);
                (p.host.to_string(), head(p.path, LINE_CHARS))
            }
            Place::Host(host) => (clean(host), String::new()),
        }
    }
}

/// How a row's title and place are drawn.
#[derive(Clone, Copy)]
struct Words {
    ink: Rgba,
    quiet: Rgba,
    narrow: bool,
    /// The title is a file's name: it keeps its end, where the kind of file
    /// is said, and comes before the host.
    file: bool,
}

/// A title and then its address, on one line in `max`. The path gives way
/// first, then the title; a host loses only its start.
fn title_and_place(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy, max): (f32, f32, f32), title: &str, place: &Place, how: Words) {
    let s = ui.s;
    if max <= 0.0 {
        return;
    }
    let (name, bold, dim) = ((Font::UiMedium, 13.0 * s, how.ink), (Font::MonoBold, 12.0 * s, how.ink), (Font::Mono, 12.0 * s, how.quiet));
    let (host, path) = place.host_and_rest();
    let mut host = keep_end(ui, &host, bold.0, bold.1, max);
    let mut hw = ui.width(&host, bold.0, bold.1);
    let pw = ui.width(&path, dim.0, dim.1);
    let title = head(clean(title).trim(), LINE_CHARS);
    let gap = 10.0 * s;
    if how.file && max - hw - gap < 60.0 * s {
        host.clear();
        hw = 0.0;
    }
    // What the address must have, and the rest it would like.
    let least = if host.is_empty() { pw.min(80.0 * s) } else { hw };
    let rest = if how.narrow && !host.is_empty() { 0.0 } else { hw + pw - least };
    let room = if least > 0.0 { max - least - gap } else { max };
    let mut at = 0.0;
    if !title.is_empty() && (room >= 40.0 * s || least <= 0.0) {
        let most = room.min((max * 0.55).max(room - rest));
        at = if how.file {
            let shown = cut_middle(ui, &title, name.0, name.1, most);
            let w = ui.width(&shown, name.0, name.1);
            text(out, x, cy, shown, name, Some(most));
            w
        } else {
            text_cut(ui, out, x, cy, &title, name, most)
        };
        at += gap;
    }
    if !host.is_empty() {
        text(out, x + at, cy, host.clone(), bold, Some(max - at));
        at += hw;
    }
    let room = max - at;
    if !path.is_empty() && room > 0.0 && (host.is_empty() || (!how.narrow && (pw <= room || room >= 24.0 * s))) {
        text_cut(ui, out, x + at, cy, &path, dim, room);
    }
}

/// The unit a size is said in: its bytes, its name and its decimals.
fn unit(bytes: u64) -> (f64, &'static str, usize) {
    match bytes {
        1 => (1.0, "byte", 0),
        0..1_000 => (1.0, "bytes", 0),
        1_000..999_500 => (1e3, "KB", 0),
        999_500..999_950_000 => (1e6, "MB", 1),
        999_950_000..999_950_000_000 => (1e9, "GB", 1),
        _ => (1e12, "TB", 1),
    }
}

/// `8.4 MB`, counted as Finder counts.
pub fn size_words(bytes: u64) -> String {
    let (u, name, decimals) = unit(bytes);
    format!("{:.*} {name}", decimals, bytes as f64 / u)
}

/// `1.2 of 8.4 MB`, or only what has come when the total is not known.
pub fn progress_words(done: u64, total: Option<u64>) -> String {
    let Some(total) = total else {
        return size_words(done);
    };
    let (u, name, decimals) = unit(total);
    format!("{:.*} of {:.*} {name}", decimals, done as f64 / u, decimals, total as f64 / u)
}

// The toolbar's additions ---------------------------------------------------

/// A small button of the toolbar, and what it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// The page is a bookmark.
    Star(bool),
    /// Ads are blocked on this site.
    Shield(bool),
    /// The pane fills the tab now, so the button makes it small again.
    Bigger(bool),
}

/// Draws `tool` in the square `r` (26 points in the toolbar) and says what
/// it answers to; `None` when there is no room.
pub(super) fn draw_tool(ui: &Ui, out: &mut Vec<Prim>, r: Rect, tool: Tool, hover: Hit) -> Option<(Rect, Hit)> {
    if r.w < 8.0 * ui.s || r.h < 8.0 * ui.s {
        return None;
    }
    let hit = match tool {
        Tool::Star(_) => Hit::Star,
        Tool::Shield(_) => Hit::Shield,
        Tool::Bigger(_) => Hit::Bigger,
    };
    let ink = button_ink(ui, out, r, hover == hit, true);
    let size = (15.0 * ui.s).min(r.w).min(r.h);
    let (x, y) = (r.x + (r.w - size) / 2.0, r.y + (r.h - size) / 2.0);
    match tool {
        Tool::Star(on) => star(out, x, y, size, if on { AMBER } else { ink }, on),
        Tool::Shield(on) => {
            let mut p = Pen { out, x, y, u: size / 24.0, c: if on { ink } else { AMBER } };
            p.line(&[(12.0, 3.5), (19.0, 6.0), (19.0, 12.0), (16.5, 17.0), (12.0, 20.5), (7.5, 17.0), (5.0, 12.0), (5.0, 6.0), (12.0, 3.5)]);
            if on {
                p.line(&[(9.0, 11.5), (11.5, 14.0), (15.5, 9.5)]);
            } else {
                p.line(&[(3.0, 3.0), (21.0, 21.0)]);
            }
        }
        Tool::Bigger(on) => {
            let mut p = Pen { out, x, y, u: size / 24.0, c: ink };
            if on {
                p.line(&[(20.0, 10.0), (14.0, 10.0), (14.0, 4.0)]);
                p.line(&[(4.0, 14.0), (10.0, 14.0), (10.0, 20.0)]);
            } else {
                p.line(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
                p.line(&[(10.0, 20.0), (4.0, 20.0), (4.0, 14.0)]);
            }
            p.line(&[(20.0, 4.0), (14.0, 10.0)]);
            p.line(&[(4.0, 20.0), (10.0, 14.0)]);
        }
    }
    Some((r, hit))
}

/// A star in a square of `size`, only its edge unless `full`.
fn star(out: &mut Vec<Prim>, x: f32, y: f32, size: f32, c: Rgba, full: bool) {
    let mut p = Pen { out, x, y, u: size / 24.0, c };
    // Quads have no slanted edges: smaller stars fill the large one.
    let scales: &[f32] = if full { &[1.0, 0.7, 0.4] } else { &[1.0] };
    for &k in scales {
        let points: Vec<(f32, f32)> = (0..=10)
            .map(|i| {
                let a = (i as f32 * 36.0 - 90.0).to_radians();
                let d = if i % 2 == 0 { 9.0 } else { 4.2 } * k;
                (12.0 + d * a.cos(), 12.5 + d * a.sin())
            })
            .collect();
        p.line(&points);
    }
    if full {
        quad(p.out, Rect::new(x + 10.5 * p.u, y + 11.0 * p.u, 3.0 * p.u, 3.0 * p.u), 1.5 * p.u, c);
    }
}

const PRIVATE: &str = "Private";

/// The width of a label that says what kind of pane it is.
fn label_width(ui: &mut Ui, says: &str) -> f32 {
    let s = ui.s;
    ui.width(says, Font::UiMedium, 11.5 * s) + 16.0 * s
}

/// Draws it with its left edge at `x`; the width drawn, 0 when `max` is
/// less than all of it.
pub(super) fn draw_private(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, max: f32) -> f32 {
    draw_label(ui, out, (x, cy), max, PRIVATE, (BLUE, BLUE))
}

/// The same for what draws the pane's page, which is a button; where it is,
/// `None` when `max` is less than all of it.
pub(super) fn draw_engine(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy): (f32, f32), max: f32, engine: Engine, hover: bool) -> Option<Rect> {
    let w = draw_label(ui, out, (x, cy), max, engine.name(), if hover { (TEXT, DISABLED) } else { (TEXT_2, BORDER) });
    (w > 0.0).then(|| Rect::new(x, cy - 10.0 * ui.s, w, 20.0 * ui.s))
}

fn draw_label(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy): (f32, f32), max: f32, says: &str, (color, edge): (Rgba, Rgba)) -> f32 {
    let s = ui.s;
    let w = label_width(ui, says);
    if w > max + 0.5 {
        return 0.0;
    }
    framed(out, Rect::new(x, cy - 10.0 * s, w, 20.0 * s), 10.0 * s, WINDOW, edge, ui.hair);
    text(out, x + 8.0 * s, cy, says, (Font::UiMedium, 11.5 * s, color), None);
    w
}
