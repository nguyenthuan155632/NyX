//! The diff view shared by the Git panel's screens (a working-tree file,
//! a commit, later a pull request): a box per file with its header, notes
//! (binary, renamed, mode, cut), hunk headers in blue on `#1d2433`, and
//! lines with old and new numbers, a `+` / `−` sign, the added and removed
//! fills and their changed words.
//!
//! Lines wrap at the box's width and are never cut. Nothing can be
//! clipped, so the layout is by rows of the screen: every wrapped piece
//! of a line is a row of its own, and only rows whole in the view are
//! drawn. `layout` does that once per diff and width (screens keep it,
//! see `gitpanel::diffpane`); `DiffLayout::view` picks the rows in view.
//!
//! Some lines can be marked (what a finding of a local review is about):
//! which, comes from outside, as a place in this very diff.
//!
//! This is the unified view of whole diffs, and with `layout_split` the one
//! of both sides, whose rows are those of `split`. A pull request's review
//! lays one file out unified or split, with its threads, there.

use std::ops::Range;

use nyx_git::{Diff, DiffLine, FileDiff, FileStatus, LineKind};
use nyx_review::{DiffPlace, Side};
use unicode_width::UnicodeWidthChar;

use super::review::{Column, Half, column_rect};
use super::split::{self, Mode, Piece};
use super::widgets::{self, AMBER, BLUE, BORDER, DANGER, DIM_RAISED, MINT, SURFACE_2, TEXT, WINDOW, quad, text};
use super::{CardPart, Span, Status, Tone};
use crate::scene::{Font, Prim, Rect, Rgba, rgb};
use crate::ui::Ui;

/// Diff text: 12.5pt mono on 20pt lines.
pub const SIZE: f32 = 12.5;
pub const LINE_H: f32 = 20.0;
pub const HUNK_H: f32 = 24.0;
pub const NOTE_H: f32 = 24.0;
pub const FILE_H: f32 = 34.0;
/// Between two files' boxes.
pub const GAP_H: f32 = 12.0;
/// Each line number's column, the space after the new one, the sign's.
pub const NUMBER_W: f32 = 40.0;
pub const NUMBER_PAD: f32 = 8.0;
pub const SIGN_W: f32 = 14.0;
/// Room right of the text.
pub const TEXT_PAD: f32 = 8.0;
/// Columns a tab goes to the next multiple of.
pub const TAB: usize = 4;

pub const ADDED: Rgba = rgb(0x1D3A2F, 1.0);
pub const ADDED_WORD: Rgba = rgb(0x28573F, 1.0);
pub const REMOVED: Rgba = rgb(0x3D2429, 1.0);
pub const REMOVED_WORD: Rgba = rgb(0x5E2F37, 1.0);
pub const HUNK: Rgba = rgb(0x1D2433, 1.0);
/// Over the lines a finding is about, with a bar at their left: thin enough
/// that what is added or removed still shows under it.
pub const MARKED: Rgba = rgb(0xF0C674, 0.12);
const MARK_BAR: f32 = 3.0;

/// Where a line's text starts in its box, from the box's left edge.
pub fn text_x() -> f32 {
    1.0 + 2.0 * NUMBER_W + NUMBER_PAD + SIGN_W
}

/// Columns of diff text in a box `width` points wide, for a mono font
/// whose characters are `mono` times its size wide.
pub fn columns(width: f32, mono: f32) -> usize {
    let room = width - text_x() - TEXT_PAD - 1.0;
    ((room / (mono.max(0.1) * SIZE)).floor().max(0.0) as usize).max(8)
}

/// Columns `c` takes at column `col`: a tab to the next stop, a wide
/// character two, a control or combining one none.
fn width_at(c: char, col: usize) -> usize {
    if c == '\t' { TAB - col % TAB } else { c.width().unwrap_or(0) }
}

/// A line may break after `c`: after a space, or after punctuation that
/// ends a part of code or prose.
fn breaks_after(c: char) -> bool {
    c.is_whitespace() || matches!(c, ',' | ';' | ':' | '.' | ')' | ']' | '}' | '>' | '(' | '[' | '{' | '/' | '-' | '|' | '&' | '=')
}

