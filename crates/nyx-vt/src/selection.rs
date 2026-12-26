//! Mouse selection: simple, block, semantic (word) and line selections,
//! anchored to absolute line numbers so they survive scrolling.

use crate::cell::Flags;
use crate::term::{Point, Terminal};

/// How a selection grows from its anchors.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SelectionKind {
    /// Character by character, following the text flow.
    Simple,
    /// A rectangle of columns.
    Block,
    /// Whole words (double click).
    Semantic,
    /// Whole lines, including soft-wrapped continuations (triple click).
    Lines,
}

/// Which half of a cell the pointer is over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Anchor {
    line: u64,
    col: usize,
    side: Side,
}

/// A selection in progress or finished.
#[derive(Clone, Debug)]
pub struct Selection {
    kind: SelectionKind,
    start: Anchor,
    end: Anchor,
}

/// The cells a selection covers, from `start` to `end` inclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SelectionRange {
    pub start: Point,
    pub end: Point,
    /// Only the columns `start.col..=end.col` of each line are selected.
    pub block: bool,
}

impl SelectionRange {
    pub fn contains(&self, p: Point) -> bool {
        if p.line < self.start.line || p.line > self.end.line {
            return false;
        }
        if self.block {
            return p.col >= self.start.col && p.col <= self.end.col;
        }
        (p.line != self.start.line || p.col >= self.start.col)
            && (p.line != self.end.line || p.col <= self.end.col)
    }
}

impl Selection {
    pub(crate) fn new(kind: SelectionKind, line: u64, col: usize, side: Side) -> Selection {
        let a = Anchor { line, col, side };
        Selection {
            kind,
            start: a,
            end: a,
        }
    }

    pub(crate) fn update(&mut self, line: u64, col: usize, side: Side) {
        self.end = Anchor { line, col, side };
    }

    pub(crate) fn oldest_line(&self) -> u64 {
        self.start.line.min(self.end.line)
    }

    /// Does the selection touch absolute lines `lo..=hi`? Line selections
    /// and words may extend over wrapped neighbours, so be generous by one.
    pub(crate) fn intersects_lines(&self, lo: u64, hi: u64) -> bool {
        let a = self.start.line.min(self.end.line);
        let b = self.start.line.max(self.end.line);
        let (a, b) = match self.kind {
            SelectionKind::Simple | SelectionKind::Block => (a, b),
            _ => (a.saturating_sub(1), b + 1),
        };
        a <= hi && b >= lo
    }

    /// Resolve to cells using the terminal's current text.
    pub(crate) fn resolve(&self, term: &Terminal) -> Option<SelectionRange> {
        let g = term.grid();
        let cols = term.cols();
        let oldest = g.oldest_abs();
        let newest = g.scrolled() + g.lines() as u64 - 1;
        let to_point = |a: &Anchor| -> (i64, usize, Side) {
            (
                a.line as i64 - g.scrolled() as i64,
                a.col.min(cols - 1),
                a.side,
            )
        };
        let (mut s, mut e) = (self.start, self.end);
        if (s.line, s.col) > (e.line, e.col)
            || (s.line == e.line && s.col == e.col && s.side == Side::Right && e.side == Side::Left)
        {
            std::mem::swap(&mut s, &mut e);
        }
        if e.line < oldest || s.line > newest {
            return None;
        }
        if s.line < oldest {
            s = Anchor {
                line: oldest,
                col: 0,
                side: Side::Left,
            };
        }
        if e.line > newest {
            e = Anchor {
                line: newest,
                col: cols - 1,
                side: Side::Right,
            };
        }
        let (sl, sc, ss) = to_point(&s);
        let (el, ec, es) = to_point(&e);
        let (start, end, block) = match self.kind {
            SelectionKind::Simple => {
                let (mut sl, mut sc) = (sl, sc as i64);
                let (mut el, mut ec) = (el, ec as i64);
                if ss == Side::Right {
                    sc += 1;
                    if sc >= cols as i64 {
                        sl += 1;
                        sc = 0;
                    }
                }
                if es == Side::Left {
                    ec -= 1;
                    if ec < 0 {
                        el -= 1;
                        ec = cols as i64 - 1;
                    }
                }
                if (sl, sc) > (el, ec) {
                    return None;
                }
                (
                    Point::new(sl as i32, sc as usize),
                    Point::new(el as i32, ec as usize),
                    false,
                )
            }
            SelectionKind::Block => {
                let (mut l, mut r) = (sc.min(ec) as i64, sc.max(ec) as i64);
                let (lside, rside) = if sc <= ec { (ss, es) } else { (es, ss) };
                if lside == Side::Right && l < r {
                    l += 1;
                }
                if rside == Side::Left && r > l {
                    r -= 1;
                }
                (
                    Point::new(sl as i32, l as usize),
                    Point::new(el as i32, r as usize),
                    true,
                )
            }
            SelectionKind::Semantic => {
                let a = word_start(term, Point::new(sl as i32, sc));
                let b = word_end(term, Point::new(el as i32, ec));
                (a, b, false)
            }
            SelectionKind::Lines => {
                let a = Point::new(line_start(term, sl as i32), 0);
                let b = Point::new(line_end(term, el as i32), cols - 1);
                (a, b, false)
            }
        };
        Some(SelectionRange { start, end, block })
    }
}

