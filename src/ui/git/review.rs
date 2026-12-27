//! A pull request's review as drawn, over the whole window: the header
//! bar (Close review, the number and title, Unified | Split), the file
//! tree on the left with its progress and filter, the file's diff with its
//! threads inline, and the pending-review bar at the bottom.
//!
//! `gitpanel::review` lays everything out in points (`geometry` is shared
//! by both sides, so the screen knows how much room its rows have) and
//! gives only the rows in view; this draws them. Clicks go to
//! `Screen::action` with the indices the view carries.

use super::diff::{ADDED, ADDED_WORD, HUNK, Kind, NUMBER_PAD, NUMBER_W, REMOVED, REMOVED_WORD, SIZE, text_x};
use super::split::{SPLIT_NUMBER_W, SPLIT_TEXT_X};
use super::widgets::{
    self, BLUE, BORDER, ButtonSize, DANGER, DIM, DIM_RAISED, HOVER, MINT, SELECTED, SELECTED_BORDER, SURFACE_1, SURFACE_2, TEXT, TEXT_2,
    WINDOW, framed, icon, quad, text, text_cut,
};
use super::{ActionView, BannerView, ButtonView, ChipStyle, ChipView, Icon, InputView, NoticeView, Span, Status, Tone};
use crate::scene::{Font, Prim, Rect, Rgba};
use crate::ui::{Hit, Ui};

/// The file tree's share of the body, and its least and most width.
pub const TREE_SHARE: f32 = 0.26;
pub const TREE_MIN: f32 = 220.0;
pub const TREE_MAX: f32 = 360.0;
/// The body's padding, the header bar's height and the room under it.
pub const PAD: f32 = 14.0;
pub const HEAD_H: f32 = 32.0;
pub const HEAD_GAP: f32 = 12.0;
pub const BANNER_H: f32 = 40.0;
/// The pending-review bar.
pub const BAR_H: f32 = 52.0;
/// The file's header in the diff's box.
pub const FILE_HEAD_H: f32 = 40.0;
/// A row of the tree and the room between two.
pub const TREE_ROW_H: f32 = 26.0;
pub const TREE_PITCH: f32 = 27.0;
/// The tree's head: counts, progress bar, filter, and the room after each.
pub const TREE_HEAD_H: f32 = 18.0 + 8.0 + 4.0 + 12.0 + 30.0 + 12.0;
/// A thread's card: its padding, a comment's head line, a line of text,
/// the room between head and text and between comments, its actions, and
/// the room over and under the card.
pub const CARD_PAD: f32 = 12.0;
pub const CARD_HEAD: f32 = 18.0;
pub const CARD_LINE: f32 = 20.0;
pub const CARD_GAP: f32 = 4.0;
pub const CARD_BETWEEN: f32 = 10.0;
pub const CARD_ACTIONS: f32 = 30.0;
pub const CARD_TOP: f32 = 8.0;
pub const CARD_BOTTOM: f32 = 10.0;
/// A comment's text is indented past its avatar.
pub const CARD_TEXT_X: f32 = 26.0;
/// The "next file" row at the end of a file.
pub const NEXT_H: f32 = 38.0 + 12.0;
/// The empty side of a split row: the raised surface, so it reads as no
/// line rather than an empty one.
const BLANK: Rgba = SURFACE_2;
const NONE: Rgba = [0.0; 4];

/// Where the parts go in a body `w` × `h` points, in points from its
/// top left, in a window `window` points wide.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geometry {
    pub head: Rect,
    pub banner: Option<Rect>,
    /// The tree's column, and inside it the filter and the rows.
    pub tree: Rect,
    pub filter: Rect,
    pub tree_rows: Rect,
    /// The diff's box, and its rows under the file's header.
    pub diff: Rect,
    pub diff_rows: Rect,
    pub bar: Option<Rect>,
}

pub fn geometry(w: f32, h: f32, _window: f32, banner: bool, bar: bool) -> Geometry {
    // 26% of the body, 220–360 points, and never so wide that a diff with
    // room for split view loses it; at most 40% of a narrow body.
    let keep_split = match w - 2.0 * PAD - super::split::SPLIT_MIN {
        room if room >= TREE_MIN => room,
        // Too narrow for split whatever the tree: no cap.
        _ => f32::MAX,
    };
    let tree_w = (w * TREE_SHARE).clamp(TREE_MIN, TREE_MAX).min(keep_split).min((w * 0.4).max(0.0));
    let head = Rect::new(PAD, PAD, (w - 2.0 * PAD).max(0.0), HEAD_H);
    let mut y0 = PAD + HEAD_H + HEAD_GAP;
    let banner = banner.then(|| {
        let r = Rect::new(PAD, y0 + HEAD_GAP, (w - 2.0 * PAD).max(0.0), BANNER_H);
        y0 += HEAD_GAP + BANNER_H;
        r
    });
    let bottom = if bar { (h - BAR_H).max(y0) } else { h };
    let bar = bar.then(|| Rect::new(0.0, bottom, w, (h - bottom).max(0.0)));
    let tree = Rect::new(0.0, y0, tree_w, (bottom - y0).max(0.0));
    let filter = Rect::new(PAD, y0 + PAD + 18.0 + 8.0 + 4.0 + 12.0, (tree_w - PAD - 10.0).max(0.0), 30.0);
    let rows_y = y0 + PAD + TREE_HEAD_H;
    let tree_rows = Rect::new(8.0, rows_y, (tree_w - 8.0 - 10.0).max(0.0), (bottom - PAD - rows_y).max(0.0));
    let diff = Rect::new(tree_w + PAD, y0 + PAD, (w - tree_w - 2.0 * PAD).max(0.0), (bottom - y0 - 2.0 * PAD).max(0.0));
    let diff_rows = Rect::new(diff.x + 1.0, diff.y + FILE_HEAD_H, (diff.w - 2.0).max(0.0), (diff.h - FILE_HEAD_H - 1.0).max(0.0));
    Geometry { head, banner, tree, filter, tree_rows, diff, diff_rows, bar }
}

