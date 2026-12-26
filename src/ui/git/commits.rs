//! The Commits screen as drawn: the scope button left of the filter, the
//! list of commits on top (the graph, ref chips before the message, the
//! author, short SHA and age in fixed right-hand columns) and the selected
//! commit's detail stacked under it (its subject and buttons, who and
//! when, the files it changed, then its diff), so the graph stays in view
//! while the diff is read.
//!
//! Like the other lists, only the rows near the view are made
//! (`CommitsView::rows` from `first`); every row is 26 points, so where a
//! row is is arithmetic, not a sum over the list.

use super::diff::{self, DiffView};
use super::graph::{self, GraphCell};
use super::widgets::{
    self, AMBER, AMBER_BORDER, BLUE, BORDER, ButtonSize, DANGER, DIM, DIM_RAISED, DIM_SELECTED, HOVER, MINT, SELECTED, SELECTED_BORDER, TEXT, TEXT_2, framed,
    quad, text,
};
use super::{ActionView, ButtonView, GitView, InputView, NoticeView, Status};
use crate::gitpanel::{GAP, ROW_GAP};
use crate::scene::{Font, Prim, Rect, Rgba, rgb};
use crate::ui::{Hit, Ui};

/// A commit's row, and from one row's top to the next.
pub const ROW_H: f32 = 26.0;
pub const PITCH: f32 = ROW_H + ROW_GAP;
/// The right-hand columns: avatar, short SHA, age; the gaps between them
/// and the room right of the age.
pub const AVATAR_W: f32 = 16.0;
pub const SHA_W: f32 = 58.0;
pub const AGE_W: f32 = 26.0;
pub const COL_GAP: f32 = 8.0;
pub const PAD_R: f32 = 10.0;
/// A ref chip: height, padding, text size.
pub const CHIP_H: f32 = 18.0;
pub const CHIP_PAD: f32 = 9.0;
pub const CHIP_SIZE: f32 = 10.0;

/// The detail card under the list: its padding, the title line (24pt
/// buttons), the name field and its error, the who-and-when line, a file's
/// row, the room between those parts.
pub const CARD_PAD: f32 = 12.0;
pub const TITLE_H: f32 = 24.0;
pub const FIELD_H: f32 = 30.0;
pub const ERROR_H: f32 = 18.0;
pub const META_H: f32 = 18.0;
pub const FILE_H: f32 = 26.0;
pub const FILE_GAP: f32 = 1.0;
pub const PART_GAP: f32 = 10.0;
/// Most file rows the card lists; past that, the last says how many more.
pub const MAX_FILES: usize = 4;

/// What a ref chip is, and so its colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefStyle {
    /// HEAD: solid mint.
    Head,
    /// The branch checked out: mint on the selected fill.
    Current,
    /// Another local branch: blue.
    Branch,
    /// A remote branch: dim, outlined.
    Remote,
    /// A tag: amber.
    Tag,
    /// "+N": the chips that did not fit.
    More,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefChip {
    pub style: RefStyle,
    pub name: String,
}

/// One commit's row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommitRow {
    /// `None` while the list is filtered: the graph of a filtered log has
    /// gaps, so it is not drawn.
    pub graph: Option<GraphCell>,
    pub refs: Vec<RefChip>,
    pub subject: String,
    /// A merge's subject is dim.
    pub merge: bool,
    pub author: String,
    pub sha: String,
    pub age: String,
}

/// A file the commit changed.
#[derive(Clone, Debug, PartialEq)]
pub struct FileLine {
    pub status: Status,
    pub dir: String,
    pub name: String,
    /// Lines added and removed; `None` for a binary file.
    pub counts: Option<(u32, u32)>,
}

/// The name field of "Branch here" and "Tag here".
#[derive(Clone, Debug, PartialEq)]
pub struct NameFieldView {
    pub input: InputView,
    /// Why the name was refused, under the field.
    pub error: Option<String>,
    /// Its index for `Screen::action` (a click gives it the keys).
    pub action: u8,
}

/// What the diff part shows.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailBody {
    Loading,
    Failed(String),
    /// The commit changes no file (an empty commit, a merge that took
    /// its first parent's tree): why there is no diff.
    Empty(String),
    Diff(DiffView),
}