/// `text` in pieces of at most `cols` columns: their byte ranges, and the
/// column each starts at (tabs are counted from the line's start). A
/// piece ends after the last space or punctuation that fits; only a word
/// longer than a line is cut where the line ends. An empty line is one
/// empty piece; a character wider than a line has one of its own.
pub fn wrap(text: &str, cols: usize) -> Vec<(Range<usize>, usize)> {
    let cols = cols.max(1);
    let mut out = Vec::new();
    let (mut start, mut start_col, mut col, mut used) = (0, 0, 0, 0);
    // The last place in the current piece a break may go: its byte and column.
    let mut brk: Option<(usize, usize)> = None;
    for (i, c) in text.char_indices() {
        let w = width_at(c, col);
        if used + w > cols && i > start {
            let (at, at_col) = brk.filter(|&(b, _)| b > start).unwrap_or((i, col));
            out.push((start..at, start_col));
            start = at;
            start_col = at_col;
            used = col - at_col;
            brk = None;
        }
        col += w;
        used += w;
        if breaks_after(c) {
            brk = Some((i + c.len_utf8(), col));
        }
    }
    out.push((start..text.len(), start_col));
    out
}

/// The text of `range` of `line` as drawn (tabs as spaces), and the
/// columns, from the piece's start, of `marks` (byte ranges of `line`)
/// inside it.
pub fn piece(line: &str, range: Range<usize>, start_col: usize, marks: &[Range<usize>]) -> (String, Vec<(usize, usize)>) {
    let mut shown = String::with_capacity(range.len());
    let mut col = start_col;
    // Columns at each char boundary of the piece, for the marks.
    let mut at: Vec<(usize, usize)> = Vec::with_capacity(range.len() + 1);
    for (i, c) in line[range.clone()].char_indices() {
        at.push((range.start + i, col - start_col));
        let w = width_at(c, col);
        if c == '\t' {
            shown.extend(std::iter::repeat_n(' ', w));
        } else if !c.is_control() {
            shown.push(c);
        }
        col += w;
    }
    at.push((range.end, col - start_col));
    let col_of = |b: usize| at.iter().find(|(i, _)| *i >= b).map_or(col - start_col, |&(_, c)| c);
    let cols = marks
        .iter()
        .filter_map(|m| {
            let (a, b) = (m.start.max(range.start), m.end.min(range.end));
            (a < b).then(|| (col_of(a), col_of(b)))
        })
        .filter(|(a, b)| a < b)
        .collect();
    (shown, cols)
}

/// A note under a file's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Renamed { from: String, similarity: Option<u8>, copied: bool },
    Mode { old: u32, new: u32 },
    Binary,
    /// No line differs (a pure rename, an empty new file).
    NoText,
    Submodule,
    /// The file's diff is longer than what is kept: it stops here.
    Cut,
}

impl Note {
    pub fn text(&self) -> String {
        match self {
            Note::Renamed { from, similarity, copied } => {
                let verb = if *copied { "Copied" } else { "Renamed" };
                match similarity {
                    Some(p) => format!("{verb} from {from} · {p}% similar"),
                    None => format!("{verb} from {from}"),
                }
            }
            Note::Mode { old, new } => match (old & 0o111 != 0, new & 0o111 != 0) {
                (false, true) => format!("Now executable ({old:o} → {new:o})"),
                (true, false) => format!("No longer executable ({old:o} → {new:o})"),
                _ => format!("Mode {old:o} → {new:o}"),
            },
            Note::Binary => "Binary file: its changes are not shown".into(),
            Note::NoText => "No line changed".into(),
            Note::Submodule => "A nested repository: its own changes are not shown".into(),
            Note::Cut => "The diff is cut here: it is longer than the panel shows".into(),
        }
    }
}

/// One row of the layout.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    File,
    Note(Note),
    Hunk(usize),
    /// A piece of line `line` of hunk `hunk`: its byte range, the column it
    /// starts at, and whether it is the line's first (numbers and sign).
    Line { hunk: usize, line: usize, range: Range<usize>, col: usize, first: bool },
    /// Both sides of a split diff: a piece of a line on each, or nothing.
    Pair { hunk: usize, left: Option<Piece>, right: Option<Piece> },
    /// "No newline at end of file", after the line it is about.
    NoNewline,
    /// The same in a split diff, on the sides it is about.
    NoNewlineOn { left: bool, right: bool },
    /// Between two files.
    Gap,
}