/// "43 files · 12 viewed · +612 −98".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: usize,
    pub viewed: usize,
    pub added: u64,
    pub removed: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReviewView {
    pub head: HeadView,
    pub banner: Option<BannerView>,
    pub tree: TreeView,
    pub diff: DiffPart,
    pub bar: Option<BarView>,
    /// What shows was read before GitHub was lost: drawn faded.
    pub stale: bool,
}

/// The header bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadView {
    pub close: ActionView,
    pub number: String,
    pub title: String,
    /// Split shows (else unified); split was asked for but has no room.
    pub split: bool,
    pub split_off: bool,
    /// The clicks on Unified and Split.
    pub modes: (u8, u8),
    pub totals: Option<Totals>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeView {
    pub totals: Option<Totals>,
    pub filter: InputView,
    pub filter_hit: u8,
    /// The rows in view, each with its top from the rows' area.
    pub rows: Vec<(f32, TreeRow)>,
    /// The files are being read: skeleton rows.
    pub loading: bool,
    /// Said in place of rows ("Nothing matches").
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub kind: TreeKind,
    /// `n` / `p` are on it.
    pub selected: bool,
    pub hit: Option<u8>,
    /// The click on the viewed box.
    pub box_hit: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TreeKind {
    /// A directory: its name (past the directory above it, when it is in
    /// it), folded or not, and on a folded one "36 · 9 viewed".
    Dir { name: String, indent: f32, folded: bool, count: Option<String> },
    File { status: Status, name: String, indent: f32, added: u32, removed: u32, viewed: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DiffPart {
    Loading(String),
    Notice(NoticeView),
    Diff(DiffArea),
}

impl Default for DiffPart {
    fn default() -> Self {
        DiffPart::Loading(String::new())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffArea {
    pub file: FileHead,
    pub split: bool,
    /// The rows in view, each with its top from the rows' area.
    pub rows: Vec<(f32, Row)>,
}

/// The file's header: status, folder and name, counts, Comment, Viewed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileHead {
    pub status: Option<Status>,
    pub dir: String,
    pub name: String,
    pub added: u32,
    pub removed: u32,
    pub comment: ActionView,
    pub viewed: ActionView,
    pub is_viewed: bool,
}

/// The column a card is in: the whole width, or a side of a split diff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Column {
    #[default]
    Full,
    Left,
    Right,
}

/// One side of a split row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Half {
    pub kind: Kind,
    /// The line's number on its first piece.
    pub number: Option<u32>,
    pub first: bool,
    pub text: String,
    pub marks: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Hunk(String),
    Note { text: String, button: Option<ActionView> },
    /// Unified: a piece of a line, with the cursor on its line or not.
    Line { kind: Kind, old: Option<u32>, new: Option<u32>, first: bool, text: String, marks: Vec<(usize, usize)>, cursor: bool, hit: Option<u8> },
    /// Split: both sides; the cursor's side.
    Pair { left: Option<Half>, right: Option<Half>, cursor: Option<Column>, hit: Option<u8> },
    NoNewline { left: bool, right: bool, split: bool },
    /// A label over cards ("Outdated").
    Label(String),
    Thread(Card),
    Composer(Composer),
    Next { status: Status, path: String, added: u32, removed: u32, hit: u8 },
    /// The end of the last file.
    End(String),
}

/// A review thread's card, laid out by the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub column: Column,
    /// The row's height, room over and under the card included.
    pub height: f32,
    /// Its parts, each with its top from the card's inner top.
    pub parts: Vec<(f32, CardLine)>,
    /// The cursor's line has it: `r` and `x` act on it.
    pub selected: bool,
    pub resolved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CardLine {
    /// Where an outdated thread was: path and line, and its chips.
    Place { text: String, chips: Vec<ChipView> },
    Head { avatar: String, name: String, pending: bool, age: String },
    /// A line of a comment's text (inline code in mono spans).
    Text(Vec<Span>),
    /// A line of a comment's body as GitHub renders it (`rich`).
    Rich(super::rich::RichLine),
    /// Reply… (its action; a click starts a reply), Resolve or Unresolve, and a resolved thread's
    /// Show / Hide of its comments.
    Actions { reply: Option<u8>, resolve: Option<ActionView>, fold: Option<ActionView> },
    /// The reply being written.
    Field(super::cards::FieldView),
}

impl CardLine {
    pub fn height(&self) -> f32 {
        match self {
            CardLine::Place { .. } | CardLine::Head { .. } => CARD_HEAD,
            CardLine::Text(_) => CARD_LINE,
            CardLine::Rich(l) => l.height,
            CardLine::Actions { .. } => CARD_ACTIONS,
            CardLine::Field(f) => super::cards::FieldView::height(f.rows),
        }
    }
}

/// A comment being written on a line, under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    pub column: Column,
    pub height: f32,
    /// "Comment on line 43 · new".
    pub title: String,
    pub field: super::cards::FieldView,
}

impl Composer {
    pub fn height_for(rows: usize) -> f32 {
        CARD_TOP + CARD_PAD + 22.0 + super::cards::FieldView::height(rows) + CARD_PAD + CARD_BOTTOM - 10.0
    }
}

/// The pending-review bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarView {
    /// A pending review exists: the amber chip shows.
    pub pending: bool,
    pub text: String,
    /// Discard (when there is something to discard), then Comment,
    /// Request changes and Approve.
    pub buttons: Vec<ActionView>,
}

