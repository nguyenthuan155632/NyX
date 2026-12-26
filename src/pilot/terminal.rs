//! Pointing at the text of a terminal.

use std::time::Instant;

use nyx_vt::{Flags, MarkId, MarkPlace, Point, SelectionRange, Terminal};

use super::target::{self, Excerpt, Source, Target, label};

/// Most rows taken of a selection or a line, around the pointer.
const MAX_ROWS: i32 = 40;
/// The lines around a line that are shared with it when asked: a failure
/// says more below it than above.
const BEFORE: usize = 2;
const AFTER: usize = 4;
/// Said in the place of text the terminal conceals (SGR 8), such as a
/// password that was echoed: it is not shared, and that it is there is.
const CONCEALED: &str = "[hidden]";

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub range: SelectionRange,
    /// A line, not a selection.
    line: bool,
    /// Less than all of it.
    cut: bool,
}

/// Text of a terminal that was picked. The mark follows it (see
/// `nyx_vt::marks`).
#[derive(Clone, PartialEq)]
pub struct Anchor {
    pub pane: u64,
    mark: MarkId,
    /// The text it was put on, without blanks and what was concealed: other
    /// text in its place is not the target.
    seen: String,
}

/// Not the text: that is in no log.
impl std::fmt::Debug for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Anchor(pane {}, {} bytes)", self.pane, self.seen.len())
    }
}

/// Where a target is now: the cells it is on, `Away` when it is scrolled out
/// of view or on the screen that is not in use, and `Gone` when other text is
/// in its place or it is gone from the scrollback.
pub type Look = target::Look<Vec<Span>>;

/// Cells of a row of the view, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub row: usize,
    pub from: usize,
    pub to: usize,
}

/// What would be picked at `at`: the selection when it is in one, else its
/// line with all it was soft-wrapped into. `None` where there is no text.
pub fn find(term: &Terminal, at: Point) -> Option<Found> {
    let found = |range: SelectionRange, line: bool| {
        let (range, cut) = near(range, at, term.cols());
        let text = !term.range_text_shown(&range, "").trim().is_empty();
        text.then_some(Found { range, line, cut })
    };
    let selected = term.selection_range().filter(|r| r.contains(at));
    selected.and_then(|r| found(r, false)).or_else(|| found(term.logical_line(at.line)?, true))
}

/// The part of `range` around `at` that is taken, and whether it is less
/// than all of it.
fn near(range: SelectionRange, at: Point, cols: usize) -> (SelectionRange, bool) {
    let SelectionRange { mut start, mut end, block } = range;
    if end.line - start.line < MAX_ROWS {
        return (range, false);
    }
    let first = (at.line - MAX_ROWS / 2).clamp(start.line, end.line + 1 - MAX_ROWS);
    let last = first + MAX_ROWS - 1;
    if first > start.line {
        start = Point::new(first, if block { start.col } else { 0 });
    }
    if last < end.line {
        end = Point::new(last, if block { end.col } else { cols - 1 });
    }
    (SelectionRange { start, end, block }, true)
}

/// Takes what was found in pane `pane`.
pub fn take(term: &mut Terminal, pane: u64, found: &Found) -> Option<Target> {
    let (excerpt, source) = read(term, pane, &found.range, found.cut)?;
    Some(Target { label: label(&excerpt.text), excerpt, source, line: found.line, alone: None, picked: None })
}

fn read(term: &mut Terminal, pane: u64, range: &SelectionRange, cut: bool) -> Option<(Excerpt, Source)> {
    let mark = term.add_mark(range)?;
    let excerpt = Excerpt::new(tidy(&term.range_text_shown(range, CONCEALED)), cut);
    let seen = words(&term.range_text_shown(range, ""));
    Some((excerpt, Source::Terminal(Anchor { pane, mark, seen })))
}

/// `text` without blank lines around it; one line also without blanks.
/// Lines keep the space they start with, which says how they belong.
fn tidy(text: &str) -> &str {
    let start = text.len() - text.trim_start().len();
    let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let text = text[line..].trim_end();
    if text.contains('\n') { text } else { text.trim() }
}

/// `text` with one blank wherever there are any: how wide they are, and where a
/// line ends, can change with the size of the pane.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `target` is what was found in pane `pane`.
pub fn is_on(term: &Terminal, pane: u64, target: &Target, found: &Found) -> bool {
    let on = |source: &Source| {
        let Source::Terminal(anchor) = source else {
            return false;
        };
        let near = |range: &SelectionRange| spans(term, range, true);
        anchor.pane == pane && place(term, anchor).is_some_and(|r| near(&r) == near(&found.range))
    };
    on(&target.source) || target.alone.as_ref().is_some_and(|(_, source)| on(source))
}