impl Part {
    pub fn height(&self) -> f32 {
        match self {
            Part::File => FILE_H,
            Part::Note(_) => NOTE_H,
            Part::Hunk(_) => HUNK_H,
            Part::Line { .. } | Part::Pair { .. } | Part::NoNewline | Part::NoNewlineOn { .. } => LINE_H,
            Part::Gap => GAP_H,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Index of the file in the diff.
    pub file: usize,
    pub part: Part,
}

/// The rows of a diff at a number of columns, with where each starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffLayout {
    pub cols: usize,
    pub rows: Vec<Row>,
    /// Top of each row, in points from the diff's top.
    pub tops: Vec<f32>,
    pub total: f32,
}

/// What a file's diff says besides its lines: a rename, a mode change,
/// binary, a nested repository, nothing changed.
pub fn notes(f: &FileDiff) -> Vec<Note> {
    let mut v = Vec::new();
    if matches!(f.status, FileStatus::Renamed | FileStatus::Copied)
        && let Some(old) = &f.old_path
    {
        v.push(Note::Renamed { from: old.to_string_lossy().into_owned(), similarity: f.similarity, copied: f.status == FileStatus::Copied });
    }
    if let (Some(old), Some(new)) = (f.old_mode, f.new_mode)
        && old != new
        && f.status != FileStatus::Added
        && f.status != FileStatus::Deleted
    {
        v.push(Note::Mode { old, new });
    }
    if f.new_mode == Some(0o160000) || f.old_mode == Some(0o160000) {
        v.push(Note::Submodule);
    } else if f.binary {
        v.push(Note::Binary);
    } else if f.hunks.is_empty() && !f.truncated && !matches!(f.status, FileStatus::Renamed | FileStatus::Copied) && !f.mode_changed() {
        v.push(Note::NoText);
    }
    v
}

/// Lay `diff` out at `cols` columns of text.
pub fn layout(diff: &Diff, cols: usize) -> DiffLayout {
    lay(diff, cols, |file, f, rows| {
        for (hi, h) in f.hunks.iter().enumerate() {
            rows.push(Row { file, part: Part::Hunk(hi) });
            for (li, l) in h.lines.iter().enumerate() {
                for (k, (range, col)) in wrap(&l.text, cols).into_iter().enumerate() {
                    rows.push(Row { file, part: Part::Line { hunk: hi, line: li, range, col, first: k == 0 } });
                }
                if l.no_newline {
                    rows.push(Row { file, part: Part::NoNewline });
                }
            }
        }
    })
}

/// Lay `diff` out with the old lines on the left and the new ones on the
/// right, at `cols` columns of text on each side.
pub fn layout_split(diff: &Diff, cols: usize) -> DiffLayout {
    lay(diff, cols, |file, f, rows| {
        for part in split::layout(f, Mode::Split, cols).rows {
            let part = match part {
                split::Part::Hunk(hunk) => Part::Hunk(hunk),
                split::Part::Pair { hunk, left, right } => Part::Pair { hunk, left, right },
                split::Part::NoNewline { left, right } => Part::NoNewlineOn { left, right },
                // A file's notes are the same in both, and there is no line
                // of its own in a split diff.
                split::Part::Note(_) | split::Part::Line { .. } => continue,
            };
            rows.push(Row { file, part });
        }
    })
}

/// The files of `diff` one under the other, each with the rows of its hunks
/// as `hunks` lays them out.
fn lay(diff: &Diff, cols: usize, hunks: impl Fn(usize, &FileDiff, &mut Vec<Row>)) -> DiffLayout {
    let mut rows = Vec::new();
    for (fi, f) in diff.files.iter().enumerate() {
        if fi > 0 {
            rows.push(Row { file: fi, part: Part::Gap });
        }
        rows.push(Row { file: fi, part: Part::File });
        for n in notes(f) {
            rows.push(Row { file: fi, part: Part::Note(n) });
        }
        hunks(fi, f, &mut rows);
        if f.truncated {
            rows.push(Row { file: fi, part: Part::Note(Note::Cut) });
        }
    }
    let mut tops = Vec::with_capacity(rows.len());
    let mut y = 0.0;
    for r in &rows {
        tops.push(y);
        y += r.part.height();
    }
    DiffLayout { cols, rows, tops, total: y }
}

impl DiffLayout {
    /// How far the diff scrolls in a view `room` points tall.
    pub fn most(&self, room: f32) -> f32 {
        (self.total - room).max(0.0)
    }

    /// `top` kept inside the diff.
    pub fn clamp(&self, top: f32, room: f32) -> f32 {
        top.clamp(0.0, self.most(room))
    }

    /// The rows whole inside a view of `room` points from `top`.
    pub fn visible(&self, top: f32, room: f32) -> Range<usize> {
        let first = self.tops.partition_point(|&t| t < top - 0.5);
        let mut end = first;
        while end < self.rows.len() && self.tops[end] + self.rows[end].part.height() <= top + room + 0.5 {
            end += 1;
        }
        first..end
    }

    /// The part of its file's box row `i` is: a file's box runs from its
    /// header to the row before the next gap.
    fn card(&self, i: usize) -> CardPart {
        let top = self.rows[i].part == Part::File;
        let bottom = self.rows.get(i + 1).is_none_or(|r| r.part == Part::Gap);
        match (top, bottom) {
            (true, true) => CardPart::Whole,
            (true, false) => CardPart::Top,
            (false, true) => CardPart::Bottom,
            (false, false) => CardPart::Middle,
        }
    }