/// Draw the review in `body`.
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, body: Rect, v: &ReviewView, window: f32) {
    let s = ui.s;
    let g = geometry(body.w / s, body.h / s, window, v.banner.is_some(), v.bar.is_some());
    let at = |r: Rect| Rect::new(body.x + r.x * s, body.y + r.y * s, r.w * s, r.h * s);
    let start = out.len();
    head(ui, out, at(g.head), &v.head);
    let rule = body.y + (PAD + HEAD_H + HEAD_GAP) * s;
    quad(out, Rect::new(body.x, rule - ui.hair, body.w, ui.hair), 0.0, BORDER);
    if let (Some(b), Some(r)) = (&v.banner, g.banner) {
        let hover = ui.hover;
        widgets::banner(ui, out, at(r), b, false, hover);
    }
    let tree_r = at(g.tree);
    quad(out, Rect::new(tree_r.x + tree_r.w - ui.hair, tree_r.y, ui.hair, tree_r.h), 0.0, BORDER);
    tree(ui, out, &g, at, &v.tree);
    diff(ui, out, at(g.diff), at(g.diff_rows), &v.diff);
    if v.stale {
        super::fade(&mut out[start..]);
    }
    if let (Some(b), Some(r)) = (&v.bar, g.bar) {
        bar(ui, out, at(r), b);
    }
}

fn action(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, a: &ActionView, size: ButtonSize) -> Rect {
    let hit = Hit::GitAction(a.action);
    let hov = ui.hover == hit && !a.button.disabled;
    let r = widgets::button(ui, out, x, cy, &a.button, size, hov);
    // A button that is off still takes the click: the screen says why.
    ui.hits.push((r, hit));
    r
}

fn head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, h: &HeadView) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let close = ButtonView { icon: Some(Icon::ChevronRight), ..h.close.button.clone() };
    let cr = action(ui, out, r.x, cy, &ActionView { button: close, action: h.close.action }, ButtonSize::Regular);
    // The modes at the right, the totals before them.
    let seg = |ui: &mut Ui, label: &str| 9.0 * s + ui.width(label, Font::Ui, 12.0 * s) + 9.0 * s;
    let (uw, sw) = (seg(ui, "Unified"), seg(ui, "Split"));
    let kw = widgets::keycap_width(ui, "d");
    let box_w = 2.0 * s + uw + 2.0 * s + sw + 2.0 * s;
    let mut end = right;
    if right - box_w - kw - 8.0 * s > cr.x + cr.w + 120.0 * s {
        widgets::keycap(ui, out, right - kw, cy, "d", DIM_RAISED);
        let bx = right - kw - 8.0 * s - box_w;
        framed(out, Rect::new(bx, cy - 15.0 * s, box_w, 30.0 * s), 8.0 * s, NONE, BORDER, hair);
        for (k, (label, w, on)) in [("Unified", uw, !h.split), ("Split", sw, h.split)].into_iter().enumerate() {
            let x = bx + 2.0 * s + if k == 0 { 0.0 } else { uw + 2.0 * s };
            let b = Rect::new(x, cy - 12.0 * s, w, 24.0 * s);
            let hit = Hit::GitAction(if k == 0 { h.modes.0 } else { h.modes.1 });
            if on {
                quad(out, b, 6.0 * s, SELECTED);
            } else if ui.hover == hit {
                quad(out, b, 6.0 * s, HOVER);
            }
            let c = if on { MINT } else if k == 1 && h.split_off { DIM } else { TEXT_2 };
            text(out, x + 9.0 * s, cy, label, (Font::Ui, 12.0 * s, c), None);
            ui.hits.push((b, hit));
        }
        end = bx - 14.0 * s;
        if let Some(t) = &h.totals {
            let parts = [
                (format!("{} files", t.files), Font::UiMedium, TEXT),
                (format!(" · {} viewed · ", t.viewed), Font::Ui, DIM),
                (format!("+{}", t.added), Font::Mono, MINT),
                (format!(" −{}", t.removed), Font::Mono, DANGER),
            ];
            let w: f32 = parts.iter().map(|(t, f, _)| ui.width(t, *f, 12.5 * s)).sum();
            if end - w > cr.x + cr.w + 160.0 * s {
                let mut x = end - w;
                for (t, f, c) in parts {
                    let tw = ui.width(&t, f, 12.5 * s);
                    text(out, x, cy, t, (f, 12.5 * s, c), None);
                    x += tw;
                }
                end -= w + 14.0 * s;
            }
        }
    }
    let mut x = cr.x + cr.w + 10.0 * s;
    if end - x > 40.0 * s {
        x += text_cut(ui, out, x, cy, &h.number, (Font::Mono, 13.0 * s, DIM), end - x) + 10.0 * s;
    }
    if end - x > 20.0 * s {
        text_cut(ui, out, x, cy, &h.title, (Font::UiBold, 14.0 * s, TEXT), end - x);
    }
}