fn is_separator(term: &Terminal, c: char) -> bool {
    c == ' ' || c == '\t' || term.config().word_separators.contains(c)
}

fn char_at(term: &Terminal, p: Point) -> Option<(char, Flags)> {
    term.cell(p).map(|c| (c.ch, c.flags))
}

fn wrapped(term: &Terminal, line: i32) -> bool {
    term.row(line).is_some_and(|r| r.is_wrapped())
}

/// Previous cell in text order, following soft wraps.
fn prev(term: &Terminal, p: Point) -> Option<Point> {
    if p.col > 0 {
        Some(Point::new(p.line, p.col - 1))
    } else if wrapped(term, p.line - 1) {
        Some(Point::new(p.line - 1, term.cols() - 1))
    } else {
        None
    }
}

fn next(term: &Terminal, p: Point) -> Option<Point> {
    if p.col + 1 < term.cols() {
        Some(Point::new(p.line, p.col + 1))
    } else if wrapped(term, p.line) {
        Some(Point::new(p.line + 1, 0))
    } else {
        None
    }
}

/// Start of the word containing `p` (or `p` itself on a separator).
pub(crate) fn word_start(term: &Terminal, mut p: Point) -> Point {
    // From a wide character's spacer, start at the character.
    if let Some((_, f)) = char_at(term, p)
        && f.contains(Flags::WIDE_SPACER)
        && p.col > 0
    {
        p.col -= 1;
    }
    match char_at(term, p) {
        Some((c, _)) if is_separator(term, c) => return p,
        None => return p,
        _ => {}
    }
    while let Some(q) = prev(term, p) {
        match char_at(term, q) {
            Some((_, f)) if f.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) => p = q,
            Some((c, _)) if !is_separator(term, c) => p = q,
            _ => break,
        }
    }
    // Do not start on a spacer.
    while let Some((_, f)) = char_at(term, p) {
        if !f.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) {
            break;
        }
        match next(term, p) {
            Some(q) => p = q,
            None => break,
        }
    }
    p
}

/// End of the word containing `p`.
pub(crate) fn word_end(term: &Terminal, mut p: Point) -> Point {
    match char_at(term, p) {
        Some((c, f)) if is_separator(term, c) && !f.contains(Flags::WIDE_SPACER) => return p,
        None => return p,
        _ => {}
    }
    while let Some(q) = next(term, p) {
        match char_at(term, q) {
            Some((_, f)) if f.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) => p = q,
            Some((c, _)) if !is_separator(term, c) => p = q,
            _ => break,
        }
    }
    p
}

/// First line of the logical (soft-wrapped) line containing `line`.
pub(crate) fn line_start(term: &Terminal, mut line: i32) -> i32 {
    while term.row(line - 1).is_some_and(|r| r.is_wrapped()) {
        line -= 1;
    }
    line
}

/// Last line of the logical line containing `line`.
pub(crate) fn line_end(term: &Terminal, mut line: i32) -> i32 {
    while wrapped(term, line) && term.row(line + 1).is_some() {
        line += 1;
    }
    line
}

/// Text of a range: wide-character spacers are skipped, combining marks
/// kept, trailing blanks of each hard line dropped and soft wraps joined.
pub(crate) fn range_text(term: &Terminal, r: &SelectionRange) -> String {
    range_text_with(term, r, None)
}

/// The same, with `concealed` in the place of each run of concealed text
/// (SGR 8) when it is given.
pub(crate) fn range_text_with(
    term: &Terminal,
    r: &SelectionRange,
    concealed: Option<&str>,
) -> String {
    let cols = term.cols();
    let mut out = String::new();
    // In a run of concealed text, which is in the output already.
    let mut hiding = false;
    for line in r.start.line..=r.end.line {
        let Some(row) = term.row(line) else { continue };
        let (c0, c1) = if r.block {
            (r.start.col, r.end.col.min(cols - 1))
        } else {
            (
                if line == r.start.line { r.start.col } else { 0 },
                if line == r.end.line {
                    r.end.col
                } else {
                    cols - 1
                },
            )
        };
        let seg_start = out.len();
        let cells = row.cells();
        let mut x = c0;
        while x <= c1 && x < cells.len() {
            let cell = &cells[x];
            if cell
                .flags
                .intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER)
            {
                x += 1;
                continue;
            }
            match concealed.filter(|_| cell.flags.contains(Flags::HIDDEN)) {
                Some(instead) => {
                    if !hiding && !matches!(cell.ch, ' ' | '\t' | '\0') {
                        out.push_str(instead);
                        hiding = true;
                    }
                    if hiding {
                        x += 1;
                        continue;
                    }
                }
                None => hiding = false,
            }
            out.push(cell.ch);
            if let Some(e) = row.extra(cell) {
                out.extend(e.zerowidth.iter());
            }
            if cell.ch == '\t' {
                // The blanks the tab skipped are part of the tab.
                x += 1;
                while x <= c1 && x < cells.len() && cells[x].ch == ' ' && !term.is_tab_stop(x) {
                    x += 1;
                }
                continue;
            }
            x += 1;
        }
        let soft = !r.block && row.is_wrapped() && c1 == cols - 1;
        if !soft {
            let trimmed = out[seg_start..].trim_end_matches(' ').len();
            out.truncate(seg_start + trimmed);
            if line != r.end.line {
                out.push('\n');
            }
            hiding = false;
        }
    }
    out
}
