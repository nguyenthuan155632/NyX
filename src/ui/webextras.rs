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

// Suggestions ---------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    /// A bookmark, else a page of the history.
    pub bookmark: bool,
    pub title: String,
    pub url: String,
}

/// What the address being typed could be, under the toolbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestions {
    pub rows: Vec<Suggestion>,
    pub chosen: Option<usize>,
}

/// The rows that show in `max_h` and the height they take.
fn suggestion_rows(s: f32, w: f32, max_h: f32, v: &Suggestions) -> (usize, f32) {
    if w < LEAST_W * s {
        return (0, 0.0);
    }
    let height = |n: usize| ((2.0 * BAND_PAD + n as f32 * SUGGESTION_ROW) * s).round();
    let most = v.rows.len().min(SUGGESTIONS);
    (1..=most).rev().find(|&n| height(n) <= max_h + 0.5).map_or((0, 0.0), |n| (n, height(n)))
}

pub(super) fn suggestions_height(ui: &Ui, w: f32, max_h: f32, v: &Suggestions) -> f32 {
    suggestion_rows(ui.s, w, max_h, v).1
}

pub(super) fn draw_suggestions(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Suggestions, hover: Hit) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let (shown, h) = suggestion_rows(s, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    // The chosen one is always among those that show.
    let first = v.chosen.filter(|&c| c < v.rows.len()).map_or(0, |c| (c + 1).saturating_sub(shown));
    for (k, (i, row)) in v.rows.iter().enumerate().skip(first).take(shown).enumerate() {
        let at = Rect::new(r.x + 6.0 * s, r.y + (BAND_PAD + k as f32 * SUGGESTION_ROW) * s, r.w - 12.0 * s, SUGGESTION_ROW * s);
        let chosen = v.chosen == Some(i);
        let hit = Hit::Suggestion(i);
        row_fill(ui, out, at, chosen, hover == hit);
        let cy = at.y + at.h / 2.0;
        let quiet = if chosen { DIM_SELECTED } else { DIM_RAISED };
        if row.bookmark {
            star(out, at.x + 9.0 * s, cy - 7.0 * s, 14.0 * s, AMBER, true);
        } else {
            glyph(out, Glyph::Git(Icon::Clock), at.x + 9.0 * s, cy - 7.0 * s, 14.0 * s, quiet);
        }
        let x = at.x + 32.0 * s;
        let words = Words { ink: TEXT, quiet, narrow: r.w < NARROW * s, file: false };
        title_and_place(ui, out, (x, cy, at.x + at.w - 10.0 * s - x), &row.title, &Place::Address(row.url.clone()), words);
        hits.push((at, hit));
    }
    hits
}

/// A row's fill: the chosen one mint, the one under the mouse lighter.
fn row_fill(ui: &Ui, out: &mut Vec<Prim>, r: Rect, chosen: bool, hover: bool) {
    let radius = (6.0 * ui.s).min(r.h / 2.0);
    if chosen {
        framed(out, r, radius, SELECTED, SELECTED_BORDER, ui.hair);
    } else if hover {
        quad(out, r, radius, HOVER);
    }
}

// Find in page --------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Find {
    pub field: TabEdit,
    /// Which match is shown, from 1 (0: not known), and how many there are;
    /// `None` until the page has said.
    pub count: Option<(usize, usize)>,
}

pub(super) fn find_height(ui: &Ui, w: f32, max_h: f32) -> f32 {
    let h = (FIND_H * ui.s).round();
    if w >= LEAST_W * ui.s && h <= max_h + 0.5 { h } else { 0.0 }
}

/// How many matches there are, as far as they are counted.
fn matches(of: usize) -> String {
    let most = MOST_COUNTED as usize;
    if of > most { format!("{most}+") } else { of.to_string() }
}

/// `keys`: its field has the keyboard.
pub(super) fn draw_find(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Find, hover: Hit, keys: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let h = find_height(ui, r.w, r.h);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + (r.h - hair) / 2.0;
    let (x, mut end) = (r.x + 6.0 * s, r.x + r.w - 6.0 * s);
    let some = !v.field.text.is_empty() && v.count.is_none_or(|(_, of)| of > 0);
    // From the right. Without room the previous goes first, then the next.
    let tools = [
        (Icon::Cross, Hit::FindClose, true, 24.0),
        (Icon::ArrowDown, Hit::FindNext, some, 60.0),
        (Icon::ArrowUp, Hit::FindPrevious, some, 60.0),
    ];
    for (icon, hit, on, least) in tools {
        if end - 30.0 * s - x < least * s {
            break;
        }
        end -= 26.0 * s;
        icon_button(ui, out, &mut hits, (end, cy), Glyph::Git(icon), (hit, hover), on);
        end -= 4.0 * s;
    }
    let (says, c) = match v.count {
        _ if v.field.text.is_empty() => (String::new(), DIM_RAISED),
        None => (String::new(), DIM_RAISED),
        Some((_, 0)) => ("No matches".to_string(), ORANGE),
        Some((0, of)) => (format!("{} found", matches(of)), DIM_RAISED),
        Some((at, of)) => (format!("{at} of {}", matches(of)), DIM_RAISED),
    };
    let style = (Font::Ui, 12.5 * s, c);
    let w = ui.width(&says, style.0, style.1);
    if !says.is_empty() && end - x - w - 18.0 * s >= 60.0 * s {
        text(out, end - 6.0 * s - w, cy, says, style, None);
        end -= w + 16.0 * s;
    }
    let at = Rect::new(x, cy - FIELD_H * s / 2.0, end - x, FIELD_H * s);
    field(ui, out, &mut hits, &v.field, at, (Hit::FindField, keys), "Find in page");
    hits
}

// Downloads -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    Going { done: u64, total: Option<u64> },
    Done { size: u64 },
    /// Why, in words for the person.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub name: String,
    pub state: DownloadState,
}

/// The pane's downloads, the ones to show first at the front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Downloads {
    pub rows: Vec<Download>,
}

/// The height of the band beside a page that is to keep `page` of `max_h`:
/// rows go first, but one stays as long as there is room for it at all.
pub(super) fn downloads_beside(ui: &Ui, w: f32, max_h: f32, page: f32, v: &Downloads) -> f32 {
    let roomy = downloads_height(ui, w, max_h - page, v);
    if roomy > 0.0 || v.rows.is_empty() {
        return roomy;
    }
    let one = ((2.0 * BAND_PAD + DOWNLOAD_ROW + if v.rows.len() > 1 { MORE_ROW } else { 0.0 }) * ui.s).round();
    downloads_height(ui, w, max_h.min(one), v)
}

/// The rows that show in `max_h` and the height of the band.
fn download_rows(s: f32, w: f32, max_h: f32, v: &Downloads) -> (usize, f32) {
    if w < LEAST_W * s {
        return (0, 0.0);
    }
    let all = v.rows.len();
    let height = |n: usize| {
        let more = if all > n { MORE_ROW } else { 0.0 };
        ((2.0 * BAND_PAD + n as f32 * DOWNLOAD_ROW + more) * s).round()
    };
    (1..=all.min(DOWNLOADS)).rev().find(|&n| height(n) <= max_h + 0.5).map_or((0, 0.0), |n| (n, height(n)))
}

pub(super) fn downloads_height(ui: &Ui, w: f32, max_h: f32, v: &Downloads) -> f32 {
    download_rows(ui.s, w, max_h, v).1
}

/// `why` as it is shown.
fn reason(why: &str) -> String {
    let why = head(clean(why).trim(), LINE_CHARS);
    if why.is_empty() { "Failed".to_string() } else { why }
}