fn tree(ui: &mut Ui, out: &mut Vec<Prim>, g: &Geometry, at: impl Fn(Rect) -> Rect, t: &TreeView) {
    let s = ui.s;
    let col = at(g.tree);
    let x0 = col.x + PAD * s;
    let right = col.x + col.w - 10.0 * s;
    let cy = col.y + (PAD + 9.0) * s;
    if let Some(tot) = &t.totals {
        text_cut(ui, out, x0, cy, &format!("{} of {} viewed", tot.viewed, tot.files), (Font::UiBold, 13.0 * s, TEXT), right - x0);
        widgets::draw_counts(ui, out, right, cy, tot.added.min(u32::MAX as u64) as u32, tot.removed.min(u32::MAX as u64) as u32);
        let bar = Rect::new(x0, col.y + (PAD + 18.0 + 8.0) * s, (right - x0).max(0.0), 4.0 * s);
        quad(out, bar, 2.0 * s, SURFACE_2);
        if tot.files > 0 && tot.viewed > 0 {
            quad(out, Rect { w: bar.w * (tot.viewed as f32 / tot.files as f32).min(1.0), ..bar }, 2.0 * s, MINT);
        }
    }
    let f = at(g.filter);
    widgets::input(ui, out, f, &t.filter, Some("t"));
    ui.hits.push((f, Hit::GitAction(t.filter_hit)));
    let area = at(g.tree_rows);
    if t.loading {
        let mut y = area.y;
        let mut k = 0;
        while y + 28.0 * s <= area.y + area.h && k < 10 {
            let w = area.w * [0.62, 0.48, 0.7, 0.55, 0.66][k % 5];
            quad(out, Rect::new(area.x + 8.0 * s, y + 8.0 * s, w, 10.0 * s), 4.0 * s, SURFACE_2);
            y += 28.0 * s;
            k += 1;
        }
        return;
    }
    if let Some(n) = &t.note {
        text_cut(ui, out, area.x + 8.0 * s, area.y + 13.0 * s, n, (Font::Ui, 12.5 * s, DIM), area.w - 16.0 * s);
    }
    for (y, row) in &t.rows {
        let r = Rect::new(area.x, area.y + y * s, area.w, TREE_ROW_H * s);
        if r.y < area.y - 0.5 || r.y + r.h > area.y + area.h + 0.5 {
            continue;
        }
        let hit = row.hit.map(Hit::GitAction);
        let hov = hit.is_some_and(|h| ui.hover == h);
        widgets::row_fill(ui, out, r, row.selected, hov, false);
        if let Some(h) = hit {
            ui.hits.push((r, h));
        }
        let cy = r.y + r.h / 2.0;
        let rr = r.x + r.w - 8.0 * s;
        match &row.kind {
            TreeKind::Dir { name, indent, folded, count } => {
                let mut x = r.x + (8.0 + indent) * s;
                icon(out, if *folded { Icon::ChevronRight } else { Icon::ChevronDown }, x, cy - 6.0 * s, 12.0 * s, DIM_RAISED);
                x += 16.0 * s;
                let mut end = rr;
                if let Some(c) = count {
                    let w = ui.width(c, Font::Mono, 12.0 * s);
                    if end - w > x + 40.0 * s {
                        text(out, end - w, cy, c.clone(), (Font::Mono, 12.0 * s, DIM), None);
                        end -= w + 8.0 * s;
                    }
                }
                // Cut in the middle: a folded chain of folders keeps its
                // first and last.
                let shown = widgets::cut_middle(ui, name, Font::Mono, 12.5 * s, end - x);
                text(out, x, cy, shown, (Font::Mono, 12.5 * s, TEXT_2), None);
            }
            TreeKind::File { status, name, indent, added, removed, viewed } => {
                let x = r.x + (8.0 + indent) * s;
                // The viewed box at the right, its own click.
                let bx = rr - 15.0 * s;
                widgets::checkbox(out, bx, cy, *viewed, s);
                if let Some(b) = row.box_hit {
                    ui.hits.push((Rect::new(bx - 6.0 * s, r.y, 27.0 * s, r.h), Hit::GitAction(b)));
                }
                let end = bx - 8.0 * s;
                let cw = widgets::draw_counts(ui, out, end, cy, *added, *removed);
                widgets::status_box(ui, out, x, cy, *status);
                let nx = x + 25.0 * s;
                let c = if *viewed && !row.selected { DIM } else { TEXT };
                // A long name keeps its start and its extension.
                let shown = widgets::cut_middle(ui, name, Font::Mono, 12.5 * s, (end - cw - 8.0 * s - nx).max(0.0));
                text(out, nx, cy, shown, (Font::Mono, 12.5 * s, c), None);
            }
        }
    }
}

