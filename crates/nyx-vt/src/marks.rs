//! Marks: pieces of text the host wants to find again later.
//!
//! A mark is put on the first and last character of a range. It follows
//! them as output scrolls and as a width change rewraps the lines, and is
//! gone once either of them left the scrollback, was scrolled out of a
//! region or went with its screen. It never moves to other text by itself.
//! What the program writes over the marked cells is not noticed here: the
//! host compares [`Terminal::range_text`] with the text it marked.

use crate::cell::{Cell, Flags};
use crate::grid::Grid;
use crate::selection::{SelectionRange, line_end, line_start};
use crate::term::{Point, Terminal};

/// Names a mark. A terminal gives each number once, also after a reset.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct MarkId(u64);

/// Where a mark is now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkPlace {
    /// On the screen in use, or in its scrollback.
    Here(SelectionRange),
    /// On the screen that is not in use: it comes back with that screen.
    OtherScreen,
    /// Gone for good.
    Gone,
}

/// A cell by its absolute line number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Spot {
    line: u64,
    col: usize,
}

#[derive(Clone, Debug)]
struct Mark {
    id: MarkId,
    start: Spot,
    end: Spot,
    block: bool,
}

/// A spot as a width change keeps it: the first row of its logical line,
/// and how many characters other than blanks come before it on that line.
/// Blanks do not count, as the gap in a prompt's line may grow or shrink.
#[derive(Clone, Copy, Debug)]
struct Loose {
    first: u64,
    nth: usize,
}

/// The marks of one screen.
#[derive(Clone, Debug, Default)]
pub(crate) struct Marks {
    list: Vec<Mark>,
}

impl Marks {
    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    /// Text in absolute lines `lo..hi` moved by `delta` lines (a scroll
    /// inside a region). A mark with an end that was pushed out is gone.
    pub(crate) fn shift_region(&mut self, lo: u64, hi: u64, delta: i64) {
        self.list.retain_mut(|m| {
            [&mut m.start, &mut m.end].into_iter().all(|s| {
                if !(lo..hi).contains(&s.line) {
                    return true;
                }
                let to = s.line as i64 + delta;
                s.line = to.max(0) as u64;
                (lo as i64..hi as i64).contains(&to)
            })
        });
    }

    /// Renumber what is on lines `lo..hi` by `+n`: those rows kept their
    /// place on screen while the line numbers moved under them.
    pub(crate) fn move_lines(&mut self, lo: u64, hi: u64, n: u64) {
        for m in &mut self.list {
            for s in [&mut m.start, &mut m.end] {
                if (lo..hi).contains(&s.line) {
                    s.line += n;
                }
            }
        }
    }

    /// Before a width change of `grid`: what `settle` finds the marks by.
    pub(crate) fn loosen(&self, grid: &Grid) -> LooseMarks {
        let ends = |m: &Mark| {
            // A rectangle of columns means nothing at another width.
            (!m.block).then_some(())?;
            Some((loose(grid, m.start)?, loose(grid, m.end)?))
        };
        LooseMarks(self.list.iter().map(ends).collect())
    }

    /// After it, with the map from old to new absolute lines: put each mark
    /// back on its characters. One whose line is gone goes too.
    pub(crate) fn settle(&mut self, loose: LooseMarks, map: &[(u64, u64)], grid: &Grid) {
        let mut ends = loose.0.into_iter();
        self.list.retain_mut(|m| {
            let place = |l: Loose| settled(grid, l, map);
            let Some((start, end)) = ends.next().flatten() else {
                return false;
            };
            let (Some(start), Some(end)) = (place(start), place(end)) else {
                return false;
            };
            (m.start, m.end) = (start, end);
            true
        });
    }
}

/// See `Marks::loosen`: one entry for each mark, `None` for one that does
/// not outlive the change.
pub(crate) struct LooseMarks(Vec<Option<(Loose, Loose)>>);

/// Whether `cell` holds a character that is seen, not a blank or the second
/// half of a wide character.
fn is_text(cell: &Cell) -> bool {
    let spacer = Flags::WIDE_SPACER | Flags::LEADING_SPACER;
    !cell.flags.intersects(spacer) && !matches!(cell.ch, ' ' | '\t' | '\0')
}

fn loose(grid: &Grid, s: Spot) -> Option<Loose> {
    let cells = grid.row_abs(s.line)?.cells();
    is_text(cells.get(s.col)?).then_some(())?;
    let mut nth = cells[..s.col].iter().filter(|c| is_text(c)).count();
    let mut first = s.line;
    while let Some(row) = first
        .checked_sub(1)
        .and_then(|l| grid.row_abs(l))
        .filter(|r| r.is_wrapped())
    {
        nth += row.cells().iter().filter(|c| is_text(c)).count();
        first -= 1;
    }
    Some(Loose { first, nth })
}