    /// The part of row `i` that is of a line of `place`: the side it is on
    /// in a split diff, or all of the row.
    fn marked(&self, i: usize, diff: &Diff, place: &DiffPlace) -> Option<Column> {
        let row = &self.rows[i];
        let (hunk, line, column) = match (&row.part, place.side) {
            (Part::Line { hunk, line, .. }, _) => (*hunk, *line, Column::Full),
            (Part::Pair { hunk, left, .. }, Side::Old) => (*hunk, left.as_ref()?.line, Column::Left),
            (Part::Pair { hunk, right, .. }, Side::New) => (*hunk, right.as_ref()?.line, Column::Right),
            _ => return None,
        };
        let of = (row.file, hunk) == (place.file, place.hunk) && place.lines.contains(&line);
        let l = of.then(|| diff.files.get(row.file)?.hunks.get(hunk)?.lines.get(line)).flatten()?;
        place.has(l).then_some(column)
    }

    /// From the top of the first line of `place` to the end of its last, in
    /// points from the diff's top.
    pub fn span(&self, diff: &Diff, place: &DiffPlace) -> Option<(f32, f32)> {
        let mut rows = (0..self.rows.len()).filter(|&i| self.marked(i, diff, place).is_some());
        let first = rows.next()?;
        let last = rows.next_back().unwrap_or(first);
        Some((self.tops[first], self.tops[last] + self.rows[last].part.height()))
    }

    /// What to draw of `diff` (the one laid out) in a view of `room`
    /// points scrolled to `top`, the lines of `mark` marked.
    pub fn view(&self, diff: &Diff, top: f32, room: f32, mark: Option<&DiffPlace>) -> DiffView {
        let top = self.clamp(top, room);
        let mut rows = Vec::new();
        for i in self.visible(top, room) {
            let row = &self.rows[i];
            let Some(f) = diff.files.get(row.file) else {
                continue;
            };
            let kind = match &row.part {
                Part::Gap => continue,
                Part::File => file_row(f),
                Part::Note(n) => DiffRowKind::Note(n.text()),
                Part::NoNewline => DiffRowKind::NoNewline,
                Part::NoNewlineOn { left, right } => DiffRowKind::NoNewlineOn { left: *left, right: *right },
                Part::Hunk(h) => DiffRowKind::Hunk(f.hunks.get(*h).map(|h| h.header.clone()).unwrap_or_default()),
                Part::Line { hunk, line, range, col, first } => {
                    let Some(l) = f.hunks.get(*hunk).and_then(|h| h.lines.get(*line)) else {
                        continue;
                    };
                    let (text, marks) = piece(&l.text, range.clone(), *col, &l.changes);
                    let (old, new) = if *first { (l.old_line, l.new_line) } else { (None, None) };
                    DiffRowKind::Line { kind: Kind::of(l.kind), old, new, first: *first, text, marks }
                }
                Part::Pair { hunk, left, right } => {
                    let half = |p: &Option<Piece>, number: fn(&DiffLine) -> Option<u32>| {
                        let p = p.as_ref()?;
                        let l = f.hunks.get(*hunk)?.lines.get(p.line)?;
                        let (text, marks) = piece(&l.text, p.range.clone(), p.col, &l.changes);
                        Some(Half { kind: Kind::of(l.kind), number: number(l).filter(|_| p.first), first: p.first, text, marks })
                    };
                    DiffRowKind::Pair { left: half(left, |l| l.old_line), right: half(right, |l| l.new_line) }
                }
            };
            let marked = mark.and_then(|m| self.marked(i, diff, m));
            rows.push(DiffRowView { y: self.tops[i] - top, h: row.part.height(), card: self.card(i), marked, kind });
        }
        DiffView { rows, top, total: self.total, buttons: Vec::new() }
    }
}

fn file_row(f: &FileDiff) -> DiffRowKind {
    let path = f.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "(no file name)".into());
    let (dir, name) = match path.rfind('/') {
        Some(i) => (path[..=i].to_string(), path[i + 1..].to_string()),
        None => (String::new(), path),
    };
    let mut spans = Vec::new();
    if !dir.is_empty() {
        spans.push(Span::mono(&dir).tone(Tone::Dim));
    }
    spans.push(Span::mono(&name));
    DiffRowKind::File { status: Status::of(f.status), path: spans, added: f.added, removed: f.removed }
}

/// Context, added or removed, as drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Context,
    Added,
    Removed,
}