fn diff(ui: &mut Ui, out: &mut Vec<Prim>, bx: Rect, rows: Rect, d: &DiffPart) {
    let (s, hair) = (ui.s, ui.hair);
    let a = match d {
        DiffPart::Loading(t) => {
            let cy = bx.y + 12.0 * s;
            icon(out, Icon::Commit, bx.x + 4.0 * s, cy - 7.0 * s, 14.0 * s, DIM);
            text_cut(ui, out, bx.x + 26.0 * s, cy, t, (Font::Ui, 12.5 * s, TEXT_2), bx.w - 30.0 * s);
            let mut y = bx.y + 30.0 * s;
            let mut k = 0;
            while y + widgets::SKELETON_H * s <= bx.y + bx.h && k < 8 {
                widgets::skeleton(out, Rect::new(bx.x, y, bx.w, widgets::SKELETON_H * s), k, s);
                y += widgets::SKELETON_H * s;
                k += 1;
            }
            return;
        }
        DiffPart::Notice(n) => {
            let hover = ui.hover;
            widgets::notice(ui, out, bx, n, hover);
            return;
        }
        DiffPart::Diff(a) => a,
    };
    framed(out, bx, 11.0 * s, WINDOW, BORDER, hair);
    file_head(ui, out, Rect::new(bx.x, bx.y, bx.w, FILE_HEAD_H * s), &a.file);
    // The cursor's rows: a line wrapped on several rows, or a range, has
    // one outline round them all.
    let mut cursor: Vec<Rect> = Vec::new();
    for (y, row) in &a.rows {
        let h = row_height(row) * s;
        let r = Rect::new(rows.x, rows.y + y * s, rows.w, h);
        if r.y + r.h <= rows.y + 0.5 || r.y >= rows.y + rows.h - 0.5 {
            continue;
        }
        // A card or a field only partly in view shows its part.
        let from = widgets::mark(ui, out);
        if let Some(c) = diff_row(ui, out, r, row, a.split) {
            match cursor.last_mut() {
                Some(last) if (last.x - c.x).abs() < 0.5 && (last.w - c.w).abs() < 0.5 && (last.y + last.h - c.y).abs() < 0.5 => last.h += c.h,
                _ => cursor.push(c),
            }
        }
        if r.y < rows.y - 0.5 || r.y + r.h > rows.y + rows.h + 0.5 {
            widgets::clip_band(ui, out, from, rows.y, rows.y + rows.h);
        }
    }
    for c in cursor {
        let from = widgets::mark(ui, out);
        outline(ui, out, c);
        widgets::clip_band(ui, out, from, rows.y, rows.y + rows.h);
    }
}

/// A row's height, in points.
pub fn row_height(row: &Row) -> f32 {
    use super::split::{HUNK_H, LINE_H, NOTE_H};
    match row {
        Row::Hunk(_) => HUNK_H,
        Row::Note { .. } => NOTE_H,
        Row::Line { .. } | Row::Pair { .. } | Row::NoNewline { .. } => LINE_H,
        Row::Label(_) => 28.0,
        Row::Thread(c) => c.height,
        Row::Composer(c) => c.height,
        Row::Next { .. } => NEXT_H,
        Row::End(_) => 40.0,
    }
}

fn file_head(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, f: &FileHead) {
    let (s, hair) = (ui.s, ui.hair);
    widgets::card_part(ui, out, r, super::CardPart::Top, 11.0 * s, SURFACE_1);
    quad(out, Rect::new(r.x + hair, r.y + r.h - hair, (r.w - 2.0 * hair).max(0.0), hair), 0.0, BORDER);
    let cy = r.y + r.h / 2.0;
    let mut right = r.x + r.w - 12.0 * s;
    // Viewed, then Comment, from the right.
    let viewed = ButtonView { icon: None, ..f.viewed.button.clone() };
    let vw = widgets::button_width(ui, &viewed, ButtonSize::Toolbar) + 22.0 * s;
    if right - vw > r.x + 200.0 * s {
        let vr = Rect::new(right - vw, cy - 13.0 * s, vw, 26.0 * s);
        let hit = Hit::GitAction(f.viewed.action);
        framed(out, vr, 7.0 * s, if ui.hover == hit { HOVER } else { NONE }, if f.is_viewed { SELECTED_BORDER } else { BORDER }, hair);
        widgets::checkbox(out, vr.x + 6.0 * s, cy, f.is_viewed, s);
        // Its words and keycap in the outline drawn above (no second one).
        let tx = vr.x + 28.0 * s;
        text(out, tx, cy, viewed.label.clone(), (Font::UiMedium, 12.0 * s, TEXT), None);
        if let Some(k) = &viewed.keys {
            let kx = tx + ui.width(&viewed.label, Font::UiMedium, 12.0 * s) + 8.0 * s;
            widgets::keycap(ui, out, kx, cy, k, DIM);
        }
        ui.hits.push((vr, hit));
        right -= vw + 8.0 * s;
        let cw = widgets::button_width(ui, &f.comment.button, ButtonSize::Toolbar);
        if right - cw > r.x + 200.0 * s {
            action(ui, out, right - cw, cy, &f.comment, ButtonSize::Toolbar);
            right -= cw + 10.0 * s;
        }
    }
    let mut x = r.x + 12.0 * s;
    if let Some(st) = f.status {
        widgets::status_box(ui, out, x, cy, st);
        x += 26.0 * s;
    }
    let cw = widgets::draw_counts(ui, out, right, cy, f.added, f.removed);
    let end = right - cw - 10.0 * s;
    let size = 13.0 * s;
    let nw = ui.width(&f.name, Font::MonoBold, size).min((end - x).max(0.0));
    if !f.dir.is_empty() && end - x - nw > 30.0 * s {
        x += text_cut(ui, out, x, cy, &f.dir, (Font::Mono, size, DIM_RAISED), end - x - nw);
    }
    text_cut(ui, out, x, cy, &f.name, (Font::MonoBold, size, TEXT), end - x);
}