pub(super) fn draw_downloads(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Downloads, hover: Hit) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let (shown, h) = download_rows(s, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    let narrow = r.w < NARROW * s;
    quad(out, r, 0.0, SURFACE_1);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    let row_y = |k: usize| r.y + (BAND_PAD + k as f32 * DOWNLOAD_ROW) * s;
    let x = r.x + 34.0 * s;
    // The × is beside the first row; the others keep its room free too.
    let right = r.x + r.w - 6.0 * s - 26.0 * s;
    icon_button(ui, out, &mut hits, (right, row_y(0) + DOWNLOAD_ROW * s / 2.0), Glyph::Git(Icon::Cross), (Hit::DownloadsClear, hover), true);
    for (i, row) in v.rows.iter().take(shown).enumerate() {
        let (top, mid) = (row_y(i), row_y(i) + DOWNLOAD_ROW * s / 2.0);
        let mut end = right - 6.0 * s;
        let (icon, c, action) = match row.state {
            DownloadState::Going { .. } => (Icon::ArrowDown, BLUE, Some(("Cancel", Glyph::Git(Icon::Cross), Hit::DownloadCancel(i)))),
            DownloadState::Done { .. } => (Icon::Check, MINT, Some(("Show in Finder", Glyph::External, Hit::DownloadShow(i)))),
            DownloadState::Failed(_) => (Icon::Warning, DANGER, None),
        };
        // A × that stops this one and a × that clears all would look the
        // same side by side, so Cancel keeps its word where it can.
        if let Some((label, g, hit)) = action {
            let b = word_button(label);
            let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
            let word = !narrow || matches!(row.state, DownloadState::Going { .. });
            if word && end - w - 8.0 * s - x >= 60.0 * s {
                hits.push((widgets::button(ui, out, end - w, mid, &b, ButtonSize::Toolbar, hover == hit), hit));
                end -= w + 8.0 * s;
            } else if end - 34.0 * s - x >= 24.0 * s {
                icon_button(ui, out, &mut hits, (end - 26.0 * s, mid), g, (hit, hover), true);
                end -= 34.0 * s;
            }
        }
        let share = match row.state {
            DownloadState::Going { done, total: Some(total) } if total > 0 => Some((done as f64 / total as f64).clamp(0.0, 1.0) as f32),
            _ => None,
        };
        let cy = if share.is_some() { mid - 3.0 * s } else { mid };
        glyph(out, Glyph::Git(icon), r.x + 12.0 * s, cy - 7.0 * s, 14.0 * s, c);
        let room = end - x;
        if room <= 0.0 {
            continue;
        }
        if let Some(share) = share {
            let line = Rect::new(x, top + DOWNLOAD_ROW * s - 9.0 * s, room, 3.0 * s);
            quad(out, line, 1.5 * s, BORDER);
            quad(out, Rect { w: line.w * share, ..line }, (1.5 * s).min(line.w * share / 2.0), BLUE);
        }
        let (says, c, must) = match &row.state {
            DownloadState::Going { done, total } => (progress_words(*done, *total), DIM, false),
            DownloadState::Done { size } => (size_words(*size), DIM, false),
            DownloadState::Failed(why) => (reason(why), DANGER, true),
        };
        let name_room = room - trailing(ui, out, (x, cy, room), &says, c, must);
        let name = head(clean(&row.name).trim(), LINE_CHARS);
        let style = (Font::UiMedium, 13.0 * s, TEXT);
        let name = cut_middle(ui, &name, style.0, style.1, name_room);
        text(out, x, cy, name, style, Some(name_room));
    }
    if v.rows.len() > shown {
        let says = format!("+{} more", v.rows.len() - shown);
        let cy = row_y(shown) + MORE_ROW * s / 2.0;
        text_cut(ui, out, x, cy, &says, (Font::Ui, 12.0 * s, DIM), r.x + r.w - 12.0 * s - x);
    }
    hits
}

/// What a row says at its right end, in `room` from `x`, and the width
/// that takes with the gap before it. It is left out when little would be
/// left for the name, unless it `must` be said: then it is cut.
fn trailing(ui: &mut Ui, out: &mut Vec<Prim>, (x, cy, room): (f32, f32, f32), says: &str, c: Rgba, must: bool) -> f32 {
    let s = ui.s;
    let style = (Font::Ui, 12.0 * s, c);
    let gap = 10.0 * s;
    let mut w = ui.width(says, style.0, style.1);
    if must {
        w = w.min(room * 0.55);
    }
    let left = room - w - gap;
    if says.is_empty() || left < if must { 24.0 } else { 80.0 } * s {
        return 0.0;
    }
    text_cut(ui, out, x + room - w, cy, says, style, w);
    w + gap
}

// A page's dialogs ----------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub enum DialogKind {
    #[default]
    Alert,
    Confirm,
    /// With the text typed so far, which starts as what the page suggests.
    Prompt(TabEdit),
    /// Whether to leave the page. NyX's own words, not the page's.
    Leave,
}

/// What a page says or asks with `alert`, `confirm` or `prompt`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dialog {
    pub host: String,
    pub message: String,
    pub kind: DialogKind,
    /// The box "Stop this page asking", ticked or not, when it is offered.
    pub stop: Option<bool>,
}

const CANCEL: Button = Button { glyph: None, label: "Cancel", keys: "Esc", look: Look::Outline(TEXT), hit: UiHit::WebDeny };
const OK: Button = Button { glyph: None, label: "OK", keys: "↩", look: Look::Outline(MINT), hit: UiHit::WebOnce };
const STAY: Button = Button { label: "Stay", ..CANCEL };
const LEAVE: Button = Button { label: "Leave", ..OK };
const STOP: &str = "Stop this page asking";

/// A dialog laid out for a width, from its own top left corner.
struct DialogPlan {
    h: f32,
    title: Runs,
    lines: Vec<Runs>,
    lines_y: f32,
    field: Option<Rect>,
    tick: Option<Rect>,
    buttons: Vec<(Rect, Button, Hit)>,
}

/// `message` in at most `cap` lines, ended with "…" when there is more. The
/// page's own line breaks stay, but no more than one empty line in a row.
fn message_lines(ui: &mut Ui, message: &str, max: f32, cap: usize) -> Vec<Runs> {
    let mut out: Vec<Runs> = Vec::new();
    if cap == 0 {
        return out;
    }
    let style = (Font::Ui, 13.0 * ui.s, TEXT);
    let message = head(message.trim(), MESSAGE_CHARS);
    let mut more = false;
    for line in message.lines() {
        if out.len() == cap {
            more = true;
            break;
        }
        let line = clean(line);
        let line = line.trim_end();
        if line.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(Runs::new());
            }
            continue;
        }
        let (lines, left) = wrap(ui, &vec![(line.to_string(), style)], max, cap - out.len(), false);
        out.extend(lines);
        if left > 0 {
            more = true;
            break;
        }
    }
    if more && let Some(line) = out.last_mut() {
        match line.last_mut() {
            Some((t, _)) => {
                let end = t.trim_end().len();
                t.truncate(end);
                t.push('…');
            }
            None => line.push(("…".to_string(), style)),
        }
    }
    out
}

/// The dialog in `w`, with as many lines of its message as go in `max_h`;
/// `None` when not even its buttons and one line of it do: nobody is asked
/// a question without its words.
fn dialog_plan(ui: &mut Ui, w: f32, max_h: f32, v: &Dialog) -> Option<DialogPlan> {
    let s = ui.s;
    if w < LEAST_W * s {
        return None;
    }
    let (pad, inner) = (PAD * s, w - 2.0 * PAD * s);
    let (word, mono) = ((Font::UiMedium, 15.0 * s, TEXT), (Font::MonoBold, 15.0 * 0.94 * s, TEXT));
    let host = clean(&v.host);
    let title: Runs = if v.kind == DialogKind::Leave {
        vec![("Leave this page?".to_string(), word)]
    } else if host.trim().is_empty() {
        vec![("This page says".to_string(), word)]
    } else {
        let says = " says";
        let room = inner - ui.width(says, word.0, word.1);
        vec![(keep_end(ui, &host, mono.0, mono.1, room), mono), (says.to_string(), word)]
    };
    let answers: &[(Button, Hit)] = match v.kind {
        DialogKind::Alert => &[(OK, Hit::DialogOk)],
        DialogKind::Leave => &[(STAY, Hit::DialogCancel), (LEAVE, Hit::DialogOk)],
        DialogKind::Confirm | DialogKind::Prompt(_) => &[(CANCEL, Hit::DialogCancel), (OK, Hit::DialogOk)],
    };
    let buttons: Vec<Button> = answers.iter().map(|a| a.0).collect();
    let (rects, buttons_h) = answer_rows(ui, w, &buttons);
    let tick_w = 23.0 * s + ui.width(STOP, Font::Ui, 13.0 * s);
    // Beside the buttons when it fits there, else on a line of its own.
    let beside = rects.iter().all(|r| r.y == 0.0 && r.x - 14.0 * s - pad >= tick_w);
    let least = usize::from(!message_lines(ui, &v.message, inner, 1).is_empty());
    for cap in (least..=MESSAGE_LINES).rev() {
        let lines = message_lines(ui, &v.message, inner, cap);
        let mut h = (TOP + LINE) * s;
        let mut lines_y = h;
        if !lines.is_empty() {
            h += 5.0 * s;
            lines_y = h;
            h += lines.len() as f32 * LINE * s;
        }
        let mut field = None;
        if matches!(v.kind, DialogKind::Prompt(_)) {
            h += 8.0 * s;
            field = Some(Rect::new(pad, h, inner, FIELD_H * s));
            h += FIELD_H * s;
        }
        h += 12.0 * s;
        let mut tick = None;
        if v.stop.is_some() {
            if beside {
                tick = Some(Rect::new(pad, h + (BUTTON_H - TICK_ROW) / 2.0 * s, tick_w, TICK_ROW * s));
            } else {
                tick = Some(Rect::new(pad, h, tick_w.min(inner), TICK_ROW * s));
                h += (TICK_ROW + 8.0) * s;
            }
        }
        let placed = rects.iter().zip(answers).map(|(r, a)| (Rect { y: r.y + h, ..*r }, a.0, a.1)).collect();
        h = (h + buttons_h + TOP * s).ceil();
        if h <= max_h + 0.5 {
            return Some(DialogPlan { h, title, lines, lines_y, field, tick, buttons: placed });
        }
    }
    None
}

/// 0 when the pane is too small to answer the dialog in: the page waits, so
/// the app must answer it then, or give it more room.
pub(super) fn dialog_height(ui: &mut Ui, w: f32, max_h: f32, v: &Dialog) -> f32 {
    dialog_plan(ui, w, max_h, v).map_or(0.0, |p| p.h)
}