/// The cells the text of `anchor` is on, while it is there.
fn place(term: &Terminal, anchor: &Anchor) -> Option<SelectionRange> {
    match term.mark_place(anchor.mark) {
        MarkPlace::Here(range) if words(&term.range_text_shown(&range, "")) == anchor.seen => Some(range),
        _ => None,
    }
}

/// Where the text of `anchor` is at `now`. A program in the middle of a
/// synchronized update may have taken it away only to write it again: the
/// pane shows its last frame until then.
pub fn look_at(term: &Terminal, anchor: &Anchor, now: Instant) -> Look {
    if term.sync_deadline().is_some_and(|at| at > now) {
        return Look::Changing;
    }
    look(term, anchor)
}

/// Where the text of `anchor` is in what was written so far.
pub fn look(term: &Terminal, anchor: &Anchor) -> Look {
    if term.mark_place(anchor.mark) == MarkPlace::OtherScreen {
        return Look::Away;
    }
    match place(term, anchor) {
        Some(range) => match spans(term, &range, false) {
            spans if spans.is_empty() => Look::Away,
            spans => Look::Shown(spans),
        },
        None => Look::Gone,
    }
}

/// Lets go of a target: its marks go.
pub fn forget(term: &mut Terminal, target: &Target) {
    for source in [Some(&target.source), target.alone.as_ref().map(|(_, source)| source)].into_iter().flatten() {
        if let Source::Terminal(anchor) = source {
            term.remove_mark(anchor.mark);
        }
    }
}

/// Shares the lines around a line too, or the line alone again. Whether it
/// changed: the lines around it cannot be read once it is gone, and what the
/// person changed stays as it is.
pub fn turn_around(term: &mut Terminal, target: &mut Target) -> bool {
    if target.changed() {
        return false;
    }
    let Source::Terminal(anchor) = &target.source else {
        return false;
    };
    if let Some((excerpt, source)) = target.alone.take() {
        term.remove_mark(anchor.mark);
        (target.excerpt, target.source) = (excerpt, source);
        return true;
    }
    let pane = anchor.pane;
    let Some(range) = place(term, anchor).filter(|_| target.line) else {
        return false;
    };
    let Some((excerpt, source)) = read(term, pane, &around(term, range), target.excerpt.cut) else {
        return false;
    };
    target.alone = Some((std::mem::replace(&mut target.excerpt, excerpt), std::mem::replace(&mut target.source, source)));
    true
}

/// `range` with the lines around it, no taller than `MAX_ROWS`.
fn around(term: &Terminal, range: SelectionRange) -> SelectionRange {
    let SelectionRange { mut start, mut end, block } = range;
    let fits = |a: Point, b: Point| b.line - a.line < MAX_ROWS;
    for _ in 0..AFTER {
        match term.logical_line(end.line + 1).filter(|line| fits(start, line.end)) {
            Some(line) => end = line.end,
            None => break,
        }
    }
    for _ in 0..BEFORE {
        match term.logical_line(start.line - 1).filter(|line| fits(line.start, end)) {
            Some(line) => start = line.start,
            None => break,
        }
    }
    SelectionRange { start, end, block }
}

/// The cells of `range` with text on them, row by row: those in view, or
/// `all` (with rows counted from the oldest line).
fn spans(term: &Terminal, range: &SelectionRange, all: bool) -> Vec<Span> {
    let offset = if all { term.history_len() } else { term.display_offset() } as i32;
    let last = if all { term.lines() as i32 } else { term.lines() as i32 - offset } - 1;
    let lines = range.start.line.max(-offset)..=range.end.line.min(last);
    let text = |line: i32| {
        let (from, to) = on_row(term, line, |col| range.contains(Point::new(line, col)))?;
        Some(Span { row: (line + offset) as usize, from, to })
    };
    lines.filter_map(text).collect()
}

/// The first cell with text on it and the last, of those of line `line` that
/// are `in_it`.
pub(super) fn on_row(term: &Terminal, line: i32, in_it: impl Fn(usize) -> bool) -> Option<(usize, usize)> {
    let cells = term.row(line).map(|r| r.cells()).unwrap_or_default();
    let mut on = cells.iter().enumerate().filter(|(col, cell)| {
        let blank = matches!(cell.ch, ' ' | '\t' | '\0') && !cell.flags.contains(Flags::WIDE_SPACER);
        !blank && in_it(*col)
    });
    let from = on.next()?.0;
    Some((from, on.next_back().map_or(from, |(col, _)| col)))
}

/// Where what was found is in view.
pub fn shown(term: &Terminal, found: &Found) -> Vec<Span> {
    spans(term, &found.range, false)
}