/// The pieces' text with its changed words, from `tx`.
fn line_text(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, tx: f32, t: &str, (marks, word): (&[(usize, usize)], Rgba), end: f32) {
    let s = ui.s;
    let size = SIZE * s;
    let adv = ui.width("0000000000", Font::Mono, size) / 10.0;
    for &(a, b) in marks {
        let x0 = tx + a as f32 * adv;
        let w = ((b - a) as f32 * adv).min((end - x0).max(0.0));
        quad(out, Rect::new(x0, r.y + 1.0 * s, w, r.h - 2.0 * s), 2.0 * s, word);
    }
    if !t.is_empty() {
        text(out, tx, r.y + r.h / 2.0, t.to_string(), (Font::Mono, size, TEXT), Some((end - tx).max(0.0)));
    }
}

fn kind_colors(k: Kind) -> (Option<Rgba>, Rgba, &'static str, Rgba) {
    match k {
        Kind::Added => (Some(ADDED), ADDED_WORD, "+", MINT),
        Kind::Removed => (Some(REMOVED), REMOVED_WORD, "−", DANGER),
        Kind::Context => (None, WINDOW, " ", DIM),
    }
}

fn number(ui: &mut Ui, out: &mut Vec<Prim>, n: Option<u32>, right: f32, cy: f32) {
    if let Some(n) = n {
        let size = 12.0 * ui.s;
        let t = n.to_string();
        let w = ui.width(&t, Font::Mono, size);
        text(out, right - w, cy, t, (Font::Mono, size, DIM_RAISED), None);
    }
}

fn outline(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect) {
    let (s, hair) = (ui.s, ui.hair);
    framed(out, r, 3.0 * s, NONE, MINT, hair.max(1.0 * s).round());
}

pub(super) fn column_rect(r: Rect, c: Column) -> Rect {
    let half = (r.w / 2.0).floor();
    match c {
        Column::Full => r,
        Column::Left => Rect { w: half, ..r },
        Column::Right => Rect::new(r.x + half, r.y, r.w - half, r.h),
    }
}

/// Draw both sides of a split row in `r`; `over` draws what goes over their
/// colours and under their text.
pub(super) fn pair(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, left: Option<&Half>, right: Option<&Half>, over: impl FnOnce(&mut Vec<Prim>)) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let sides = [(Column::Left, left), (Column::Right, right)];
    for (c, half) in sides {
        let bg = half.map_or(Some(BLANK), |hf| kind_colors(hf.kind).0);
        if let Some(bg) = bg {
            quad(out, column_rect(r, c), 0.0, bg);
        }
    }
    over(out);
    for (c, half) in sides {
        let Some(hf) = half else {
            continue;
        };
        let hr = column_rect(r, c);
        let (_, word, sign, sc) = kind_colors(hf.kind);
        if hf.first {
            number(ui, out, hf.number, hr.x + (SPLIT_NUMBER_W - 10.0) * s, cy);
            text(out, hr.x + (SPLIT_NUMBER_W + 6.0) * s, cy, sign, (Font::Mono, SIZE * s, sc), None);
        }
        line_text(ui, out, hr, hr.x + SPLIT_TEXT_X * s, &hf.text, (&hf.marks, word), hr.x + hr.w - 12.0 * s);
    }
    let half = (r.w / 2.0).floor();
    quad(out, Rect::new(r.x + half - hair, r.y, hair, r.h), 0.0, BORDER);
}

/// "No newline at end of file" in the split row `r`, on the sides `on`.
pub(super) fn no_newline(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, on: (bool, bool)) {
    let s = ui.s;
    for (c, on) in [(Column::Left, on.0), (Column::Right, on.1)] {
        if on {
            let hr = column_rect(r, c);
            text_cut(ui, out, hr.x + SPLIT_TEXT_X * s, r.y + r.h / 2.0, "No newline at end of file", (Font::Ui, 11.5 * s, DIM_RAISED), hr.w - SPLIT_TEXT_X * s);
        }
    }
}