/// `focused`: the pane has the keyboard, so the buttons' keys work.
pub(super) fn draw_dialog(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Dialog, hover: Hit, focused: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let Some(plan) = dialog_plan(ui, r.w, r.h, v) else {
        return hits;
    };
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let at = |b: Rect| Rect { x: b.x + r.x, y: b.y + r.y, ..b };
    let (x, max) = (r.x + PAD * s, r.w - 2.0 * PAD * s);
    draw_runs(ui, out, x, r.y + (TOP + LINE / 2.0) * s, &plan.title, max);
    for (k, line) in plan.lines.iter().enumerate() {
        draw_runs(ui, out, x, r.y + plan.lines_y + (k as f32 + 0.5) * LINE * s, line, max);
    }
    if let (Some(b), DialogKind::Prompt(edit)) = (plan.field, &v.kind) {
        field(ui, out, &mut hits, edit, at(b), (Hit::DialogField, focused), "");
    }
    if let (Some(b), Some(on)) = (plan.tick, v.stop) {
        tick_box(ui, out, &mut hits, at(b), STOP, on, (Hit::DialogStop, hover));
    }
    for (b, button, hit) in plan.buttons {
        answer(ui, out, &mut hits, &button, at(b), (Some(hit), hover), focused);
    }
    hits
}

/// A box to tick and its words, `r` all of it.
fn tick_box(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, label: &str, on: bool, (hit, hover): (Hit, Hit)) {
    let s = ui.s;
    let cy = r.y + r.h / 2.0;
    checkbox(out, r.x, cy, on, s);
    let c = if hover == hit { TEXT } else { TEXT_2 };
    text_cut(ui, out, r.x + 23.0 * s, cy, label, (Font::Ui, 13.0 * s, c), r.w - 23.0 * s);
    hits.push((r, hit));
}

// The lists -----------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListKind {
    #[default]
    History,
    Bookmarks,
    Downloads,
}

/// How what a row names is now; pages are always `Fine`.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RowState {
    #[default]
    Fine,
    /// The download failed, and why.
    Failed(String),
    /// The file is no longer where it was put.
    Gone,
}

/// A page or a file. What is empty or `None` is left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListRow {
    /// The time of day, "14:06".
    pub time: String,
    /// The page's title or the file's name.
    pub title: String,
    pub place: Place,
    /// Only an agent's page was there.
    pub agent: bool,
    /// The file's size.
    pub size: Option<u64>,
    pub state: RowState,
}

/// Rows under one heading. Without a name they have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDay {
    pub name: String,
    pub rows: Vec<ListRow>,
}

/// What a pane shows in place of a page: the history, the bookmarks or the
/// downloads. Only rows in view are looked at when it is drawn, so the app
/// can keep one of these and change it only when the list changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub kind: ListKind,
    pub filter: TabEdit,
    pub days: Vec<ListDay>,
    /// Counted through all days.
    pub chosen: Option<usize>,
    /// How far down the rows are scrolled, in pixels.
    pub scroll: f32,
    /// The sheet that asks what to clear, while it is open.
    pub clear: Option<Clear>,
    /// The sheet that was asked for in a pane too small for it. It is said
    /// until the pane has the room (see `no_room`).
    pub cramped: Option<Clear>,
}

/// What to clear, as ticked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clear {
    pub history: bool,
    pub cookies: bool,
    pub cache: bool,
    /// The agents' store too; `None` when they have none of their own, and
    /// then nothing is said of it.
    pub agents: Option<bool>,
    /// The whole profile of the pages Chrome draws; `None` when there is none.
    pub chrome: Option<bool>,
}

/// The parts of a list, top to bottom. `rows` is what scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListBands {
    pub header: Rect,
    pub sheet: Option<Rect>,
    pub rows: Rect,
}