impl Kind {
    pub fn of(kind: LineKind) -> Kind {
        match kind {
            LineKind::Context => Kind::Context,
            LineKind::Added => Kind::Added,
            LineKind::Removed => Kind::Removed,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DiffRowKind {
    File { status: Status, path: Vec<Span>, added: u32, removed: u32 },
    Note(String),
    Hunk(String),
    /// A piece of a line: numbers and sign on its first, the text as
    /// drawn, and the changed words' columns in it.
    Line { kind: Kind, old: Option<u32>, new: Option<u32>, first: bool, text: String, marks: Vec<(usize, usize)> },
    /// Both sides of a split diff; one that has no line is blank.
    Pair { left: Option<Half>, right: Option<Half> },
    NoNewline,
    NoNewlineOn { left: bool, right: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffRowView {
    /// Top, in points from the view's top.
    pub y: f32,
    pub h: f32,
    /// The part of its file's box.
    pub card: CardPart,
    /// What of it is of the lines pointed at (a finding's).
    pub marked: Option<Column>,
    pub kind: DiffRowKind,
}

/// The rows of a diff in view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiffView {
    pub rows: Vec<DiffRowView>,
    /// Scrolled this far, and the whole height, in points.
    pub top: f32,
    pub total: f32,
    /// Buttons on the first file's header (a working-tree file's Stage or
    /// Unstage, and Discard…): the screen's actions.
    pub buttons: Vec<super::RowButton>,
}

/// Draw `v` in `area`.
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, area: Rect, v: &DiffView) {
    let (s, hair) = (ui.s, ui.hair);
    let size = SIZE * s;
    // Mono advance at the diff's size: what the layout counted columns in.
    let adv = ui.width("0000000000", Font::Mono, size) / 10.0;
    let mut buttons = v.buttons.as_slice();
    for row in &v.rows {
        let r = Rect::new(area.x, area.y + row.y * s, area.w, row.h * s);
        if r.y < area.y - 0.5 || r.y + r.h > area.y + area.h + 0.5 {
            continue;
        }
        let fill = match &row.kind {
            DiffRowKind::File { .. } => SURFACE_2,
            _ => WINDOW,
        };
        widgets::card_part(ui, out, r, row.card, 8.0 * s, fill);
        let inner = Rect::new(r.x + hair, r.y, (r.w - 2.0 * hair).max(0.0), r.h);
        let cy = r.y + r.h / 2.0;
        let tx = r.x + text_x() * s;
        match &row.kind {
            DiffRowKind::File { status, path, added, removed } => {
                quad(out, Rect::new(inner.x, r.y + r.h - hair, inner.w, hair), 0.0, BORDER);
                widgets::status_box(ui, out, r.x + 10.0 * s, cy, *status);
                let right = r.x + r.w - 12.0 * s;
                let cw = widgets::draw_counts(ui, out, right, cy, *added, *removed);
                let mut x = r.x + 38.0 * s;
                let mut end = right - cw - 12.0 * s;
                for b in std::mem::take(&mut buttons).iter().rev() {
                    let bw = widgets::button_width(ui, &b.button, widgets::ButtonSize::Toolbar);
                    if end - bw - 10.0 * s > x + 80.0 * s {
                        let hit = crate::ui::Hit::GitAction(b.action);
                        let on = ui.hover == hit;
                        let br = widgets::button(ui, out, end - bw, cy, &b.button, widgets::ButtonSize::Toolbar, on);
                        ui.hits.push((br, hit));
                        end -= bw + 10.0 * s;
                    }
                }
                // The folder is cut before the name.
                let name_w = path.last().map_or(0.0, |sp| ui.width(&sp.text, Font::Mono, size)).min((end - x).max(0.0));
                for (i, sp) in path.iter().enumerate() {
                    let last = i + 1 == path.len();
                    let room = end - x - if last { 0.0 } else { name_w };
                    if room <= 4.0 * s {
                        continue;
                    }
                    let c = if sp.tone == Tone::Dim { DIM_RAISED } else { TEXT };
                    x += widgets::text_cut(ui, out, x, cy, &sp.text, (Font::Mono, size, c), room);
                }
            }
            DiffRowKind::Note(t) => {
                widgets::text_cut(ui, out, r.x + 12.0 * s, cy, t, (Font::Ui, 12.0 * s, DIM_RAISED), r.w - 24.0 * s);
            }
            DiffRowKind::NoNewline => {
                text(out, tx, cy, "No newline at end of file", (Font::Ui, 11.5 * s, DIM_RAISED), Some((r.x + r.w - tx).max(0.0)));
            }
            DiffRowKind::Hunk(h) => {
                let hy = if row.card.top() { r.y + hair } else { r.y };
                quad(out, Rect::new(inner.x, hy, inner.w, r.y + r.h - hy), 0.0, HUNK);
                quad(out, Rect::new(inner.x, r.y + r.h - hair, inner.w, hair), 0.0, BORDER);
                widgets::text_cut(ui, out, r.x + 12.0 * s, cy, h, (Font::Mono, 12.0 * s, BLUE), r.w - 24.0 * s);
            }
            DiffRowKind::Line { kind, old, new, first, text: t, marks } => {
                let (bg, word, sign, sc) = match kind {
                    Kind::Added => (Some(ADDED), ADDED_WORD, "+", MINT),
                    Kind::Removed => (Some(REMOVED), REMOVED_WORD, "−", DANGER),
                    Kind::Context => (None, WINDOW, " ", DIM_RAISED),
                };
                let bottom = if row.card.bottom() { hair } else { 0.0 };
                if let Some(bg) = bg {
                    quad(out, Rect::new(inner.x, r.y, inner.w, r.h - bottom), 0.0, bg);
                }
                for &(a, b) in marks {
                    let x0 = tx + a as f32 * adv;
                    let w = ((b - a) as f32 * adv).min((r.x + r.w - x0).max(0.0));
                    quad(out, Rect::new(x0, r.y + 1.0 * s, w, r.h - 2.0 * s), 2.0 * s, word);
                }
                mark(out, Rect { h: r.h - bottom, ..inner }, row.marked, s);
                if *first {
                    let num = |ui: &mut Ui, out: &mut Vec<Prim>, n: Option<u32>, right: f32| {
                        if let Some(n) = n {
                            let t = n.to_string();
                            let w = ui.width(&t, Font::Mono, size);
                            text(out, right - w, cy, t, (Font::Mono, size, DIM_RAISED), None);
                        }
                    };
                    num(ui, out, *old, r.x + (1.0 + NUMBER_W) * s);
                    num(ui, out, *new, r.x + (1.0 + 2.0 * NUMBER_W) * s);
                    text(out, r.x + (1.0 + 2.0 * NUMBER_W + NUMBER_PAD) * s, cy, sign, (Font::Mono, size, sc), None);
                }
                if !t.is_empty() {
                    text(out, tx, cy, t.clone(), (Font::Mono, size, TEXT), None);
                }
            }
            DiffRowKind::Pair { left, right } => {
                let bottom = if row.card.bottom() { hair } else { 0.0 };
                let r = Rect { h: r.h - bottom, ..inner };
                super::review::pair(ui, out, r, left.as_ref(), right.as_ref(), |out| mark(out, r, row.marked, s));
            }
            DiffRowKind::NoNewlineOn { left, right } => super::review::no_newline(ui, out, inner, (*left, *right)),
        }
    }
}

/// Mark the part of row `r` that is pointed at, over what is behind its text.
fn mark(out: &mut Vec<Prim>, r: Rect, marked: Option<Column>, s: f32) {
    if let Some(column) = marked {
        let r = column_rect(r, column);
        quad(out, r, 0.0, MARKED);
        quad(out, Rect { w: MARK_BAR * s, ..r }, 0.0, AMBER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_git::{DiffLimits, parse_diff};

    fn parse(t: &str) -> Diff {
        parse_diff(t.as_bytes(), DiffLimits::default())
    }

    #[test]
    fn wrapping_counts_columns() {
        assert_eq!(wrap("", 10), [(0..0, 0)]);
        assert_eq!(wrap("abcdef", 3), [(0..3, 0), (3..6, 3)]);
        assert_eq!(wrap("abcdefg", 3), [(0..3, 0), (3..6, 3), (6..7, 6)]);
        // A tab goes to the next stop of 4: "a\tb" is 5 columns.
        assert_eq!(wrap("a\tb", 4), [(0..2, 0), (2..3, 4)]);
        // Wide characters take two columns and are never split.
        assert_eq!(wrap("漢字かな", 5), [(0..6, 0), (6..12, 4)]);
        // Never an empty piece, even when one character is wider than a line.
        assert_eq!(wrap("漢", 1), [(0..3, 0)]);
        // Every byte is in exactly one piece.
        let t = "fn main() {\tlet x = \"é漢\"; }";
        for cols in 1..30 {
            let pieces = wrap(t, cols);
            assert_eq!(pieces.first().unwrap().0.start, 0);
            assert_eq!(pieces.last().unwrap().0.end, t.len());
            assert!(pieces.windows(2).all(|w| w[0].0.end == w[1].0.start), "{cols}");
        }
    }

    #[test]
    fn pieces_expand_tabs_and_place_marks() {
        let line = "\tlet base = x;";
        let (shown, marks) = piece(line, 0..line.len(), 0, &[1..4, 11..13]);
        assert_eq!(shown, "    let base = x;");
        assert_eq!(marks, [(4, 7), (14, 16)]);
        // In the second piece, columns count from its start.
        let pieces = wrap(line, 8);
        let (r, col) = pieces[1].clone();
        let (shown, marks) = piece(line, r, col, &[1..4, 11..13]);
        assert_eq!(shown, "base = ", "it breaks after the space");
        assert_eq!(marks, [(6, 7)], "only what falls in the piece");
    }

    #[test]
    fn wrapping_breaks_between_words() {
        let shown = |t: &str, cols: usize| wrap(t, cols).into_iter().map(|(r, _)| t[r].to_string()).collect::<Vec<_>>();
        assert_eq!(shown("the side panel opens", 14), ["the side ", "panel opens"]);
        assert_eq!(shown("call(first, second)", 12), ["call(first, ", "second)"]);
        assert_eq!(shown("a/long/path/to/file.rs", 10), ["a/long/", "path/to/", "file.rs"]);
        // A word longer than a line is cut where the line ends.
        assert_eq!(shown("x supercalifragilistic", 8), ["x ", "supercal", "ifragili", "stic"]);
        // The columns of a piece start where the break was.
        assert_eq!(wrap("ab cd", 4), [(0..3, 0), (3..5, 3)]);
    }

    const TWO: &str = "diff --git a/a.rs b/a.rs
index 1..2 100644
--- a/a.rs
+++ b/a.rs
@@ -1,2 +1,2 @@
-old line that is quite long indeed
+new line that is quite long indeed
 same
diff --git a/i.png b/i.png
index 1..2 100644
Binary files a/i.png and b/i.png differ
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
";

    #[test]
    fn layout_rows_and_heights() {
        let d = parse(TWO);
        let l = layout(&d, 200);
        let parts: Vec<&Part> = l.rows.iter().map(|r| &r.part).collect();
        assert!(matches!(parts[0], Part::File));
        assert!(matches!(parts[1], Part::Hunk(0)));
        assert!(matches!(parts[2], Part::Line { first: true, .. }));
        assert_eq!(parts.iter().filter(|p| matches!(p, Part::Gap)).count(), 2);
        assert!(parts.contains(&&Part::Note(Note::Binary)));
        assert!(parts.contains(&&Part::Note(Note::Mode { old: 0o100644, new: 0o100755 })));
        assert_eq!(l.total, FILE_H * 3.0 + HUNK_H + 3.0 * LINE_H + 2.0 * NOTE_H + 2.0 * GAP_H);
        assert_eq!(l.tops[1], FILE_H);
        // Narrower, the long lines take two rows each; the short one one.
        let narrow = layout(&d, 20);
        assert_eq!(narrow.total - l.total, 2.0 * LINE_H);
        let second = narrow.rows.iter().filter(|r| matches!(r.part, Part::Line { first: false, .. })).count();
        assert_eq!(second, 2);
    }

    /// Only rows whole in the view are drawn; the scroll stays in the diff.
    #[test]
    fn visible_rows_and_clamping() {
        let d = parse(TWO);
        let l = layout(&d, 200);
        let all = l.visible(0.0, 10_000.0);
        assert_eq!(all, 0..l.rows.len());
        // 60 points from the top: the file header (34) and the hunk (24)
        // fit, the first line (20) would end at 78.
        assert_eq!(l.visible(0.0, 60.0), 0..2);
        // Scrolled 10 points, the header is cut: it is left out, and the
        // first line (58 to 78) still does not fit.
        assert_eq!(l.visible(10.0, 60.0), 1..2);
        assert_eq!(l.visible(10.0, 70.0), 1..3);
        assert_eq!(l.clamp(-5.0, 60.0), 0.0);
        assert_eq!(l.clamp(1e9, 60.0), l.total - 60.0);
        assert_eq!(l.clamp(30.0, 1e9), 0.0, "a diff shorter than the view does not scroll");
        let v = l.view(&d, 10.0, 70.0, None);
        assert_eq!(v.rows.len(), 2);
        assert_eq!(v.rows[0].y, FILE_H - 10.0);
        assert!(v.rows.iter().all(|r| r.y >= 0.0 && r.y + r.h <= 70.0));
    }

    #[test]
    fn the_view_carries_numbers_signs_and_marks() {
        let d = parse(TWO);
        let l = layout(&d, 200);
        let v = l.view(&d, 0.0, 200.0, None);
        let lines: Vec<&DiffRowKind> = v.rows.iter().map(|r| &r.kind).filter(|k| matches!(k, DiffRowKind::Line { .. })).collect();
        let DiffRowKind::Line { kind, old, new, marks, text, .. } = lines[0] else { unreachable!() };
        assert_eq!((*kind, *old, *new, text.as_str()), (Kind::Removed, Some(1), None, "old line that is quite long indeed"));
        assert_eq!(marks, &[(0, 3)], "the changed word");
        let DiffRowKind::Line { kind, old, new, .. } = lines[2] else { unreachable!() };
        assert_eq!((*kind, *old, *new), (Kind::Context, Some(2), Some(2)));
        assert_eq!(v.rows[0].card, CardPart::Top);
        let DiffRowKind::File { path, added, removed, .. } = &v.rows[0].kind else { unreachable!() };
        assert_eq!((path.last().unwrap().text.as_str(), *added, *removed), ("a.rs", 1, 1));
        // Numbers only on a line's first piece.
        let narrow = layout(&d, 20);
        let v = narrow.view(&d, 0.0, 400.0, None);
        let pieces: Vec<_> = v.rows.iter().filter_map(|r| if let DiffRowKind::Line { first, old, .. } = &r.kind { Some((*first, *old)) } else { None }).collect();
        assert_eq!(&pieces[..2], &[(true, Some(1)), (false, None)]);
    }

    #[test]
    fn notes_say_what_is_not_lines() {
        let d = parse("diff --git a/x b/y\nsimilarity index 100%\nrename from x\nrename to y\n");
        let l = layout(&d, 80);
        assert_eq!(l.rows[1].part, Part::Note(Note::Renamed { from: "x".into(), similarity: Some(100), copied: false }));
        assert_eq!(l.rows.len(), 2, "a pure rename has no 'no line changed' note");
        assert_eq!(Note::Renamed { from: "x".into(), similarity: Some(90), copied: false }.text(), "Renamed from x · 90% similar");
        assert_eq!(Note::Mode { old: 0o100644, new: 0o100755 }.text(), "Now executable (100644 → 100755)");
        let d = parse("diff --git a/n b/n\nindex 1..2 100644\n--- a/n\n+++ b/n\n@@ -1 +1 @@\n-a\n+b\n\\ No newline at end of file\n");
        let l = layout(&d, 80);
        assert_eq!(l.rows.last().unwrap().part, Part::NoNewline);
        let mut cut = parse(TWO);
        cut.files[0].truncated = true;
        let l = layout(&cut, 200);
        assert!(l.rows.iter().any(|r| r.part == Part::Note(Note::Cut)));
    }

    /// Of a marked range only the lines of its side are marked, every piece
    /// of a wrapped one, and its span is where they are.
    #[test]
    fn a_marked_range_is_its_own_lines_only() {
        let d = parse(TWO);
        // The second line of the new side: after the removed one.
        let (place, _) = nyx_review::anchor::find(&d, "a.rs", nyx_review::Side::New, (1, 1)).unwrap();
        for cols in [200, 12] {
            let l = layout(&d, cols);
            let v = l.view(&d, 0.0, 2_000.0, Some(&place));
            let marked: Vec<&DiffRowView> = v.rows.iter().filter(|r| r.marked.is_some()).collect();
            assert!(!marked.is_empty() && marked.iter().all(|r| matches!(r.kind, DiffRowKind::Line { kind: Kind::Added, .. })), "{cols}: {marked:?}");
            let (from, to) = l.span(&d, &place).unwrap();
            assert_eq!((from, to), (marked[0].y, marked.last().unwrap().y + LINE_H), "{cols}");
        }
        let l = layout(&d, 200);
        assert!(l.view(&d, 0.0, 2_000.0, None).rows.iter().all(|r| r.marked.is_none()));
        let elsewhere = DiffPlace { file: 1, ..place };
        assert_eq!(l.span(&d, &elsewhere), None);
    }

    /// 20,000 lines lay out once; picking the rows in view is a search,
    /// not a walk over them.
    #[test]
    fn a_long_diff_lays_out_and_scrolls() {
        let mut t = String::from("diff --git a/big b/big\n--- a/big\n+++ b/big\n@@ -1,20000 +1,20000 @@\n");
        for i in 0..20_000 {
            t.push_str(&format!("+line {i} {}\n", "x".repeat(i % 150)));
        }
        let d = parse(&t);
        let l = layout(&d, 80);
        assert!(l.rows.len() > 20_000);
        let v = l.view(&d, l.total / 2.0, 600.0, None);
        assert!(!v.rows.is_empty() && v.rows.len() <= 30);
        assert_eq!(columns(640.0 - 56.0 - 28.0, 0.6), ((556.0 - text_x() - TEXT_PAD - 1.0) / 7.5) as usize);
    }
}