/// Draw `row` in `r`; where the cursor's outline goes, if it is on it.
fn diff_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &Row, split: bool) -> Option<Rect> {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    match row {
        Row::Hunk(h) => {
            quad(out, r, 0.0, HUNK);
            quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
            quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
            text_cut(ui, out, r.x + 12.0 * s, cy, h, (Font::Mono, 12.0 * s, BLUE), r.w - 24.0 * s);
        }
        Row::Note { text: t, button } => {
            let mut end = r.x + r.w - 12.0 * s;
            if let Some(b) = button {
                let w = widgets::button_width(ui, &b.button, ButtonSize::Toolbar);
                if end - w > r.x + 120.0 * s {
                    action(ui, out, end - w, cy, b, ButtonSize::Toolbar);
                    end -= w + 10.0 * s;
                }
            }
            icon(out, Icon::Warning, r.x + 12.0 * s, cy - 7.0 * s, 14.0 * s, DIM_RAISED);
            text_cut(ui, out, r.x + 34.0 * s, cy, t, (Font::Ui, 12.0 * s, DIM_RAISED), end - r.x - 34.0 * s);
        }
        Row::Line { kind, old, new, first, text: t, marks, cursor, hit } => {
            let (bg, word, sign, sc) = kind_colors(*kind);
            if let Some(bg) = bg {
                quad(out, r, 0.0, bg);
            }
            if *first {
                number(ui, out, *old, r.x + (1.0 + NUMBER_W - 6.0) * s, cy);
                number(ui, out, *new, r.x + (1.0 + 2.0 * NUMBER_W - 6.0) * s, cy);
                text(out, r.x + (1.0 + 2.0 * NUMBER_W + NUMBER_PAD) * s, cy, sign, (Font::Mono, SIZE * s, sc), None);
            }
            line_text(ui, out, r, r.x + text_x() * s, t, (marks, word), r.x + r.w - 8.0 * s);
            if let Some(h) = hit {
                ui.hits.push((r, Hit::GitAction(*h)));
            }
            if *cursor {
                return Some(r);
            }
        }
        Row::Pair { left, right, cursor, hit } => {
            pair(ui, out, r, left.as_ref(), right.as_ref(), |_| {});
            if let Some(h) = hit {
                ui.hits.push((r, Hit::GitAction(*h)));
            }
            if let Some(c) = cursor {
                return Some(column_rect(r, *c));
            }
        }
        Row::NoNewline { left, right, split: sp } => {
            if *sp {
                no_newline(ui, out, r, (*left, *right));
            } else {
                text_cut(ui, out, r.x + text_x() * s, cy, "No newline at end of file", (Font::Ui, 11.5 * s, DIM_RAISED), r.w - text_x() * s);
            }
        }
        Row::Label(t) => {
            widgets::section_label(ui, out, r.x + 12.0 * s, cy + 2.0 * s, t, None);
        }
        Row::Thread(c) => card(ui, out, r, c, split),
        Row::Composer(c) => composer(ui, out, r, c, split),
        Row::Next { status, path, added, removed, hit } => {
            let b = Rect::new(r.x + 12.0 * s, r.y + 12.0 * s, (r.w - 24.0 * s).max(0.0), r.h - 12.0 * s);
            let h = Hit::GitAction(*hit);
            framed(out, b, 11.0 * s, if ui.hover == h { HOVER } else { SURFACE_1 }, BORDER, hair);
            ui.hits.push((b, h));
            let cy = b.y + b.h / 2.0;
            widgets::status_box(ui, out, b.x + 12.0 * s, cy, *status);
            let right = b.x + b.w - 12.0 * s;
            let kw = widgets::keycap_width(ui, "n");
            widgets::keycap(ui, out, right - kw, cy, "n", DIM_RAISED);
            let nw = ui.width("next file", Font::Ui, 12.0 * s);
            text(out, right - kw - 8.0 * s - nw, cy, "next file", (Font::Ui, 12.0 * s, DIM), None);
            let x = b.x + 38.0 * s;
            let end = right - kw - 16.0 * s - nw;
            let cw = widgets::counts(*added, *removed).iter().map(|(t, _)| ui.width(t, Font::Mono, 12.0 * s) + 6.0 * s).sum::<f32>();
            let tw = text_cut(ui, out, x, cy, path, (Font::Mono, 12.5 * s, TEXT_2), (end - x - cw - 10.0 * s).max(0.0));
            if x + tw + 10.0 * s + cw <= end {
                widgets::draw_counts(ui, out, x + tw + 10.0 * s + cw, cy, *added, *removed);
            }
        }
        Row::End(t) => {
            text_cut(ui, out, r.x + 12.0 * s, cy, t, (Font::Ui, 12.5 * s, DIM), r.w - 24.0 * s);
        }
    }
    None
}

/// The card's rect in a row `r` of the diff: its column, less the room
/// around it.
fn card_rect(ui: &Ui, r: Rect, column: Column, split: bool) -> Rect {
    let s = ui.s;
    let c = if split { column_rect(r, column) } else { r };
    let left = if split { 6.0 } else { 12.0 };
    Rect::new(c.x + left * s, r.y + CARD_TOP * s, (c.w - (left + 12.0) * s).max(0.0), (r.h - (CARD_TOP + CARD_BOTTOM) * s).max(0.0))
}