/// The selected commit, under the list.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailView {
    pub subject: String,
    pub buttons: Vec<ActionView>,
    pub author: String,
    /// "committed 2h ago".
    pub when: String,
    pub sha: String,
    /// "parent 7be0d14", "root commit", "merge · diff against 7be0d14".
    pub parents: String,
    /// "3 files", and the lines added and removed over them.
    pub summary: String,
    pub added: u32,
    pub removed: u32,
    /// The rows of files (at most `MAX_FILES`, the last one "N more" when
    /// there are more), the first one's action index, and the file whose
    /// diff is at the top of the diff part.
    pub files: Vec<FileLine>,
    pub more: usize,
    pub file_action: u8,
    pub current: Option<usize>,
    pub field: Option<NameFieldView>,
    pub body: DetailBody,
    /// The diff has the keys (↩): its box is outlined in mint.
    pub focused: bool,
}

impl DetailView {
    /// Rows the file list takes.
    pub fn file_rows(&self) -> usize {
        self.files.len() + usize::from(self.more > 0)
    }
}

/// The rows of file list for `n` files: rows of files, and how many are
/// left for an "N more files" row.
pub fn file_rows(n: usize) -> (usize, usize) {
    if n <= MAX_FILES { (n, 0) } else { (MAX_FILES - 1, n - (MAX_FILES - 1)) }
}

/// Room above the diff inside the card's padding, for `rows` file rows
/// and a name field (with an error under it).
pub fn above_diff(rows: usize, field: bool, error: bool) -> f32 {
    let mut h = TITLE_H + PART_GAP + META_H + PART_GAP;
    if field {
        h += FIELD_H + PART_GAP + if error { ERROR_H } else { 0.0 };
    }
    if rows > 0 {
        h += rows as f32 * (FILE_H + FILE_GAP) - FILE_GAP + PART_GAP;
    }
    h
}

/// The diff part's size in points, for a body `width` wide and a detail
/// taking `below` points under the list (the gap over the card included).
pub fn diff_size(width: f32, below: f32, rows: usize, field: bool, error: bool) -> (f32, f32) {
    let w = (width - 2.0 * CARD_PAD).max(0.0);
    let h = (below - GAP - 2.0 * CARD_PAD - above_diff(rows, field, error)).max(0.0);
    (w, h)
}

/// The card of the detail in `area`, the screen's room under its toolbar.
fn card_rect(area: Rect, c: &CommitsView, s: f32) -> Option<Rect> {
    let list = (area.h - c.below * s).max(0.0);
    (c.below > GAP).then(|| Rect::new(area.x, area.y + list + GAP * s, area.w, ((c.below - GAP) * s).max(0.0)))
}

/// Where the diff of the detail is drawn in `area`, when there is room for
/// it (see `draw_detail`).
pub fn diff_rect(area: Rect, c: &CommitsView, s: f32) -> Option<Rect> {
    let (d, card) = (c.detail.as_ref()?, card_rect(area, c, s)?);
    let inner = card.inset(CARD_PAD * s);
    let error = d.field.as_ref().is_some_and(|f| f.error.is_some());
    let y = inner.y + above_diff(d.file_rows(), d.field.is_some(), error) * s;
    let r = Rect::new(inner.x, y, inner.w, (inner.y + inner.h - y).max(0.0));
    (r.h >= 20.0 * s).then_some(r)
}

/// The Commits screen's body.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitsView {
    /// "All branches", the current branch or the one picked: left of the
    /// filter; the ▾ beside it picks another.
    pub scope: ActionView,
    pub pick: ActionView,
    /// Every row's height and stop, and the rows from `first`.
    pub heights: Vec<f32>,
    pub stops: Vec<bool>,
    pub first: usize,
    pub rows: Vec<CommitRow>,
    /// Lanes of the graph column (0: no graph).
    pub lanes: usize,
    /// In place of the rows when there are none (a filter matched nothing).
    pub empty: Option<NoticeView>,
    /// Points under the list for the detail, the gap over it included.
    pub below: f32,
    /// The list has the keys (else the diff does).
    pub list_keys: bool,
    /// The list's selection and scroll when the page shown is not the
    /// list's own (the diff has the keys): the panel's are the page's.
    pub selected: Option<usize>,
    pub top: Option<f32>,
    pub detail: Option<DetailView>,
}