fn settled(grid: &Grid, l: Loose, map: &[(u64, u64)]) -> Option<Spot> {
    let at = map.binary_search_by_key(&l.first, |m| m.0).ok()?;
    let (mut line, mut left) = (map[at].1, l.nth);
    loop {
        let row = grid.row_abs(line)?;
        for (col, cell) in row.cells().iter().enumerate() {
            if is_text(cell) {
                if left == 0 {
                    return Some(Spot { line, col });
                }
                left -= 1;
            }
        }
        if !row.is_wrapped() {
            return None;
        }
        line += 1;
    }
}

impl Terminal {
    /// Mark the text of `range` on the screen in use. The mark goes on the
    /// first and last character in it that is not blank; `None` when there
    /// is none. It stays until `remove_mark`, also once it is gone.
    pub fn add_mark(&mut self, range: &SelectionRange) -> Option<MarkId> {
        let range = if range.block {
            self.has_text(range).then_some(*range)?
        } else {
            self.trimmed(range)?
        };
        self.last_mark += 1;
        let id = MarkId(self.last_mark);
        let spot = |p: Point| Spot {
            line: self.abs_line(p.line),
            col: p.col,
        };
        let (start, end) = (spot(range.start), spot(range.end));
        self.scr_mut().marks.list.push(Mark {
            id,
            start,
            end,
            block: range.block,
        });
        Some(id)
    }

    /// Forget a mark.
    pub fn remove_mark(&mut self, id: MarkId) {
        for scr in &mut self.screens {
            scr.marks.list.retain(|m| m.id != id);
        }
    }

    /// Where a mark is now. A wide character at its end counts whole.
    pub fn mark_place(&self, id: MarkId) -> MarkPlace {
        let find = |i: usize| self.screens[i].marks.list.iter().find(|m| m.id == id);
        let held = |i: usize, m: &Mark| {
            let g = &self.screens[i].grid;
            m.start.line >= g.oldest_abs() && g.row_abs(m.end.line).is_some()
        };
        let active = self.active & 1;
        if let Some(m) = find(active).filter(|m| held(active, m)) {
            let point = |s: Spot| Point::new(self.line_of_abs(s.line), s.col.min(self.cols - 1));
            let (start, mut end) = (point(m.start), point(m.end));
            if self.cell(end).is_some_and(|c| c.flags.contains(Flags::WIDE)) {
                end.col = (end.col + 1).min(self.cols - 1);
            }
            return MarkPlace::Here(SelectionRange {
                start,
                end,
                block: m.block,
            });
        }
        let other = 1 - active;
        match find(other).filter(|m| held(other, m)) {
            Some(_) => MarkPlace::OtherScreen,
            None => MarkPlace::Gone,
        }
    }

    /// The logical line around `line`: its row and those it was soft-wrapped
    /// from and into.
    pub fn logical_line(&self, line: i32) -> Option<SelectionRange> {
        self.row(line)?;
        Some(SelectionRange {
            start: Point::new(line_start(self, line), 0),
            end: Point::new(line_end(self, line), self.cols - 1),
            block: false,
        })
    }

    /// The text of `range` as copying it would give: soft wraps joined,
    /// blanks at the end of a line dropped.
    pub fn range_text(&self, range: &SelectionRange) -> String {
        crate::selection::range_text(self, range)
    }

    /// The same, with `concealed` in the place of each run of text that is
    /// concealed (SGR 8): what the screen does not show is not told.
    pub fn range_text_shown(&self, range: &SelectionRange, concealed: &str) -> String {
        crate::selection::range_text_with(self, range, Some(concealed))
    }

    fn has_text(&self, range: &SelectionRange) -> bool {
        (range.start.line..=range.end.line).any(|line| {
            self.row(line).is_some_and(|row| {
                let cells = row.cells().iter().enumerate();
                cells
                    .filter(|(x, _)| range.contains(Point::new(line, *x)))
                    .any(|(_, c)| is_text(c))
            })
        })
    }

    /// `range` without the blanks around its text.
    fn trimmed(&self, range: &SelectionRange) -> Option<SelectionRange> {
        let on = |line: i32| {
            let cells = self.row(line).map(|r| r.cells()).unwrap_or_default();
            cells.iter().enumerate().filter_map(move |(x, c)| {
                let p = Point::new(line, x);
                (range.contains(p) && is_text(c)).then_some(p)
            })
        };
        let mut lines = range.start.line..=range.end.line;
        let start = lines.clone().find_map(|l| on(l).next())?;
        let end = lines.rfind(|&l| on(l).next().is_some())?;
        Some(SelectionRange {
            start,
            end: on(end).next_back()?,
            block: false,
        })
    }
}