fn card(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, c: &Card, split: bool) {
    let (s, hair) = (ui.s, ui.hair);
    if split && c.column != Column::Full {
        // The other side stays the panel's colour.
        let other = if c.column == Column::Left { Column::Right } else { Column::Left };
        quad(out, column_rect(r, other), 0.0, SURFACE_1);
        quad(out, column_rect(r, c.column), 0.0, SURFACE_1);
    } else {
        quad(out, r, 0.0, SURFACE_1);
    }
    let b = card_rect(ui, r, c.column, split);
    framed(out, b, 11.0 * s, SURFACE_2, if c.selected { SELECTED_BORDER } else { BORDER }, hair);
    let x = b.x + CARD_PAD * s;
    let right = b.x + b.w - CARD_PAD * s;
    for (y, part) in &c.parts {
        let top = b.y + (CARD_PAD + y) * s;
        let h = part.height() * s;
        let cy = top + h / 2.0;
        match part {
            CardLine::Place { text: t, chips } => {
                let mut at = x + text_cut(ui, out, x, cy, t, (Font::Mono, 12.0 * s, TEXT_2), (right - x - 140.0 * s).max(40.0 * s));
                for ch in chips {
                    let w = widgets::chip_width(ui, ch);
                    if at + 8.0 * s + w > right {
                        break;
                    }
                    widgets::chip(ui, out, at + 8.0 * s, cy, ch);
                    at += 8.0 * s + w;
                }
            }
            CardLine::Head { avatar, name, pending, age } => {
                let mut at = x + widgets::avatar(ui, out, x, cy, avatar) + 8.0 * s;
                at += text_cut(ui, out, at, cy, name, (Font::UiBold, 12.5 * s, TEXT), (right - at - 120.0 * s).max(30.0 * s)) + 8.0 * s;
                if *pending {
                    let ch = ChipView { text: "Pending".into(), style: ChipStyle::Word, icon: Some(Icon::Clock), tone: Tone::Amber, ..ChipView::default() };
                    let w = widgets::chip_width(ui, &ch);
                    if at + w < right {
                        widgets::chip(ui, out, at, cy, &ch);
                        at += w + 8.0 * s;
                    }
                }
                if right - at > 20.0 * s {
                    text_cut(ui, out, at, cy, age, (Font::Ui, 12.0 * s, DIM_RAISED), right - at);
                }
            }
            CardLine::Text(sps) => super::pr::text_line(ui, out, x + CARD_TEXT_X * s, cy, right, sps, (13.0, false)),
            CardLine::Rich(line) => {
                let lx = x + CARD_TEXT_X * s;
                super::rich::draw_line(ui, out, Rect::new(lx, top, (right - lx).max(0.0), h), line, None);
            }
            CardLine::Actions { reply, resolve, fold } => {
                let mut end = right;
                for a in [resolve, fold].into_iter().flatten() {
                    let w = widgets::button_width(ui, &a.button, ButtonSize::Regular);
                    if end - w < x {
                        break;
                    }
                    action(ui, out, end - w, cy, a, ButtonSize::Regular);
                    end -= w + 8.0 * s;
                }
                if let Some(h) = reply {
                    let f = Rect::new(x, cy - 15.0 * s, (end - x).max(0.0), 30.0 * s);
                    let hit = Hit::GitAction(*h);
                    framed(out, f, 8.0 * s, WINDOW, if ui.hover == hit { SELECTED_BORDER } else { BORDER }, hair);
                    text_cut(ui, out, f.x + 10.0 * s, cy, "Reply…", (Font::Ui, 12.5 * s, DIM_RAISED), f.w - 20.0 * s);
                    ui.hits.push((f, hit));
                }
            }
            CardLine::Field(f) => {
                let fr = Rect::new(x, top, (right - x).max(0.0), h);
                super::cards::block(ui, out, fr, &super::BlockView { height: part.height(), card: None, kind: super::Block::Field(f.clone()) });
            }
        }
    }
}

fn composer(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, c: &Composer, split: bool) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, r, 0.0, SURFACE_1);
    let b = card_rect(ui, r, c.column, split);
    framed(out, b, 11.0 * s, SURFACE_2, SELECTED_BORDER, hair);
    let x = b.x + CARD_PAD * s;
    let w = (b.w - 2.0 * CARD_PAD * s).max(0.0);
    text_cut(ui, out, x, b.y + (CARD_PAD + 9.0) * s, &c.title, (Font::UiBold, 13.0 * s, TEXT), w);
    let height = super::cards::FieldView::height(c.field.rows);
    let fr = Rect::new(x, b.y + (CARD_PAD + 22.0) * s, w, height * s);
    super::cards::block(ui, out, fr, &super::BlockView { height, card: None, kind: super::Block::Field(c.field.clone()) });
}

fn bar(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, b: &BarView) {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y, r.w, hair), 0.0, BORDER);
    let cy = r.y + r.h / 2.0;
    let mut x = r.x + PAD * s;
    let mut right = r.x + r.w - PAD * s;
    for a in b.buttons.iter().rev() {
        let w = widgets::button_width(ui, &a.button, ButtonSize::Regular);
        if right - w < x + 160.0 * s {
            break;
        }
        action(ui, out, right - w, cy, a, ButtonSize::Regular);
        right -= w + 8.0 * s;
    }
    if b.pending {
        let ch = ChipView { text: "Pending review".into(), style: ChipStyle::Word, icon: Some(Icon::Clock), tone: Tone::Amber, ..ChipView::default() };
        let w = widgets::chip_width(ui, &ch);
        if x + w < right {
            widgets::chip(ui, out, x, cy, &ch);
            x += w + 10.0 * s;
        }
    }
    if right - x > 20.0 * s {
        text_cut(ui, out, x, cy, &b.text, (Font::Ui, 12.5 * s, DIM_RAISED), right - x - 10.0 * s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_narrows_and_the_parts_stack() {
        let g = geometry(1440.0 - 56.0, 700.0, 1440.0, false, true);
        assert!(g.tree.w > 340.0 && g.tree.w <= TREE_MAX, "{}", g.tree.w);
        assert_eq!(g.diff.x, g.tree.w + PAD);
        assert!(g.diff.w >= super::super::split::SPLIT_MIN, "room for split: {}", g.diff.w);
        assert_eq!(g.bar.unwrap().y + BAR_H, 700.0);
        assert!(g.diff.y + g.diff.h <= g.bar.unwrap().y);
        assert_eq!(g.diff_rows.y, g.diff.y + FILE_HEAD_H);
        let narrow = geometry(1100.0 - 56.0, 700.0, 1100.0, true, false);
        assert!((narrow.tree.w - (1100.0 - 56.0) * TREE_SHARE).abs() < 0.01, "{}", narrow.tree.w);
        assert_eq!(geometry(600.0, 700.0, 600.0, false, false).tree.w, 220.0f32.min(600.0 * 0.4), "never under 220 but for a narrow body");
        assert!(narrow.bar.is_none());
        let b = narrow.banner.unwrap();
        assert!(b.y > narrow.head.y + HEAD_H && narrow.tree.y >= b.y + b.h);
        assert!(narrow.diff.w < super::super::split::SPLIT_MIN, "at 1100 the diff shows unified");
    }
}