/// The scope button and its ▾ at the left of `filter`; the rect left for
/// the field.
pub(in crate::ui) fn toolbar(ui: &mut Ui, out: &mut Vec<Prim>, filter: Rect, c: &CommitsView) -> Rect {
    let s = ui.s;
    let pw = widgets::button_width(ui, &c.pick.button, ButtonSize::Regular);
    let room = filter.w / 2.0 - pw - 12.0 * s;
    // A long branch name is cut to the room, not the buttons dropped: they
    // show whatever the log is of.
    let mut scope = c.scope.clone();
    let full: Vec<char> = c.scope.button.label.chars().collect();
    let mut n = full.len();
    while widgets::button_width(ui, &scope.button, ButtonSize::Regular) > room && n > 3 {
        n -= 1;
        scope.button.label = full[..n].iter().collect::<String>() + "…";
    }
    if widgets::button_width(ui, &scope.button, ButtonSize::Regular) > room {
        scope.button.keys = None;
    }
    if widgets::button_width(ui, &scope.button, ButtonSize::Regular) > room {
        return filter;
    }
    let mut x = filter.x;
    for b in [&scope, &c.pick] {
        let hit = Hit::GitAction(b.action);
        let hover = ui.hover == hit;
        let r = widgets::button(ui, out, x, filter.y + filter.h / 2.0, &b.button, ButtonSize::Regular, hover);
        ui.hits.push((r, hit));
        x = r.x + r.w + 4.0 * s;
    }
    let x = x + 4.0 * s;
    Rect { x, w: filter.w - (x - filter.x), ..filter }
}

/// Draw `c` in `area` (the list's rect; the detail takes its bottom).
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, area: Rect, v: &GitView, c: &CommitsView) {
    let s = ui.s;
    let list = Rect::new(area.x, area.y, area.w, (area.h - c.below * s).max(0.0));
    let start = out.len();
    draw_list(ui, out, list, v, c);
    if v.screen.stale {
        super::fade(&mut out[start..]);
    }
    if let Some((d, r)) = c.detail.as_ref().zip(card_rect(area, c, s)) {
        draw_detail(ui, out, r, d);
    }
}

fn draw_list(ui: &mut Ui, out: &mut Vec<Prim>, list: Rect, v: &GitView, c: &CommitsView) {
    let s = ui.s;
    if c.heights.is_empty() {
        if let Some(n) = &c.empty {
            let hover = ui.hover;
            widgets::notice(ui, out, list, n, hover);
        }
        return;
    }
    let top = c.top.unwrap_or(v.top);
    let selected = if c.list_keys { v.selected } else { c.selected };
    let (lo, hi) = (list.y, list.y + list.h);
    let y_of = |i: usize| list.y + (i as f32 * PITCH - top) * s;
    let whole = |y: f32| y >= lo - 0.5 && y + ROW_H * s <= hi + 0.5;
    // Fills under everything, then the graph, then each row's text.
    for (k, _) in c.rows.iter().enumerate() {
        let i = c.first + k;
        let y = y_of(i);
        if !whole(y) {
            continue;
        }
        let r = Rect::new(list.x, y, list.w, ROW_H * s);
        if selected == Some(i) {
            // The terminal has the keys: the selection stays, in grey.
            widgets::selection(ui, out, r, false, v.focused);
        } else if c.list_keys && ui.hover == Hit::GitRow(i) {
            quad(out, r, 7.0 * s, HOVER);
        }
    }
    if c.lanes > 0 {
        for (k, row) in c.rows.iter().enumerate() {
            let Some(cell) = &row.graph else {
                continue;
            };
            let cy = y_of(c.first + k) + ROW_H * s / 2.0;
            for q in graph::cell(cell, list.x, cy, PITCH * s, c.lanes, s) {
                if let Some(q) = graph::clip(q, lo, hi) {
                    out.push(Prim::Quad(q));
                }
            }
        }
    }
    for (k, row) in c.rows.iter().enumerate() {
        let i = c.first + k;
        let y = y_of(i);
        if !whole(y) {
            continue;
        }
        let r = Rect::new(list.x, y, list.w, ROW_H * s);
        let hit = Hit::GitRow(i);
        let (sel, hov) = (selected == Some(i), c.list_keys && ui.hover == hit);
        commit_row(ui, out, r, row, graph::width(c.lanes), (sel, hov));
        if c.list_keys {
            ui.hits.push((Rect { h: r.h + ROW_GAP * s, ..r }, hit));
        }
    }
}