/// Where the parts of the list go in `r`, the page's band.
pub fn list_bands(r: Rect, v: &List, scale: f32, measure: &mut dyn Measure) -> ListBands {
    let s = scale.max(0.1);
    let mut ui =
        Ui { s, hair: s.round().max(1.0), hover: UiHit::None, m: measure, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    list_plan(&mut ui, r, v.clear.as_ref())
}

/// Whether the sheet `v` asks for, open or not, has no room in `r`, the
/// page's band.
pub(super) fn no_room(ui: &mut Ui, r: Rect, v: &List) -> bool {
    v.clear.as_ref().or(v.cramped.as_ref()).is_some_and(|clear| list_plan(ui, r, Some(clear)).sheet.is_none())
}

fn list_plan(ui: &mut Ui, r: Rect, clear: Option<&Clear>) -> ListBands {
    let s = ui.s;
    let mut header = (if r.w < NARROW * s { LIST_HEADER_NARROW } else { LIST_HEADER } * s).round();
    if r.w < LEAST_W * s || header > r.h {
        let none = Rect::new(r.x, r.y, r.w.max(0.0), 0.0);
        return ListBands { header: none, sheet: None, rows: none };
    }
    let mut sheet = 0.0;
    if let Some(clear) = clear {
        sheet = clear_height(ui, r.w, r.h - header, clear);
        if sheet == 0.0 {
            // A short pane: the question matters more than the list's name.
            sheet = clear_height(ui, r.w, r.h, clear);
            if sheet > 0.0 {
                header = 0.0;
            }
        }
    }
    let y = r.y + header + sheet;
    ListBands {
        header: Rect::new(r.x, r.y, r.w, header),
        sheet: (sheet > 0.0).then(|| Rect::new(r.x, r.y + header, r.w, sheet)),
        rows: Rect::new(r.x, y, r.w, (r.y + r.h - y).max(0.0)),
    }
}

/// The height of a day's heading, in points.
fn heading(day: &ListDay) -> f32 {
    if day.name.is_empty() { 0.0 } else { DAY_ROW }
}

/// The height of all rows, in pixels: the most `scroll` can be is this less
/// the height of `ListBands::rows`.
pub fn list_content_height(v: &List, scale: f32) -> f32 {
    let rows: f32 = v.days.iter().map(|d| heading(d) + d.rows.len() as f32 * LIST_ROW).sum();
    (LIST_TOP + rows + LIST_BOTTOM) * scale.max(0.1)
}

/// Where row `index` starts in that height, and its own: what to scroll to
/// for the chosen row to show.
pub fn list_row_place(v: &List, index: usize, scale: f32) -> Option<(f32, f32)> {
    let s = scale.max(0.1);
    let (mut y, mut before) = (LIST_TOP, 0);
    for day in &v.days {
        y += heading(day);
        if index < before + day.rows.len() {
            return Some(((y + (index - before) as f32 * LIST_ROW) * s, LIST_ROW * s));
        }
        before += day.rows.len();
        y += day.rows.len() as f32 * LIST_ROW;
    }
    None
}

/// The first row that starts at `y` in that height, or below it; past the
/// last when none does.
pub fn list_row_from(v: &List, y: f32, scale: f32) -> usize {
    let y = y / scale.max(0.1);
    let (mut top, mut before) = (LIST_TOP, 0);
    for day in &v.days {
        top += heading(day);
        let above = ((y - top) / LIST_ROW).ceil().max(0.0) as usize;
        if above < day.rows.len() {
            return before + above;
        }
        before += day.rows.len();
        top += day.rows.len() as f32 * LIST_ROW;
    }
    before
}

/// Draws the list over all of `r`. `focused`: it has the keyboard.
pub(super) fn draw_list(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &List, hover: Hit, focused: bool) -> Hits {
    let mut hits = Hits::new();
    if r.w <= 0.0 || r.h <= 0.0 {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_1);
    let bands = list_plan(ui, r, v.clear.as_ref());
    if bands.header.h > 0.0 {
        list_header(ui, out, &mut hits, bands.header, v, (hover, focused));
    }
    if let (Some(at), Some(clear)) = (bands.sheet, &v.clear) {
        hits.extend(draw_clear(ui, out, at, clear, hover, focused));
    }
    if bands.rows.h > 0.0 {
        list_rows(ui, out, &mut hits, bands.rows, v, hover);
    }
    hits
}

fn list_header(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, v: &List, (hover, focused): (Hit, bool)) {
    let (s, hair) = (ui.s, ui.hair);
    let narrow = r.w < NARROW * s;
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let pad = if narrow { 10.0 } else { 14.0 } * s;
    let cy = r.y + if narrow { 24.0 * s } else { (r.h - hair) / 2.0 };
    let (mut x, mut end) = (r.x + pad, r.x + r.w - pad);
    let (title, clear) = match v.kind {
        ListKind::History => ("History", Some("Clear…")),
        ListKind::Bookmarks => ("Bookmarks", None),
        ListKind::Downloads => ("Downloads", v.days.iter().any(|d| !d.rows.is_empty()).then_some("Clear")),
    };
    let style = (Font::UiMedium, 16.0 * s, TEXT);
    let title_w = ui.width(title, style.0, style.1);
    if let Some(label) = clear {
        let b = ButtonView { disabled: v.clear.is_some(), ..word_button(label) };
        let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
        if end - w - 10.0 * s - x >= title_w.min(60.0 * s) {
            let at = widgets::button(ui, out, end - w, cy, &b, ButtonSize::Toolbar, hover == Hit::ListClear);
            if !b.disabled {
                hits.push((at, Hit::ListClear));
            }
            end -= w + 10.0 * s;
        }
    }
    x += text_cut(ui, out, x, cy, title, style, end - x);
    let at = if narrow {
        Rect::new(r.x + pad, r.y + 44.0 * s, r.w - 2.0 * pad, FIELD_H * s)
    } else {
        x += 16.0 * s;
        Rect::new(x, cy - FIELD_H * s / 2.0, (end - x).max(0.0), FIELD_H * s)
    };
    if v.clear.is_none() {
        field(ui, out, hits, &v.filter, at, (Hit::ListFilter, focused), "Filter");
    } else if at.w >= 24.0 * s {
        // The sheet has the keyboard, and nothing answers behind it.
        still_field(ui, out, &v.filter, at, "Filter");
    }
}

fn list_rows(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, v: &List, hover: Hit) {
    let s = ui.s;
    if v.days.iter().all(|d| d.rows.is_empty()) {
        empty_list(ui, out, r, v);
        return;
    }
    let content = list_content_height(v, s);
    let scroll = v.scroll.max(0.0).min((content - r.h).max(0.0));
    let (lo, hi) = (r.y, r.y + r.h);
    let row_h = LIST_ROW * s;
    let mut y = lo - scroll + LIST_TOP * s;
    let mut before = 0;
    for day in &v.days {
        let head_h = heading(day) * s;
        // Lines of text are drawn only whole: nothing cuts them at an edge.
        let cy = y + 18.0 * s;
        if head_h > 0.0 && cy - 8.0 * s >= lo && cy + 8.0 * s <= hi {
            let name = head(&clean(&day.name), LINE_CHARS);
            text_cut(ui, out, r.x + 14.0 * s, cy, &name, (Font::UiMedium, 12.0 * s, DIM_RAISED), r.w - 28.0 * s);
        }
        y += head_h;
        let above = ((lo - y) / row_h).floor().max(0.0) as usize;
        for (k, row) in day.rows.iter().enumerate().skip(above) {
            let top = y + k as f32 * row_h;
            if top >= hi {
                break;
            }
            let (a, b) = (top.max(lo), (top + row_h).min(hi));
            if b - a > 0.5 {
                let seen = Rect::new(r.x + 6.0 * s, a, r.w - 12.0 * s, b - a);
                list_row(ui, out, hits, (seen, top + row_h / 2.0), v, (before + k, row), hover);
            }
        }
        before += day.rows.len();
        y += day.rows.len() as f32 * row_h;
        if y >= hi {
            break;
        }
    }
    if content > r.h {
        let h = (r.h * r.h / content).max(24.0 * s).min(r.h);
        let t = scroll / (content - r.h);
        quad(out, Rect::new(r.x + r.w - 4.5 * s, lo + (r.h - h) * t, 3.0 * s, h), 1.5 * s, BORDER);
    }
}

/// One row: `seen` is the part of it in view, `cy` the middle of all of it.
fn list_row(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, (seen, cy): (Rect, f32), v: &List, (i, row): (usize, &ListRow), hover: Hit) {
    let s = ui.s;
    let narrow = seen.w + 12.0 * s < NARROW * s;
    let chosen = v.chosen == Some(i);
    // Nothing answers behind the sheet that asks what to clear.
    let live = v.clear.is_none();
    let pointed = live && (hover == Hit::ListRow(i) || hover == Hit::ListShow(i));
    row_fill(ui, out, seen, chosen, pointed);
    let mut hit = seen;
    let inside = |half: f32| cy - half * s >= seen.y - 0.01 && cy + half * s <= seen.y + seen.h + 0.01;
    let (mut x, mut end) = (seen.x + 8.0 * s, seen.x + seen.w - 10.0 * s);
    let file = v.kind == ListKind::Downloads;
    if live && (chosen || pointed) && file && row.state == RowState::Fine && inside(13.0) {
        let b = word_button("Show in Finder");
        let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
        let show = Hit::ListShow(i);
        let edge = seen.x + seen.w - 4.0 * s;
        if !narrow {
            hits.push((widgets::button(ui, out, edge - w, cy, &b, ButtonSize::Toolbar, hover == show), show));
            end = edge - w - 8.0 * s;
        } else if edge - 26.0 * s - x >= 40.0 * s {
            icon_button(ui, out, hits, (edge - 26.0 * s, cy), Glyph::External, (show, hover), true);
            end = edge - 34.0 * s;
        }
        // The row answers beside its button, not under it.
        if end < seen.x + seen.w - 10.0 * s {
            hit.w = end + 4.0 * s - seen.x;
        }
    }
    if live {
        hits.push((hit, Hit::ListRow(i)));
    }
    if !inside(9.0) {
        return;
    }
    let quiet = if chosen { DIM_SELECTED } else { DIM };
    if !narrow && !row.time.is_empty() {
        let time = head(&clean(&row.time), 16);
        text_cut(ui, out, x, cy, &time, (Font::Mono, 11.5 * s, quiet), 42.0 * s);
        x += 50.0 * s;
    }
    if row.agent && end - x >= 60.0 * s {
        glyph(out, Glyph::Robot, end - 13.0 * s, cy - 6.5 * s, 13.0 * s, PURPLE);
        end -= 21.0 * s;
    }
    let (says, c, must) = match &row.state {
        RowState::Fine => (row.size.map(size_words).unwrap_or_default(), quiet, false),
        RowState::Failed(why) => (reason(why), DANGER, true),
        RowState::Gone => ("No longer there".to_string(), quiet, true),
    };
    let max = end - x - trailing(ui, out, (x, cy, end - x), &says, c, must);
    let ink = if row.state == RowState::Fine { TEXT } else { quiet };
    title_and_place(ui, out, (x, cy, max), &row.title, &row.place, Words { ink, quiet, narrow, file });
}

fn empty_list(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &List) {
    let s = ui.s;
    let typed = head(clean(&v.filter.text).trim(), 60);
    let (title, body) = match v.kind {
        _ if !typed.is_empty() => (format!("Nothing matches “{typed}”"), ""),
        ListKind::History => ("No history yet".to_string(), "Pages you open show here."),
        ListKind::Bookmarks => ("No bookmarks yet".to_string(), "⌥⌘B keeps the page you are on."),
        ListKind::Downloads => ("No downloads yet".to_string(), "Files you download show here."),
    };
    let max = r.w - 28.0 * s;
    let mut y = r.y + 16.0 * s;
    for (says, style) in [(title, (Font::UiMedium, 14.0 * s, TEXT)), (body.to_string(), (Font::Ui, 13.0 * s, TEXT_2))] {
        for line in wrap(ui, &vec![(says, style)], max, 3, false).0 {
            if y + LINE * s > r.y + r.h {
                return;
            }
            draw_runs(ui, out, r.x + 14.0 * s, y + LINE * s / 2.0, &line, max);
            y += LINE * s;
        }
        y += 4.0 * s;
    }
}

// Clear browsing data -------------------------------------------------------

const CLEAR: Button = Button { glyph: None, label: "Clear", keys: "↩", look: Look::Outline(DANGER), hit: UiHit::WebOnce };

impl Clear {
    /// Each box: its words, whether it is ticked, what it answers to.
    fn boxes(&self) -> Vec<(&'static str, bool, Hit)> {
        let mut out = vec![
            ("History", self.history, Hit::ClearHistory),
            ("Cookies and site data", self.cookies, Hit::ClearCookies),
            ("Cache", self.cache, Hit::ClearCache),
        ];
        if let Some(on) = self.agents {
            out.push(("Also the agents’ store", on, Hit::ClearAgents));
        }
        if let Some(on) = self.chrome {
            out.push(("All of the Chrome profile, logins too", on, Hit::ClearChrome));
        }
        out
    }

    /// Something is ticked to clear; whose store it is in is no such thing.
    pub fn any(&self) -> bool {
        self.history || self.cookies || self.cache || self.chrome == Some(true)
    }
}

/// The top of the buttons, from the sheet's own top.
fn clear_buttons_y(s: f32, v: &Clear) -> f32 {
    (TOP + LINE + 5.0 + v.boxes().len() as f32 * TICK_ROW + 10.0) * s
}

fn clear_height(ui: &mut Ui, w: f32, max_h: f32, v: &Clear) -> f32 {
    let s = ui.s;
    if w < LEAST_W * s {
        return 0.0;
    }
    let buttons = answer_rows(ui, w, &[CANCEL, CLEAR]).1;
    let h = (clear_buttons_y(s, v) + buttons + TOP * s).ceil();
    if h <= max_h + 0.5 { h } else { 0.0 }
}

fn draw_clear(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Clear, hover: Hit, focused: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let h = clear_height(ui, r.w, r.h, v);
    if !fits(ui, r, h) {
        return hits;
    }
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let (x, max) = (r.x + PAD * s, r.w - 2.0 * PAD * s);
    text_cut(ui, out, x, r.y + (TOP + LINE / 2.0) * s, "Clear browsing data", (Font::UiMedium, 15.0 * s, TEXT), max);
    let mut y = r.y + (TOP + LINE + 5.0) * s;
    for (label, on, hit) in v.boxes() {
        let w = (23.0 * s + ui.width(label, Font::Ui, 13.0 * s)).min(max);
        tick_box(ui, out, &mut hits, Rect::new(x, y, w, TICK_ROW * s), label, on, (hit, hover));
        y += TICK_ROW * s;
    }
    let mut clear = CLEAR;
    if !v.any() {
        clear.look = Look::Outline(DISABLED);
    }
    let buttons = [(CANCEL, Some(Hit::ClearCancel), focused), (clear, v.any().then_some(Hit::ClearGo), focused && v.any())];
    let top = r.y + clear_buttons_y(s, v);
    let rects = answer_rows(ui, r.w, &[CANCEL, CLEAR]).0;
    for (at, (button, hit, keys)) in rects.into_iter().zip(buttons) {
        answer(ui, out, &mut hits, &button, Rect { x: at.x + r.x, y: at.y + top, ..at }, (hit, hover), keys);
    }
    hits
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{FakeMeasure as Fake, Label, Quad};

    /// A band of this file, whichever, for what holds for all of them.
    enum Band {
        Suggestions(Suggestions),
        Find(Find),
        Downloads(Downloads),
        Dialog(Dialog),
        Clear(Clear),
    }

    impl Band {
        fn height(&self, ui: &mut Ui, w: f32, max_h: f32) -> f32 {
            match self {
                Band::Suggestions(v) => suggestions_height(ui, w, max_h, v),
                Band::Find(_) => find_height(ui, w, max_h),
                Band::Downloads(v) => downloads_height(ui, w, max_h, v),
                Band::Dialog(v) => dialog_height(ui, w, max_h, v),
                Band::Clear(v) => clear_height(ui, w, max_h, v),
            }
        }

        fn draw(&self, ui: &mut Ui, out: &mut Vec<Prim>, r: Rect) -> Hits {
            match self {
                Band::Suggestions(v) => draw_suggestions(ui, out, r, v, Hit::Suggestion(0)),
                Band::Find(v) => draw_find(ui, out, r, v, Hit::FindNext, true),
                Band::Downloads(v) => draw_downloads(ui, out, r, v, Hit::DownloadCancel(0)),
                Band::Dialog(v) => draw_dialog(ui, out, r, v, Hit::DialogOk, true),
                Band::Clear(v) => draw_clear(ui, out, r, v, Hit::ClearGo, true),
            }
        }
    }

    struct Drawn {
        labels: Vec<Label>,
        quads: Vec<Quad>,
        hits: Hits,
        caret: Option<Rect>,
    }

    impl Drawn {
        /// Every label, in the order drawn, with nothing between them.
        fn text(&self) -> String {
            self.labels.iter().map(|l| l.text.as_str()).collect()
        }

        fn has(&self, hit: Hit) -> bool {
            self.hits.iter().any(|(_, h)| *h == hit)
        }

        fn nothing(&self) -> bool {
            self.labels.is_empty() && self.quads.is_empty() && self.hits.is_empty()
        }

        /// Nothing is outside `r`, no two hits overlap and no text is one
        /// that a page could deceive with.
        fn check(&self, r: Rect, what: &str) {
            let inside = |b: &Rect| b.x >= r.x - 0.6 && b.y >= r.y - 0.6 && b.x + b.w <= r.x + r.w + 0.6 && b.y + b.h <= r.y + r.h + 0.6;
            for q in &self.quads {
                assert!(q.rect.w >= 0.0 && q.rect.h >= 0.0 && inside(&q.rect), "{what}: {q:?} in {r:?}");
            }
            for l in &self.labels {
                let w = Fake.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                assert!(inside(&Rect::new(l.x, l.y - l.size / 2.0, w, l.size)), "{what}: {l:?} in {r:?}");
                assert_eq!(clean(&l.text), l.text, "{what}");
            }
            for (i, (a, hit)) in self.hits.iter().enumerate() {
                assert!(a.w > 0.0 && a.h > 0.0 && inside(a), "{what}: {hit:?} {a:?}");
                for (b, other) in &self.hits[i + 1..] {
                    let over = a.x + 0.01 < b.x + b.w && b.x + 0.01 < a.x + a.w && a.y + 0.01 < b.y + b.h && b.y + 0.01 < a.y + a.h;
                    assert!(!over, "{what}: {hit:?} and {other:?}");
                }
            }
        }
    }

    fn ui(m: &mut Fake, s: f32) -> Ui<'_> {
        Ui { s, hair: s.round().max(1.0), hover: UiHit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    fn drawn(scale: f32, draw: impl FnOnce(&mut Ui, &mut Vec<Prim>) -> Hits) -> Drawn {
        let mut m = Fake;
        let mut ui = ui(&mut m, scale);
        let mut out = Vec::new();
        let hits = draw(&mut ui, &mut out);
        ui.under.append(&mut out);
        assert!(ui.over.is_empty(), "nothing over the palettes");
        assert!(ui.hits.is_empty() && ui.hover == UiHit::None, "the window's hits are left alone");
        let (mut labels, mut quads) = (Vec::new(), Vec::new());
        for p in ui.under {
            match p {
                Prim::Label(l) => labels.push(l),
                Prim::Quad(q) => quads.push(q),
            }
        }
        Drawn { labels, quads, hits, caret: ui.caret }
    }

    fn height(band: &Band, w: f32, max_h: f32, scale: f32) -> f32 {
        band.height(&mut ui(&mut Fake, scale), w, max_h)
    }

    /// The band at its own height, `w` points wide.
    fn shown(band: &Band, w: f32, scale: f32) -> Drawn {
        let h = height(band, w * scale, 9000.0, scale);
        drawn(scale, |ui, out| band.draw(ui, out, Rect::new(10.0, 20.0, w * scale, h)))
    }

    fn typed(t: &str) -> TabEdit {
        TabEdit { text: t.into(), caret: t.len(), ..TabEdit::default() }
    }

    fn suggestion(bookmark: bool, title: &str, url: &str) -> Suggestion {
        Suggestion { bookmark, title: title.into(), url: url.into() }
    }

    fn download(name: &str, state: DownloadState) -> Download {
        Download { name: name.into(), state }
    }

    /// Text a page would like to be drawn as it is.
    fn hostile() -> String {
        format!("pay\u{202E}load\n\u{200B}{}", "very long words ".repeat(400))
    }

    fn some_suggestions(n: usize) -> Suggestions {
        let rows = (0..n)
            .map(|i| match i {
                0 => suggestion(true, "Present modes", "https://docs.nyx.test/surface/modes"),
                1 => suggestion(false, &hostile(), &format!("https://docs.nyx.test/{}", hostile())),
                2 => suggestion(false, "", "https://accounts.bank.test.deep.shell.example.test:8443/a/long/path"),
                3 => suggestion(false, "Blank", "about:blank"),
                _ => suggestion(false, &format!("Page {i}"), &format!("http://localhost:3000/{i}")),
            })
            .collect();
        Suggestions { rows, chosen: Some(0) }
    }

    fn some_downloads() -> Downloads {
        Downloads {
            rows: vec![
                download("report.pdf", DownloadState::Going { done: 1_200_000, total: Some(8_400_000) }),
                download("archive.zip", DownloadState::Done { size: 8_400_000 }),
                download(&hostile(), DownloadState::Failed(hostile())),
                download("four.txt", DownloadState::Going { done: 10, total: None }),
                download("five.txt", DownloadState::Done { size: 0 }),
            ],
        }
    }

    fn dialog(kind: DialogKind, stop: Option<bool>) -> Dialog {
        Dialog { host: "example.com".into(), message: "Leave this page?\nWhat you typed is lost.".into(), kind, stop }
    }

    const ALL: Clear = Clear { history: true, cookies: true, cache: false, agents: Some(false), chrome: None };

    fn every_band() -> Vec<Band> {
        let host = "accounts.bank.test.sign-in.secure.deep.shell.example.test".to_string();
        vec![
            Band::Suggestions(some_suggestions(1)),
            Band::Suggestions(some_suggestions(9)),
            Band::Suggestions(Suggestions { chosen: Some(7), ..some_suggestions(9) }),
            Band::Find(Find::default()),
            Band::Find(Find { field: typed("surface"), count: Some((3, 17)) }),
            Band::Find(Find { field: typed(&hostile()), count: Some((0, 0)) }),
            Band::Downloads(some_downloads()),
            Band::Downloads(Downloads { rows: some_downloads().rows.split_off(3) }),
            Band::Dialog(dialog(DialogKind::Alert, None)),
            Band::Dialog(dialog(DialogKind::Confirm, Some(true))),
            Band::Dialog(dialog(DialogKind::Leave, None)),
            Band::Dialog(dialog(DialogKind::Prompt(typed("a name")), Some(false))),
            Band::Dialog(Dialog { host, message: hostile(), kind: DialogKind::Prompt(typed(&hostile())), stop: Some(true) }),
            Band::Dialog(Dialog::default()),
            Band::Clear(ALL),
            Band::Clear(Clear::default()),
        ]
    }

    const WIDTHS: [f32; 14] = [90.0, 100.0, 125.0, 150.0, 180.0, 220.0, 236.0, 300.0, 339.0, 341.0, 430.0, 560.0, 744.0, 1600.0];

    #[test]
    fn bands_keep_to_the_height_they_ask_for_at_any_width() {
        for (n, band) in every_band().iter().enumerate() {
            for scale in [1.0, 1.5, 2.0] {
                for w in WIDTHS {
                    let what = format!("band {n}, {w} at {scale}");
                    let h = height(band, w * scale, 9000.0, scale);
                    assert!(h > 0.0 && h == h.round(), "{what}: {h}");
                    assert_eq!(height(band, w * scale, h, scale), h, "{what}: that height is enough");
                    let d = shown(band, w, scale);
                    let r = Rect::new(10.0, 20.0, w * scale, h);
                    assert_eq!(d.quads[0].rect, r, "{what}");
                    d.check(r, &what);
                    assert!(!d.hits.is_empty(), "{what}");
                }
            }
        }
    }

    #[test]
    fn bands_take_no_more_than_there_is() {
        for (n, band) in every_band().iter().enumerate() {
            for w in [0.0, 60.0, 220.0, 744.0] {
                for max_h in (0..420).step_by(7).map(|h| h as f32) {
                    let h = height(band, w, max_h, 1.0);
                    assert!((0.0..=max_h + 0.5).contains(&h), "band {n}, {w}x{max_h}: {h}");
                    let r = Rect::new(10.0, 20.0, w, h);
                    let d = drawn(1.0, |ui, out| band.draw(ui, out, r));
                    d.check(r, &format!("band {n}, {w}x{max_h}"));
                    assert_eq!(d.nothing(), h == 0.0, "band {n}, {w}x{max_h}");
                }
            }
        }
    }

    #[test]
    fn no_room_draws_nothing() {
        let lists = every_list();
        for (w, h) in [(0.0, 0.0), (-20.0, 40.0), (300.0, -5.0), (300.0, 0.0), (0.0, 300.0)] {
            let r = Rect::new(10.0, 20.0, w, h);
            for (n, band) in every_band().iter().enumerate() {
                assert!(drawn(2.0, |ui, out| band.draw(ui, out, r)).nothing(), "band {n}, {w}x{h}");
            }
            for list in &lists {
                assert!(drawn(2.0, |ui, out| draw_list(ui, out, r, list, Hit::None, true)).nothing(), "{w}x{h}");
            }
        }
    }

    #[test]
    fn suggestions_are_cut_to_six_and_keep_the_chosen_one() {
        let d = shown(&Band::Suggestions(some_suggestions(9)), 744.0, 1.0);
        let rows: Vec<Hit> = d.hits.iter().map(|h| h.1).collect();
        assert_eq!(rows, (0..6).map(Hit::Suggestion).collect::<Vec<_>>());
        let d = shown(&Band::Suggestions(Suggestions { chosen: Some(7), ..some_suggestions(9) }), 744.0, 1.0);
        assert!(d.has(Hit::Suggestion(7)) && d.has(Hit::Suggestion(2)) && !d.has(Hit::Suggestion(1)));
        assert_eq!(d.quads.iter().filter(|q| q.fill == SELECTED).count(), 1);
        assert_eq!(height(&Band::Suggestions(Suggestions::default()), 744.0, 900.0, 1.0), 0.0);
    }

    #[test]
    fn a_suggestions_host_is_bold_and_keeps_its_end() {
        let band = Band::Suggestions(some_suggestions(3));
        for w in WIDTHS {
            let d = shown(&band, w, 1.0);
            let hosts: Vec<&Label> = d.labels.iter().filter(|l| l.font == Font::MonoBold).collect();
            assert_eq!(hosts.len(), 3, "{w}: every row says where it leads");
            for (host, end) in hosts.iter().zip(["t", "t", "3"]) {
                assert!(host.text == "…" || host.text.ends_with(end), "{w}: {}", host.text);
                assert!(Fake.text_width(&host.text, host.font, host.size) <= host.max_width.unwrap() + 0.6, "{w}: the renderer does not cut it");
            }
        }
        let t = shown(&band, 744.0, 1.0).text();
        assert!(t.contains("Present modesdocs.nyx.test/surface/modes"), "{t}");
        assert!(!shown(&band, 220.0, 1.0).text().contains("/surface"), "the path goes first");
    }

    #[test]
    fn find_says_which_match_and_has_its_buttons() {
        let find = |count| Band::Find(Find { field: typed("surface"), count });
        let d = shown(&find(Some((3, 17))), 744.0, 1.0);
        assert!(d.text().contains("3 of 17"));
        for hit in [Hit::FindField, Hit::FindPrevious, Hit::FindNext, Hit::FindClose] {
            assert!(d.has(hit), "{hit:?}");
        }
        assert!(d.caret.is_some(), "the input method needs it");
        // Not all are counted: no number is told as if it were all.
        let says = |count| shown(&find(Some(count)), 744.0, 1.0).text();
        assert!(says((3, 10_000)).contains("3 of 10000") && !says((3, 10_000)).contains('+'));
        assert!(says((3, 10_001)).contains("3 of 10000+") && says((0, 10_001)).contains("10000+ found"));
        let d = shown(&find(Some((0, 0))), 744.0, 1.0);
        assert!(d.text().contains("No matches"));
        assert!(!d.has(Hit::FindNext) && !d.has(Hit::FindPrevious) && d.has(Hit::FindClose));
        assert!(shown(&find(None), 744.0, 1.0).has(Hit::FindNext), "not counted yet");
        let d = shown(&Band::Find(Find::default()), 744.0, 1.0);
        assert!(d.text().contains("Find in page") && !d.has(Hit::FindNext));
        // The narrowest keeps the field and the way out.
        let d = shown(&find(Some((3, 17))), 90.0, 1.0);
        assert!(d.has(Hit::FindField) && d.has(Hit::FindClose) && !d.has(Hit::FindPrevious));
        assert!(shown(&find(Some((3, 17))), 220.0, 1.0).has(Hit::FindPrevious));
    }

    #[test]
    fn a_field_without_the_keys_has_no_caret() {
        let r = Rect::new(10.0, 20.0, 744.0, 400.0);
        let find = Find { field: typed("surface"), count: Some((3, 17)) };
        let band = Rect { h: height(&Band::Find(find.clone()), r.w, 900.0, 1.0), ..r };
        for keys in [true, false] {
            let d = drawn(1.0, |ui, out| draw_find(ui, out, band, &find, Hit::None, keys));
            assert_eq!((d.caret.is_some(), d.has(Hit::FindField), d.text().contains("surface")), (keys, true, true));
            let d = drawn(1.0, |ui, out| draw_list(ui, out, r, &history(3), Hit::None, keys));
            assert_eq!((d.caret.is_some(), d.has(Hit::ListFilter), d.text().contains("Filter")), (keys, true, true));
            let ask = dialog(DialogKind::Prompt(typed("a name")), None);
            let d = drawn(1.0, |ui, out| draw_dialog(ui, out, r, &ask, Hit::None, keys));
            assert_eq!((d.caret.is_some(), d.has(Hit::DialogField)), (keys, true));
        }
    }

    #[test]
    fn sizes_are_said_in_the_totals_unit() {
        assert_eq!(progress_words(1_200_000, Some(8_400_000)), "1.2 of 8.4 MB");
        assert_eq!(progress_words(1_200, None), "1 KB");
        assert_eq!((size_words(0), size_words(1)), ("0 bytes".to_string(), "1 byte".to_string()));
        assert_eq!(size_words(999), "999 bytes");
        assert_eq!(size_words(999_499), "999 KB");
        assert_eq!(size_words(999_500), "1.0 MB");
        assert_eq!(size_words(2_500_000_000), "2.5 GB");
        assert_eq!(size_words(u64::MAX), "18446744.1 TB");
    }

    #[test]
    fn downloads_show_three_and_count_the_rest() {
        let d = shown(&Band::Downloads(some_downloads()), 744.0, 1.0);
        let t = d.text();
        for says in ["report.pdf", "1.2 of 8.4 MB", "Cancel", "archive.zip", "Show in Finder", "+2 more"] {
            assert!(t.contains(says), "{says}: {t}");
        }
        assert!(!t.contains("four.txt"));
        assert!(d.has(Hit::DownloadCancel(0)) && d.has(Hit::DownloadShow(1)) && d.has(Hit::DownloadsClear));
        assert_eq!(d.hits.len(), 3, "a failed one has nothing to press");
        assert!(d.labels.iter().any(|l| l.color == DANGER && l.text.contains("load")), "it says why");
        // The bar is as far along as the download.
        let full = d.quads.iter().find(|q| q.rect.h == 3.0 && q.fill == BORDER).expect("the bar's room").rect.w;
        let part = d.quads.iter().find(|q| q.rect.h == 3.0 && q.fill == BLUE).expect("the bar").rect.w;
        assert!((part / full - 1.2 / 8.4).abs() < 0.01, "{part} of {full}");
    }

    #[test]
    fn a_narrow_pane_keeps_a_downloads_name_and_its_buttons() {
        let d = shown(&Band::Downloads(some_downloads()), 220.0, 1.0);
        assert!(d.has(Hit::DownloadCancel(0)) && d.has(Hit::DownloadShow(1)) && d.has(Hit::DownloadsClear));
        assert!(d.text().contains("+2 more") && d.text().contains("Cancel"), "{}", d.text());
        assert!(d.labels.iter().any(|l| l.color == DANGER), "why it failed");
        // A long name keeps its end, which says what kind of file it is.
        let name = format!("{}.pdf.app", "invoice".repeat(30));
        let band = Band::Downloads(Downloads { rows: vec![download(&name, DownloadState::Done { size: 1 })] });
        for w in [220.0, 430.0, 744.0] {
            assert!(shown(&band, w, 1.0).text().contains(".app"), "{w}");
        }
    }

    #[test]
    fn a_strange_share_of_a_download_stays_in_its_bar() {
        for (done, total) in [(9, Some(3)), (0, Some(0)), (5, Some(0)), (0, Some(9)), (u64::MAX, Some(1))] {
            let band = Band::Downloads(Downloads { rows: vec![download("a", DownloadState::Going { done, total })] });
            let h = height(&band, 430.0, 900.0, 1.0);
            shown(&band, 430.0, 1.0).check(Rect::new(10.0, 20.0, 430.0, h), &format!("{done} of {total:?}"));
        }
    }

    #[test]
    fn dialogs_have_their_buttons_field_and_box() {
        let hits = |kind, stop| shown(&Band::Dialog(dialog(kind, stop)), 744.0, 1.0).hits.into_iter().map(|h| h.1).collect::<Vec<_>>();
        assert_eq!(hits(DialogKind::Alert, None), [Hit::DialogOk]);
        assert_eq!(hits(DialogKind::Confirm, None), [Hit::DialogCancel, Hit::DialogOk]);
        assert_eq!(
            hits(DialogKind::Prompt(typed("x")), Some(false)),
            [Hit::DialogField, Hit::DialogStop, Hit::DialogCancel, Hit::DialogOk]
        );
        let d = shown(&Band::Dialog(dialog(DialogKind::Confirm, Some(false))), 744.0, 1.0);
        let t = d.text();
        assert!(t.contains("example.com saysLeave this page?What you typed is lost."), "{t}");
        assert!(t.contains("Stop this page asking") && t.contains("Esc") && t.contains("↩"), "{t}");
        assert!(d.caret.is_none());
        let d = shown(&Band::Dialog(dialog(DialogKind::Leave, None)), 744.0, 1.0);
        let (t, hits) = (d.text(), d.hits.iter().map(|h| h.1).collect::<Vec<_>>());
        assert!(t.starts_with("Leave this page?") && t.contains("Stay") && t.contains("Leave") && !t.contains("example.com"), "{t}");
        assert_eq!(hits, [Hit::DialogCancel, Hit::DialogOk]);
        let d = shown(&Band::Dialog(dialog(DialogKind::Prompt(typed("x")), None)), 744.0, 1.0);
        assert!(d.caret.is_some(), "the input method needs it");
    }

    /// The lines of a dialog's message.
    fn lines(d: &Drawn) -> Vec<&str> {
        d.labels.iter().filter(|l| l.font == Font::Ui && l.size == 13.0).map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_long_message_stops_after_eight_lines() {
        for message in ["word ".repeat(1000), "line\n".repeat(50), "x".repeat(9000)] {
            for w in [220.0, 744.0] {
                let d = shown(&Band::Dialog(Dialog { message: message.clone(), ..dialog(DialogKind::Alert, None) }), w, 1.0);
                let lines = lines(&d);
                assert_eq!(lines.len(), 8, "{w}: {lines:?}");
                assert!(lines[7].ends_with('…') && !lines[6].ends_with('…'), "{w}: {lines:?}");
            }
        }
        let d = shown(&Band::Dialog(Dialog { message: "a\n\n\n\n\nb".into(), ..dialog(DialogKind::Alert, None) }), 744.0, 1.0);
        assert_eq!(lines(&d), ["a", "b"]);
        let h = |message: &str| height(&Band::Dialog(Dialog { message: message.into(), ..dialog(DialogKind::Alert, None) }), 744.0, 900.0, 1.0);
        assert_eq!(h("a\n\n\n\n\nb"), h("a\n\nb"), "empty lines push nothing out");
    }

    #[test]
    fn a_short_pane_cuts_the_message_and_keeps_the_buttons() {
        let band = Band::Dialog(Dialog { message: "word ".repeat(1000), ..dialog(DialogKind::Confirm, None) });
        let whole = height(&band, 430.0, 900.0, 1.0);
        let h = height(&band, 430.0, whole - 1.0, 1.0);
        assert_eq!(h, whole - 20.0, "one line less");
        let d = drawn(1.0, |ui, out| band.draw(ui, out, Rect::new(0.0, 0.0, 430.0, h)));
        assert_eq!(lines(&d).len(), 7);
        assert!(lines(&d)[6].ends_with('…') && d.has(Hit::DialogCancel) && d.has(Hit::DialogOk));
    }

    #[test]
    fn a_question_never_shows_without_its_words() {
        for kind in [DialogKind::Alert, DialogKind::Confirm, DialogKind::Prompt(typed("x"))] {
            let says = |message: &str| Band::Dialog(Dialog { message: message.into(), ..dialog(kind.clone(), None) });
            let bare = height(&says(" \n "), 430.0, 900.0, 1.0);
            assert!(bare > 0.0, "a message without words has only its buttons");
            assert_eq!(height(&says(""), 430.0, bare, 1.0), bare);
            let long = says(&"word ".repeat(1000));
            let one = height(&says("word"), 430.0, 900.0, 1.0);
            assert_eq!(height(&long, 430.0, one, 1.0), one);
            let d = drawn(1.0, |ui, out| long.draw(ui, out, Rect::new(0.0, 0.0, 430.0, one)));
            assert!(d.labels.iter().any(|l| l.text.starts_with("word") && l.text.ends_with('…')));
            for h in [one - 1.0, bare] {
                assert_eq!(height(&long, 430.0, h, 1.0), 0.0, "no room for a line of it");
            }
        }
    }

    #[test]
    fn a_dialogs_host_keeps_its_end() {
        let v = Dialog { host: "accounts.bank.test.deep.shell.example.test".into(), ..dialog(DialogKind::Alert, None) };
        for w in [120.0, 220.0, 744.0] {
            let d = shown(&Band::Dialog(v.clone()), w, 1.0);
            let host = d.labels.iter().find(|l| l.font == Font::MonoBold).expect("the host is drawn");
            assert!(host.text.ends_with('t') || host.text == "…", "{w}: {}", host.text);
            assert!(w < 200.0 || d.text().contains(" says"), "{w}");
        }
    }

    #[test]
    fn a_fields_caret_stays_with_its_text_when_that_is_cleaned() {
        let t = "a\u{AD}b\u{202E}c";
        let e = cleaned(&TabEdit { text: t.into(), caret: 4, selected: false, preedit: Some((1, 4)) });
        assert_eq!(e.text, "a\u{FFFD}b\u{FFFD}c");
        assert_eq!((&e.text[..e.caret], e.preedit), ("a\u{FFFD}b", Some((1, 5))));
        // A place that is not between two characters is no place.
        assert_eq!(cleaned(&TabEdit { text: t.into(), caret: 2, ..TabEdit::default() }).caret, e.text.len());
    }

    // The lists

    fn page(time: &str, title: &str, url: &str, agent: bool) -> ListRow {
        ListRow { time: time.into(), title: title.into(), place: Place::Address(url.into()), agent, ..ListRow::default() }
    }

    fn file(name: &str, size: Option<u64>, state: RowState) -> ListRow {
        ListRow { time: "14:06".into(), title: name.into(), place: Place::Host("files.nyx.test".into()), agent: false, size, state }
    }

    fn history(n: usize) -> List {
        let mut today = vec![
            page("14:06", "Present modes", "https://docs.nyx.test/surface/modes", false),
            page("14:02", "Adapter list", "https://gpu-notes.example/adapters", true),
            page("13:00", &hostile(), &format!("https://docs.nyx.test/{}", hostile()), true),
        ];
        today.truncate(n);
        let earlier = (3..n).map(|i| page("09:00", &format!("Page {i}"), &format!("https://a.test/{i}"), false)).collect();
        List {
            days: vec![ListDay { name: "Today".into(), rows: today }, ListDay { name: "Yesterday".into(), rows: earlier }],
            chosen: Some(0),
            ..List::default()
        }
    }

    fn files() -> List {
        let rows = vec![
            file("report.pdf", Some(8_400_000), RowState::Fine),
            file("archive.zip", None, RowState::Failed("The disk is full".into())),
            file("old.txt", Some(12), RowState::Gone),
            file(&hostile(), Some(1), RowState::Failed(hostile())),
        ];
        List { kind: ListKind::Downloads, days: vec![ListDay { name: "Today".into(), rows }], chosen: Some(0), ..List::default() }
    }

    fn bookmarks() -> List {
        let rows = vec![page("", "Present modes", "https://docs.nyx.test/surface/modes", false), page("", "", "about:blank", false)];
        List { kind: ListKind::Bookmarks, days: vec![ListDay { name: String::new(), rows }], ..List::default() }
    }

    fn every_list() -> Vec<List> {
        vec![
            history(60),
            List { scroll: 411.0, chosen: Some(13), ..history(60) },
            List { scroll: 1e9, ..history(60) },
            List { clear: Some(ALL), ..history(60) },
            files(),
            List { chosen: Some(3), ..files() },
            bookmarks(),
            List::default(),
            List { kind: ListKind::Downloads, filter: typed(&hostile()), ..List::default() },
        ]
    }

    fn listed(v: &List, w: f32, h: f32) -> Drawn {
        drawn(1.0, |ui, out| draw_list(ui, out, Rect::new(10.0, 20.0, w, h), v, Hit::None, true))
    }

    #[test]
    fn lists_keep_to_their_pane_and_their_rows_to_their_band() {
        for (n, v) in every_list().iter().enumerate() {
            for scale in [1.0, 2.0] {
                for (w, h) in WIDTHS.iter().flat_map(|w| [30.0, 90.0, 131.0, 260.0, 318.0, 447.0, 900.0].map(|h| (*w, h))) {
                    let what = format!("list {n}, {w}x{h} at {scale}");
                    let r = Rect::new(10.0, 20.0, w * scale, h * scale);
                    let d = drawn(scale, |ui, out| draw_list(ui, out, r, v, Hit::ListRow(1), false));
                    d.check(r, &what);
                    let b = list_bands(r, v, scale, &mut Fake);
                    let sheet = b.sheet.map_or(0.0, |s| s.h);
                    if b.header.h + sheet > 0.0 {
                        assert!((b.header.h + sheet + b.rows.h - r.h).abs() < 0.01, "{what}: {b:?}");
                    }
                    for (at, hit) in &d.hits {
                        if matches!(hit, Hit::ListRow(_) | Hit::ListShow(_)) {
                            assert!(at.y >= b.rows.y - 0.01 && at.y + at.h <= b.rows.y + b.rows.h + 0.01, "{what}: {hit:?} {at:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_list_draws_only_the_rows_in_view() {
        let v = history(5000);
        let content = list_content_height(&v, 1.0);
        assert_eq!(content, 6.0 + 2.0 * 30.0 + 5000.0 * 32.0 + 8.0);
        for scroll in [0.0, 1000.0, 90_000.0, content] {
            let d = listed(&List { scroll, ..v.clone() }, 744.0, 500.0);
            let rows = d.hits.iter().filter(|h| matches!(h.1, Hit::ListRow(_))).count();
            assert!((11..=16).contains(&rows), "{scroll}: {rows}");
        }
        assert!(listed(&List { scroll: content, ..v.clone() }, 744.0, 500.0).has(Hit::ListRow(4999)), "the end can be reached");
        assert!(listed(&v, 744.0, 500.0).has(Hit::ListRow(0)));
    }

    #[test]
    fn a_rows_place_is_where_it_is_drawn() {
        let v = history(60);
        let r = Rect::new(10.0, 20.0, 744.0, 900.0);
        let rows = list_bands(r, &v, 1.0, &mut Fake).rows;
        let d = listed(&v, r.w, r.h);
        for i in [0, 2, 3, 9] {
            let (y, h) = list_row_place(&v, i, 1.0).unwrap();
            let at = d.hits.iter().find(|x| x.1 == Hit::ListRow(i)).unwrap().0;
            assert_eq!((at.y, at.h), (rows.y + y, h), "row {i}");
        }
        assert_eq!(list_row_place(&v, 60, 1.0), None);
        for scale in [1.0, 2.0] {
            for i in [0, 1, 2, 3, 59] {
                let y = list_row_place(&v, i, scale).unwrap().0;
                assert_eq!((list_row_from(&v, y, scale), list_row_from(&v, y + 1.0, scale)), (i, i + 1), "row {i} at {scale}");
            }
            assert_eq!(list_row_from(&v, 0.0, scale), 0);
        }
        let (y, h) = list_row_place(&v, 59, 1.0).unwrap();
        assert_eq!(y + h + 8.0, list_content_height(&v, 1.0));
    }

    #[test]
    fn the_history_has_days_times_and_marks() {
        let d = listed(&history(10), 744.0, 900.0);
        let t = d.text();
        for says in ["History", "Clear…", "Filter", "Today", "Yesterday", "14:06Present modesdocs.nyx.test/surface/modes"] {
            assert!(t.contains(says), "{says}: {t}");
        }
        assert!(d.has(Hit::ListFilter) && d.has(Hit::ListClear) && !d.has(Hit::ListShow(0)));
        assert!(d.quads.iter().any(|q| q.border == PURPLE), "an agent was there");
        let mine = List { days: vec![ListDay { name: "Today".into(), rows: vec![page("1:00", "A", "https://a.test/", false)] }], ..List::default() };
        assert!(!listed(&mine, 744.0, 900.0).quads.iter().any(|q| q.border == PURPLE || q.fill == PURPLE));
    }

    #[test]
    fn bookmarks_have_no_headings_and_nothing_to_clear() {
        let d = listed(&bookmarks(), 744.0, 900.0);
        assert!(d.text().contains("Bookmarks") && d.text().contains("about:blank"), "{}", d.text());
        assert!(!d.has(Hit::ListClear) && d.has(Hit::ListRow(1)));
        assert_eq!(list_row_place(&bookmarks(), 0, 1.0), Some((6.0, 32.0)));
    }

    #[test]
    fn the_downloads_say_their_state_and_show_the_chosen_file() {
        let d = listed(&files(), 744.0, 900.0);
        let t = d.text();
        for says in ["Downloads", "Clear", "report.pdf", "files.nyx.test", "8.4 MB", "The disk is full", "No longer there"] {
            assert!(t.contains(says), "{says}: {t}");
        }
        assert!(!t.contains("Clear…"));
        assert!(d.has(Hit::ListShow(0)) && d.has(Hit::ListRow(0)) && d.has(Hit::ListClear));
        assert_eq!(d.hits.iter().filter(|h| matches!(h.1, Hit::ListShow(_))).count(), 1, "only the chosen one");
        // And the one under the pointer, also when it is on the button.
        for hover in [Hit::ListRow(0), Hit::ListShow(0)] {
            let v = List { chosen: Some(1), ..files() };
            let d = drawn(1.0, |ui, out| draw_list(ui, out, Rect::new(10.0, 20.0, 744.0, 900.0), &v, hover, true));
            assert!(d.has(Hit::ListShow(0)) && d.has(Hit::ListRow(0)), "{hover:?}");
        }
        // There is no file to show.
        for chosen in [1, 2] {
            assert!(!listed(&List { chosen: Some(chosen), ..files() }, 744.0, 900.0).has(Hit::ListShow(chosen)));
        }
        let d = listed(&files(), 220.0, 900.0);
        assert!(d.has(Hit::ListShow(0)) && d.text().contains("…") && d.labels.iter().any(|l| l.color == DANGER), "{}", d.text());
        assert!(!listed(&List { kind: ListKind::Downloads, ..List::default() }, 744.0, 900.0).has(Hit::ListClear));
    }

    #[test]
    fn an_empty_list_says_so() {
        let says = |kind, filter: &str| listed(&List { kind, filter: typed(filter), ..List::default() }, 430.0, 400.0).text();
        assert!(says(ListKind::History, "").contains("No history yet"));
        assert!(says(ListKind::Bookmarks, "").contains("No bookmarks yet"));
        assert!(says(ListKind::Downloads, "").contains("No downloads yet"));
        assert!(says(ListKind::History, "metal").contains("Nothing matches “metal”"));
    }

    #[test]
    fn the_sheet_that_clears_asks_and_the_list_behind_it_waits() {
        let v = List { clear: Some(ALL), ..history(60) };
        for w in [220.0, 744.0] {
            let d = listed(&v, w, 600.0);
            let hits: Vec<Hit> = d.hits.iter().map(|h| h.1).collect();
            let all = [Hit::ClearHistory, Hit::ClearCookies, Hit::ClearCache, Hit::ClearAgents, Hit::ClearCancel, Hit::ClearGo];
            assert_eq!(hits, all, "{w}");
            assert!(d.caret.is_none(), "the filter has no keyboard");
        }
        // Nothing ticked: nothing to do. One store: nothing said of two.
        let d = shown(&Band::Clear(Clear { agents: None, ..Clear::default() }), 430.0, 1.0);
        assert!(!d.has(Hit::ClearGo) && d.has(Hit::ClearCancel) && !d.has(Hit::ClearAgents));
        assert!(!Clear { agents: Some(true), ..Clear::default() }.any());
        // Chrome's profile is cleared by itself, once it is ticked.
        assert!(!Clear { chrome: Some(false), ..Clear::default() }.any());
        assert!(Clear { chrome: Some(true), ..Clear::default() }.any());
        // In a short pane the question takes the header's place.
        let r = Rect::new(0.0, 0.0, 744.0, 230.0);
        let b = list_bands(r, &v, 1.0, &mut Fake);
        assert!(b.header.h == 0.0 && b.sheet.is_some(), "{b:?}");
        // In a shorter one it has no room, asked for or open already.
        let cramped = List { cramped: v.clear, clear: None, ..v.clone() };
        for (h, none) in [(230.0, false), (120.0, true)] {
            for v in [&v, &cramped] {
                assert_eq!(no_room(&mut ui(&mut Fake, 1.0), Rect { h, ..r }, v), none, "{h}");
            }
        }
        assert!(!no_room(&mut ui(&mut Fake, 1.0), Rect::default(), &history(3)), "nothing asked for");
    }

    // The toolbar

    #[test]
    fn tools_stay_in_their_square_and_look_different_on_and_off() {
        let r = Rect::new(10.0, 20.0, 26.0, 26.0);
        let look = |tool: Tool, scale: f32| {
            let r = Rect::new(r.x, r.y, r.w * scale, r.h * scale);
            let d = drawn(scale, |ui, out| draw_tool(ui, out, r, tool, Hit::None).into_iter().collect());
            d.check(r, &format!("{tool:?}"));
            assert_eq!(d.hits.len(), 1);
            d.quads
        };
        for scale in [1.0, 2.0] {
            assert_ne!(look(Tool::Star(true), scale), look(Tool::Star(false), scale));
            assert_ne!(look(Tool::Shield(true), scale), look(Tool::Shield(false), scale));
            assert_ne!(look(Tool::Bigger(true), scale), look(Tool::Bigger(false), scale));
        }
        for (w, h) in [(0.0, 0.0), (-4.0, 26.0), (4.0, 26.0)] {
            let none = drawn(1.0, |ui, out| draw_tool(ui, out, Rect::new(0.0, 0.0, w, h), Tool::Star(true), Hit::Star).into_iter().collect());
            assert!(none.nothing());
        }
    }

    #[test]
    fn the_private_label_is_as_wide_as_said_or_not_there() {
        for scale in [1.0, 2.0] {
            let w = label_width(&mut ui(&mut Fake, scale), PRIVATE);
            let label = |max: f32| {
                drawn(scale, |ui, out| {
                    let used = draw_private(ui, out, 10.0, 30.0, max);
                    assert_eq!(used, if max >= w { w } else { 0.0 });
                    Hits::new()
                })
            };
            let d = label(w);
            d.check(Rect::new(10.0, 30.0 - 10.0 * scale, w, 20.0 * scale), "private");
            assert_eq!(d.text(), "Private");
            assert!(label(w - 5.0).nothing());
        }
    }
}