fn dim_on(selected: bool, hover: bool) -> Rgba {
    if selected {
        DIM_SELECTED
    } else if hover {
        DIM_RAISED
    } else {
        DIM
    }
}

/// A commit's row in `r`: past the graph's `graph` points, the chips and
/// the subject, then the author, SHA and age at the right.
fn commit_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &CommitRow, graph: f32, (sel, hov): (bool, bool)) {
    let s = ui.s;
    let cy = r.y + r.h / 2.0;
    let dim = dim_on(sel, hov);
    let right = r.x + r.w - PAD_R * s;
    let size = 12.0 * s;
    let age_w = ui.width(&row.age, Font::Ui, size).min(AGE_W * s);
    widgets::text_cut(ui, out, right - age_w, cy, &row.age, (Font::Ui, size, dim), AGE_W * s);
    let sha_x = right - AGE_W * s - COL_GAP * s - SHA_W * s;
    widgets::text_cut(ui, out, sha_x, cy, &row.sha, (Font::Mono, size, dim), SHA_W * s);
    let av_x = sha_x - COL_GAP * s - AVATAR_W * s;
    widgets::avatar(ui, out, av_x, cy, &row.author);
    let end = av_x - 10.0 * s;
    let mut x = r.x + if graph > 0.0 { graph * s } else { 10.0 * s };
    if end - x < 20.0 * s {
        return;
    }
    let (font, color) = match (sel, row.merge) {
        (_, true) => (Font::Ui, dim),
        (true, false) => (Font::UiMedium, TEXT),
        (false, false) => (Font::Ui, TEXT),
    };
    if !row.refs.is_empty() {
        // The chips get what the subject leaves, but at least a half of the
        // room, and the subject keeps at least two fifths (or what it needs);
        // what does not fit is counted in a "+N" chip, and a lone chip too
        // long is cut.
        let avail = end - x;
        let subject = ui.width(&row.subject, font, 13.0 * s).min(avail * 0.4);
        let room = (avail - subject - 8.0 * s).max(avail * 0.5);
        let used = ref_chips(ui, out, x, cy, &row.refs, room);
        if used > 0.0 {
            x += used + 8.0 * s;
        }
    }
    if end - x > 8.0 * s {
        widgets::text_cut(ui, out, x, cy, &row.subject, (font, 13.0 * s, color), end - x);
    }
}

fn chip_colors(style: RefStyle) -> (Rgba, Rgba, Rgba) {
    const NONE: Rgba = [0.0; 4];
    match style {
        RefStyle::Head => (MINT, MINT, rgb(0x0D1712, 1.0)),
        RefStyle::Current => (SELECTED, SELECTED_BORDER, MINT),
        RefStyle::Branch => (NONE, rgb(0x3B4A66, 1.0), BLUE),
        RefStyle::Remote | RefStyle::More => (NONE, BORDER, DIM),
        RefStyle::Tag => (NONE, AMBER_BORDER, AMBER),
    }
}

fn chip_font(style: RefStyle) -> Font {
    if style == RefStyle::Head { Font::MonoBold } else { Font::Mono }
}

fn chip_icon(style: RefStyle) -> bool {
    matches!(style, RefStyle::Current | RefStyle::Branch | RefStyle::Tag)
}

/// Width of a ref chip with `name`.
fn ref_chip_width(ui: &mut Ui, style: RefStyle, name: &str) -> f32 {
    let s = ui.s;
    2.0 * CHIP_PAD * s + ui.width(name, chip_font(style), CHIP_SIZE * s) + if chip_icon(style) { 18.0 * s } else { 0.0 }
}

/// A ref chip at `x`, `max` wide at most (the name is cut to fit); its width.
fn ref_chip(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, chip: &RefChip, max: f32) -> f32 {
    let (s, hair) = (ui.s, ui.hair);
    let font = chip_font(chip.style);
    let size = CHIP_SIZE * s;
    let icon_w = if chip_icon(chip.style) { 18.0 * s } else { 0.0 };
    let text_room = (max - 2.0 * CHIP_PAD * s - icon_w).max(0.0);
    let name = crate::ui::ellipsize(ui, &chip.name, font, size, text_room);
    let w = (2.0 * CHIP_PAD * s + icon_w + ui.width(&name, font, size)).min(max);
    let h = CHIP_H * s;
    let (fill, border, color) = chip_colors(chip.style);
    framed(out, Rect::new(x, cy - h / 2.0, w, h), h / 2.0, fill, border, hair);
    let mut at = x + CHIP_PAD * s;
    if chip_icon(chip.style) {
        let (ix, iy, isz) = (at, cy - 6.5 * s, 13.0 * s);
        if chip.style == RefStyle::Tag {
            tag_icon(out, ix, iy, isz, color);
        } else {
            widgets::icon(out, super::Icon::Branch, ix, iy, isz, color);
        }
        at += icon_w;
    }
    text(out, at, cy, name, (font, size, color), None);
    w
}

/// The chips of `refs` from `x`, in at most `room`: as many whole as fit
/// with a "+N" for the rest; the first is cut when even it does not fit.
/// Their width.
fn ref_chips(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, refs: &[RefChip], room: f32) -> f32 {
    let s = ui.s;
    let gap = 6.0 * s;
    let widths: Vec<f32> = refs.iter().map(|c| ref_chip_width(ui, c.style, &c.name)).collect();
    let fit = chips_fit(&widths, room, gap, |n| ref_chip_width(ui, RefStyle::More, &format!("+{n}")));
    let mut at = x;
    for (k, c) in refs.iter().take(fit.max(1)).enumerate() {
        if k > 0 {
            at += gap;
        }
        let max = if fit == 0 { room - if refs.len() > 1 { gap + ref_chip_width(ui, RefStyle::More, &format!("+{}", refs.len() - 1)) } else { 0.0 } } else { widths[k] };
        if max < 24.0 * s {
            break;
        }
        at += ref_chip(ui, out, at, cy, c, max);
    }
    let shown = fit.max(1).min(refs.len());
    if shown < refs.len() {
        let more = RefChip { style: RefStyle::More, name: format!("+{}", refs.len() - shown) };
        let w = ref_chip_width(ui, RefStyle::More, &more.name);
        if at + gap + w <= x + room + 0.5 {
            at += gap;
            at += ref_chip(ui, out, at, cy, &more, w);
        }
    }
    at - x
}

/// How many chips of `widths` fit whole in `room`, `gap` apart, leaving
/// room for the "+N" chip (`more(n)` wide) when some are left out.
pub fn chips_fit(widths: &[f32], room: f32, gap: f32, mut more: impl FnMut(usize) -> f32) -> usize {
    let total = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    if total <= room {
        return widths.len();
    }
    let mut used = 0.0;
    for (k, w) in widths.iter().enumerate() {
        let with = used + if k > 0 { gap } else { 0.0 } + w;
        if with + gap + more(widths.len() - k - 1) > room {
            return k;
        }
        used = with;
    }
    widths.len()
}

/// The design's tag icon (a label with a hole) on the 24 unit grid.
fn tag_icon(out: &mut Vec<Prim>, x: f32, y: f32, size: f32, c: Rgba) {
    let u = size / 24.0;
    let w = 2.0 * u;
    let pts = [(4.0, 4.0), (12.0, 4.0), (20.0, 12.0), (12.0, 20.0), (4.0, 12.0), (4.0, 4.0)];
    for pair in pts.windows(2) {
        let (a, b) = ((x + pair[0].0 * u, y + pair[0].1 * u), (x + pair[1].0 * u, y + pair[1].1 * u));
        if (a.0 - b.0).abs() < 0.01 || (a.1 - b.1).abs() < 0.01 {
            quad(out, Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, (a.0 - b.0).abs() + w, (a.1 - b.1).abs() + w), w / 2.0, c);
            continue;
        }
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let steps = (len / (w * 0.35)).ceil().max(1.0) as usize;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            quad(out, Rect::new(a.0 + (b.0 - a.0) * t - w / 2.0, a.1 + (b.1 - a.1) * t - w / 2.0, w, w), w / 2.0, c);
        }
    }
    let d = 2.4 * u;
    quad(out, Rect::new(x + 8.5 * u - d / 2.0, y + 8.5 * u - d / 2.0, d, d), d / 2.0, c);
}

/// The detail card in `r`.
fn draw_detail(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, d: &DetailView) {
    let s = ui.s;
    if r.h < 2.0 * CARD_PAD * s + TITLE_H * s {
        return;
    }
    widgets::card(ui, out, r);
    let inner = r.inset(CARD_PAD * s);
    let mut y = inner.y;
    // The subject, and the buttons at the right.
    let cy = y + TITLE_H * s / 2.0;
    let mut right = inner.x + inner.w;
    for b in d.buttons.iter().rev() {
        let w = widgets::button_width(ui, &b.button, ButtonSize::Toolbar);
        if right - w < inner.x + inner.w * 0.4 {
            break;
        }
        let hit = Hit::GitAction(b.action);
        let hover = ui.hover == hit;
        let br = widgets::button(ui, out, right - w, cy, &b.button, ButtonSize::Toolbar, hover);
        ui.hits.push((br, hit));
        right -= w + 6.0 * s;
    }
    widgets::text_cut(ui, out, inner.x, cy, &d.subject, (Font::UiBold, 14.0 * s, TEXT), (right - 6.0 * s - inner.x).max(0.0));
    y += (TITLE_H + PART_GAP) * s;
    if let Some(f) = &d.field {
        let fr = Rect::new(inner.x, y, inner.w, FIELD_H * s);
        widgets::input(ui, out, fr, &f.input, Some("↩"));
        ui.hits.push((fr, Hit::GitAction(f.action)));
        y += FIELD_H * s;
        if let Some(e) = &f.error {
            widgets::text_cut(ui, out, inner.x + 2.0 * s, y + ERROR_H * s / 2.0 + 2.0 * s, e, (Font::Ui, 12.0 * s, DANGER), inner.w);
            y += ERROR_H * s;
        }
        y += PART_GAP * s;
    }
    meta_line(ui, out, inner.x, y + META_H * s / 2.0, inner.x + inner.w, d);
    y += (META_H + PART_GAP) * s;
    let rows = d.file_rows();
    for (i, f) in d.files.iter().enumerate() {
        let fr = Rect::new(inner.x, y, inner.w, FILE_H * s);
        file_row(ui, out, fr, f, d.current == Some(i), Hit::GitAction(d.file_action.saturating_add(i as u8)));
        y += (FILE_H + FILE_GAP) * s;
    }
    if d.more > 0 {
        let t = format!("{} more file{}", d.more, if d.more == 1 { "" } else { "s" });
        widgets::text_cut(ui, out, inner.x + 8.0 * s, y + FILE_H * s / 2.0, &t, (Font::Ui, 12.0 * s, DIM_RAISED), inner.w - 16.0 * s);
        y += (FILE_H + FILE_GAP) * s;
    }
    if rows > 0 {
        y += (PART_GAP - FILE_GAP) * s;
    }
    let area = Rect::new(inner.x, y, inner.w, (inner.y + inner.h - y).max(0.0));
    if area.h < 20.0 * s {
        return;
    }
    match &d.body {
        DetailBody::Loading => {
            widgets::text_cut(ui, out, area.x + 4.0 * s, area.y + 10.0 * s, "Reading the commit…", (Font::Ui, 12.5 * s, DIM_RAISED), area.w);
        }
        DetailBody::Empty(why) => {
            widgets::text_cut(ui, out, area.x + 4.0 * s, area.y + 10.0 * s, why, (Font::Ui, 12.5 * s, DIM_RAISED), area.w);
        }
        DetailBody::Failed(why) => {
            widgets::text_cut(ui, out, area.x + 4.0 * s, area.y + 10.0 * s, why, (Font::Ui, 12.5 * s, DANGER), area.w);
        }
        DetailBody::Diff(v) => {
            diff::draw(ui, out, area, v);
            if d.focused {
                let g = 3.0 * s;
                framed(out, Rect::new(area.x - g, area.y - g, area.w + 2.0 * g, area.h + 2.0 * g), 10.0 * s, [0.0; 4], SELECTED_BORDER, ui.hair);
            }
        }
    }
}

/// "ZÅ Zoë Ångström committed 2h ago · a3f9c21 parent 7be0d14", and at
/// the right "3 files +84 −6"; what does not fit is cut from the end.
fn meta_line(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, d: &DetailView) {
    let s = ui.s;
    let size = 12.0 * s;
    let cw = widgets::draw_counts(ui, out, right, cy, d.added, d.removed);
    let sw = ui.width(&d.summary, Font::Ui, size);
    let mut end = right - cw;
    if end - sw - 8.0 * s > x + 120.0 * s {
        text(out, end - 8.0 * s - sw, cy, d.summary.clone(), (Font::Ui, size, DIM_RAISED), None);
        end -= sw + 8.0 * s;
    }
    end -= 10.0 * s;
    let mut at = x;
    at += widgets::avatar(ui, out, at, cy, &d.author) + 8.0 * s;
    let parts: [(&str, Font, Rgba); 5] =
        [(&d.author, Font::Ui, TEXT_2), (&d.when, Font::Ui, DIM_RAISED), ("·", Font::Ui, DIM_RAISED), (&d.sha, Font::Mono, TEXT_2), (&d.parents, Font::Mono, DIM_RAISED)];
    for (t, font, c) in parts {
        if t.is_empty() {
            continue;
        }
        let room = end - at;
        if room < 16.0 * s {
            break;
        }
        at += widgets::text_cut(ui, out, at, cy, t, (font, size, c), room) + 8.0 * s;
    }
}

fn file_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, f: &FileLine, sel: bool, hit: Hit) {
    let s = ui.s;
    let hov = ui.hover == hit;
    widgets::row_fill(ui, out, r, sel, hov, false);
    ui.hits.push((r, hit));
    let cy = r.y + r.h / 2.0;
    widgets::status_box(ui, out, r.x + 8.0 * s, cy, f.status);
    let right = r.x + r.w - 8.0 * s;
    let cw = match f.counts {
        Some((a, d)) => widgets::draw_counts(ui, out, right, cy, a, d),
        None => {
            let w = ui.width("binary", Font::Ui, 12.0 * s);
            text(out, right - w, cy, "binary", (Font::Ui, 12.0 * s, DIM_RAISED), None);
            w
        }
    };
    let x = r.x + 36.0 * s;
    let end = right - cw - 10.0 * s;
    let size = 12.5 * s;
    // The folder is cut before the name.
    let name_w = ui.width(&f.name, Font::Mono, size).min((end - x).max(0.0));
    let mut at = x;
    if !f.dir.is_empty() && end - at - name_w > 12.0 * s {
        at += widgets::text_cut(ui, out, at, cy, &f.dir, (Font::Mono, size, if sel { DIM_SELECTED } else { DIM_RAISED }), end - at - name_w);
    }
    if end - at > 4.0 * s {
        widgets::text_cut(ui, out, at, cy, &f.name, (Font::Mono, size, TEXT), end - at);
    }
}

/// The button of the scope: "All branches", or the branch the log is of
/// (`a` goes between every branch and the current one).
pub fn scope_button(label: &str) -> ButtonView {
    ButtonView { label: label.into(), kind: super::ButtonKind::Default, icon: Some(super::Icon::Branch), keys: Some("a".into()), disabled: false }
}

/// The ▾ beside the scope: the branch picker.
pub fn pick_button() -> ButtonView {
    ButtonView { label: String::new(), kind: super::ButtonKind::Default, icon: Some(super::Icon::ChevronDown), keys: Some("⇧B".into()), disabled: false }
}

/// The detail's text for a commit's parents: one, none, or a merge's
/// (diffed against its first parent).
pub fn parents_text(parents: &[String]) -> String {
    let short = |p: &String| p[..p.len().min(7)].to_string();
    match parents {
        [] => "root commit".into(),
        [p] => format!("parent {}", short(p)),
        [first, rest @ ..] => {
            let others: Vec<String> = rest.iter().map(short).collect();
            format!("merge of {} + {} · diff against {}", short(first), others.join(" + "), short(first))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_fit_with_room_for_more() {
        let more = |_| 20.0;
        assert_eq!(chips_fit(&[30.0, 30.0], 70.0, 6.0, more), 2, "all fit, no +N");
        // Three of 30: 102 with gaps; in 80, one fits with "+2" (30 + 6 + 20).
        assert_eq!(chips_fit(&[30.0, 30.0, 30.0], 80.0, 6.0, more), 1);
        assert_eq!(chips_fit(&[30.0, 30.0, 30.0], 92.0, 6.0, more), 2);
        assert_eq!(chips_fit(&[100.0, 30.0], 80.0, 6.0, more), 0, "the first is cut");
    }

    use crate::scene::FakeMeasure as Fake;

    fn chips_shown(out: &[Prim]) -> Vec<String> {
        out.iter().filter_map(|p| if let Prim::Label(l) = p && l.size == CHIP_SIZE { Some(l.text.clone()) } else { None }).collect()
    }

    /// HEAD's row in the narrow panel names its branches when the subject
    /// leaves room for them, and counts only the rest.
    #[test]
    fn head_row_shows_the_refs_that_fit() {
        let r = |style, name: &str| RefChip { style, name: name.into() };
        let refs = vec![r(RefStyle::Head, "HEAD"), r(RefStyle::Current, "main"), r(RefStyle::Remote, "origin/main"), r(RefStyle::Remote, "origin/HEAD")];
        let draw = |subject: &str| {
            let mut m = Fake;
            let mut u = Ui { s: 1.0, hair: 1.0, hover: Hit::None, m: &mut m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
            let mut out = Vec::new();
            // The list of the 520 pt panel.
            let row = CommitRow { refs: refs.clone(), subject: subject.into(), author: "Ana".into(), sha: "1a2b3c4".into(), age: "2h".into(), ..CommitRow::default() };
            commit_row(&mut u, &mut out, Rect::new(0.0, 0.0, 436.0, ROW_H), &row, 30.0, (false, false));
            chips_shown(&out)
        };
        let short = draw("Fix wrap");
        assert!(short.len() > 2 && short[1] == "main", "{short:?}");
        assert!(short.last().unwrap().starts_with('+') || short.len() == refs.len(), "{short:?}");
        let long = draw("Keep two tests from depending on the scan's speed and git's wording");
        assert!(long.len() >= 2 && long[1] != "+3", "a long subject still leaves a half: {long:?}");
    }

    #[test]
    fn the_detail_leaves_the_rest_to_the_diff() {
        assert_eq!(file_rows(3), (3, 0));
        assert_eq!(file_rows(4), (4, 0));
        assert_eq!(file_rows(10), (3, 7));
        let plain = above_diff(0, false, false);
        assert_eq!(plain, TITLE_H + META_H + 2.0 * PART_GAP);
        assert_eq!(above_diff(3, false, false), plain + 3.0 * FILE_H + 2.0 * FILE_GAP + PART_GAP);
        assert_eq!(above_diff(0, true, true), plain + FIELD_H + ERROR_H + PART_GAP);
        let (w, h) = diff_size(500.0, 400.0, 3, false, false);
        assert_eq!(w, 500.0 - 2.0 * CARD_PAD);
        assert_eq!(h, 400.0 - GAP - 2.0 * CARD_PAD - above_diff(3, false, false));
        assert_eq!(diff_size(500.0, 10.0, 3, false, false).1, 0.0);
    }

    #[test]
    fn parents_say_root_and_merge() {
        let p = |v: &[&str]| parents_text(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(p(&[]), "root commit");
        assert_eq!(p(&["7be0d14aaaa"]), "parent 7be0d14");
        assert_eq!(p(&["7be0d14aaaa", "3c90af4bbbb"]), "merge of 7be0d14 + 3c90af4 · diff against 7be0d14");
    }
}
