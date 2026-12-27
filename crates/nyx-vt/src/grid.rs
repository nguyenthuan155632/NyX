//! Rows, the scrollback ring and resizing with reflow.
//!
//! All rows of a screen (history and visible) live in one ring of [`Row`]s.
//! Logical index 0 is the oldest history row; `history + y` is screen line
//! `y`. Once the history is full, scrolling one line up just advances the
//! ring start: the oldest history row is cleared and becomes the new bottom
//! row, so steady-state scrolling neither allocates nor moves rows.
//!
//! Every row is identified by an absolute line number that never changes
//! while the row scrolls: screen line `y` is `scrolled + y`, where `scrolled`
//! counts the rows that have left the top of the screen. Selections, image
//! placements and anything else anchored to text use these numbers, so they
//! survive scrolling at no cost.

use crate::cell::{Cell, CellExtra, Flags};

/// Shell-integration mark recorded on a row (OSC 133).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SemanticMark {
    #[default]
    None,
    /// `OSC 133 ; A`: a prompt starts on this row.
    PromptStart,
    /// `OSC 133 ; B`: the user's command input starts on this row.
    InputStart,
    /// `OSC 133 ; C`: command output starts on this row.
    OutputStart,
    /// `OSC 133 ; D [; exit]`: the command finished; the exit code if given.
    CommandEnd(Option<i32>),
}

/// One row of cells plus its side storage.
#[derive(Clone, Debug)]
pub struct Row {
    pub(crate) cells: Vec<Cell>,
    /// Side storage that cells point into with `extra - 1`.
    pub(crate) extras: Vec<CellExtra>,
    /// The row's text continues on the next row (it was soft-wrapped).
    pub(crate) wrapped: bool,
    pub(crate) mark: SemanticMark,
    /// On the first row of a finished prompt's line that the shell filled up
    /// to the last column (pills, a run of blanks, a clock): the number of
    /// cells of the part after the blanks, kept at the right edge when the
    /// width changes. 0 for every other row.
    pub(crate) prompt_right: u16,
    /// Columns at and after `occ` are known to be `Cell::BLANK`. Lets clears
    /// and scans skip the untouched tail of the row.
    pub(crate) occ: u16,
    /// Columns before `lo` are known to be `Cell::BLANK` too, so clearing a
    /// recycled row touches only `lo..occ`. `u16::MAX` when nothing was
    /// written.
    pub(crate) lo: u16,
    /// Cache of the side-storage entry holding the pen's hyperlink and
    /// underline colour on this row: (pen generation, extra value).
    pub(crate) pen_gen: u32,
    pub(crate) pen_extra: u16,
}

impl Row {
    pub(crate) fn new(cols: usize) -> Row {
        Row {
            cells: vec![Cell::BLANK; cols],
            extras: Vec::new(),
            wrapped: false,
            mark: SemanticMark::None,
            prompt_right: 0,
            occ: 0,
            lo: u16::MAX,
            pen_gen: 0,
            pen_extra: 0,
        }
    }

    #[inline]
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    #[inline]
    pub fn is_wrapped(&self) -> bool {
        self.wrapped
    }

    #[inline]
    pub fn mark(&self) -> SemanticMark {
        self.mark
    }

    /// Side data of `cell` (which must belong to this row).
    #[inline]
    pub fn extra(&self, cell: &Cell) -> Option<&CellExtra> {
        if cell.extra == 0 {
            None
        } else {
            self.extras.get(cell.extra as usize - 1)
        }
    }

    /// Zero-width characters attached to column `col`.
    pub fn zerowidth(&self, col: usize) -> &[char] {
        match self.cells.get(col).and_then(|c| self.extra(c)) {
            Some(e) => &e.zerowidth,
            None => &[],
        }
    }

    /// `Row::new(cols)`, reusing this row's storage.
    fn recycle(mut self, cols: usize) -> Row {
        self.cells.clear();
        self.grow(cols);
        self.extras.clear();
        Row {
            cells: self.cells,
            extras: self.extras,
            ..Row::new(0)
        }
    }

    /// Add blank cells up to `cols`. A `Vec` that has to grow takes room for
    /// twice as many, which every row of the history would keep.
    fn grow(&mut self, cols: usize) {
        self.cells.reserve_exact(cols - self.cells.len());
        self.cells.resize(cols, Cell::BLANK);
    }

    /// Number of columns up to the last one that is not a default blank.
    pub fn content_len(&self) -> usize {
        let end = (self.occ as usize).min(self.cells.len());
        let mut n = end;
        while n > 0 && self.cells[n - 1] == Cell::BLANK {
            n -= 1;
        }
        n
    }

    /// Like `content_len`, but trailing cells count as empty the way
    /// the previous engine judges them: a space or tab in the default colours without
    /// inverse, underline, strike-through or attached marks (bold, italic,
    /// dim and hidden spaces are empty). Used for compatibility only.
    pub(crate) fn content_len_compat(&self) -> usize {
        let mut n = self.cells.len();
        while n > 0 && self.is_empty_compat(&self.cells[n - 1]) {
            n -= 1;
        }
        n
    }

    pub(crate) fn is_empty_compat(&self, c: &Cell) -> bool {
        (c.ch == ' ' || c.ch == '\t')
            && c.fg.is_default()
            && c.bg.is_default()
            && !c.flags.intersects(
                Flags::INVERSE
                    | Flags::UNDERLINE_MASK
                    | Flags::STRIKE
                    | Flags::WIDE_SPACER
                    | Flags::LEADING_SPACER,
            )
            && self.extra(c).is_none_or(|e| e.zerowidth.is_empty())
    }

    /// Reset every cell to `blank` and drop side data and marks.
    #[inline]
    pub(crate) fn clear(&mut self, blank: Cell) {
        if blank == Cell::BLANK {
            let end = (self.occ as usize).min(self.cells.len());
            let start = (self.lo as usize).min(end);
            debug_assert!(
                self.cells[..start]
                    .iter()
                    .chain(&self.cells[end..])
                    .all(|c| *c == Cell::BLANK),
                "cells outside lo..occ must be blank"
            );
            self.cells[start..end].fill(blank);
            self.occ = 0;
            self.lo = u16::MAX;
        } else {
            self.cells.fill(blank);
            self.occ = self.cells.len() as u16;
            self.lo = 0;
        }
        self.extras.clear();
        self.pen_gen = 0;
        self.wrapped = false;
        self.mark = SemanticMark::None;
        self.prompt_right = 0;
    }

    /// Fill `range` with `blank`. Wide-character halves cut by the range
    /// edges must be fixed by the caller.
    #[inline]
    pub(crate) fn fill(&mut self, start: usize, end: usize, blank: Cell) {
        let end = end.min(self.cells.len());
        if start >= end {
            return;
        }
        if blank == Cell::BLANK {
            let stop = end.min(self.occ as usize);
            if start < stop {
                self.cells[start..stop].fill(blank);
            }
            if end >= self.occ as usize && start < self.occ as usize {
                self.occ = start as u16;
            }
            if start <= self.lo as usize && end > self.lo as usize {
                self.lo = end as u16;
            }
        } else {
            self.cells[start..end].fill(blank);
            self.touch(start, end);
        }
    }

    /// Record that columns `start..end` may be non-blank.
    #[inline]
    pub(crate) fn touch(&mut self, start: usize, end: usize) {
        if end as u16 > self.occ {
            self.occ = end as u16;
        }
        if (start as u16) < self.lo {
            self.lo = start as u16;
        }
    }

    /// Store side data and return the cell's `extra` value for it.
    pub(crate) fn add_extra(&mut self, e: CellExtra) -> u16 {
        // Overwritten cells leave their entries behind; compact before the
        // vector grows past what the row could ever reference.
        if self.extras.len() >= u16::MAX as usize - 1
            || self.extras.len() > self.cells.len() * 2 + 8
        {
            self.compact_extras();
        }
        if self.extras.len() >= u16::MAX as usize - 1 {
            return 0;
        }
        self.extras.push(e);
        self.extras.len() as u16
    }

    /// Drop side-storage entries no cell points to and renumber the rest.
    pub(crate) fn compact_extras(&mut self) {
        if self.extras.is_empty() {
            return;
        }
        let mut map = vec![0u16; self.extras.len() + 1];
        let mut kept = Vec::new();
        for cell in self.cells.iter_mut() {
            if cell.extra == 0 {
                continue;
            }
            let old = cell.extra as usize;
            if old > self.extras.len() {
                cell.extra = 0;
                continue;
            }
            if map[old] == 0 {
                kept.push(std::mem::take(&mut self.extras[old - 1]));
                map[old] = kept.len() as u16;
            }
            cell.extra = map[old];
        }
        self.extras = kept;
        self.pen_gen = 0;
    }

    /// Clone the side data of `cell` (from any row) into this row.
    pub(crate) fn import_extra(&mut self, from: &Row, cell: &Cell) -> u16 {
        match from.extra(cell) {
            Some(e) => self.add_extra(e.clone()),
            None => 0,
        }
    }

    pub(crate) fn resize_cols(&mut self, cols: usize) {
        if cols < self.cells.len() {
            self.cells.truncate(cols);
            // A wide character cut in half by the new edge becomes a blank.
            if let Some(last) = self.cells.last_mut()
                && last.flags.contains(Flags::WIDE)
            {
                *last = Cell::blank_with_bg(last.bg);
            }
            if self.occ as usize > cols {
                self.occ = cols as u16;
            }
        } else {
            self.grow(cols);
        }
        // Without reflow the row no longer ends at the margin, so it does
        // not continue on the next row any more.
        self.wrapped = false;
    }
}

/// The rows of one screen: scrollback history plus the visible lines.
#[derive(Clone, Debug)]
pub struct Grid {
    rows: Vec<Row>,
    /// Physical index of logical row 0. Non-zero only when the history is at
    /// its limit (the ring is full).
    start: usize,
    history: usize,
    max_history: usize,
    lines: usize,
    cols: usize,
    display_offset: usize,
    /// Rows that have left the top of the screen since creation.
    scrolled: u64,
}

impl Grid {
    pub fn new(cols: usize, lines: usize, max_history: usize) -> Grid {
        let cols = cols.max(1);
        let lines = lines.max(1);
        Grid {
            rows: (0..lines).map(|_| Row::new(cols)).collect(),
            start: 0,
            history: 0,
            max_history,
            lines,
            cols,
            display_offset: 0,
            scrolled: 0,
        }
    }

    #[inline]
    pub fn cols(&self) -> usize {
        self.cols
    }

    #[inline]
    pub fn lines(&self) -> usize {
        self.lines
    }

    /// Rows currently held in scrollback.
    #[inline]
    pub fn history(&self) -> usize {
        self.history
    }

    #[inline]
    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    /// Absolute line number of screen line 0.
    #[inline]
    pub fn scrolled(&self) -> u64 {
        self.scrolled
    }

    /// Absolute line number of the oldest row still held.
    #[inline]
    pub fn oldest_abs(&self) -> u64 {
        self.scrolled - self.history as u64
    }

    #[inline]
    fn phys(&self, logical: usize) -> usize {
        let i = self.start + logical;
        if i >= self.rows.len() {
            i - self.rows.len()
        } else {
            i
        }
    }

    /// Screen line `y` (0 = top of the active screen, ignoring the viewport).
    #[inline]
    pub fn row(&self, y: usize) -> &Row {
        let i = self.phys(self.history + y);
        &self.rows[i]
    }

    #[inline]
    pub(crate) fn row_mut(&mut self, y: usize) -> &mut Row {
        let i = self.phys(self.history + y);
        &mut self.rows[i]
    }

    /// Row by absolute line number, if it is still held.
    #[inline]
    pub fn row_abs(&self, abs: u64) -> Option<&Row> {
        let oldest = self.oldest_abs();
        if abs < oldest || abs >= self.scrolled + self.lines as u64 {
            return None;
        }
        Some(&self.rows[self.phys((abs - oldest) as usize)])
    }

    /// Row by logical index (0 = oldest history row).
    #[inline]
    pub fn row_logical(&self, i: usize) -> &Row {
        &self.rows[self.phys(i)]
    }

    #[inline]
    pub(crate) fn logical_mut(&mut self, i: usize) -> &mut Row {
        let p = self.phys(i);
        &mut self.rows[p]
    }

    /// Row shown at viewport line `y`, taking the display offset into account.
    #[inline]
    pub fn visible_row(&self, y: usize) -> &Row {
        self.row_logical(self.history + y - self.display_offset)
    }

    /// Absolute line shown at viewport line `y`.
    #[inline]
    pub fn visible_abs(&self, y: usize) -> u64 {
        self.scrolled + y as u64 - self.display_offset as u64
    }

    pub(crate) fn set_display_offset(&mut self, offset: usize) -> bool {
        let offset = offset.min(self.history);
        let changed = offset != self.display_offset;
        self.display_offset = offset;
        changed
    }

    /// Make the ring physically start at index 0.
    fn normalize(&mut self) {
        if self.start != 0 {
            self.rows.rotate_left(self.start);
            self.start = 0;
        }
    }

    pub(crate) fn set_max_history(&mut self, max: usize) {
        if max < self.history {
            self.drop_oldest(self.history - max);
        }
        if max > self.max_history {
            self.normalize();
        }
        self.max_history = max;
    }

    /// Forget the `n` oldest history rows.
    fn drop_oldest(&mut self, n: usize) {
        let n = n.min(self.history);
        if n == 0 {
            return;
        }
        self.normalize();
        self.rows.drain(..n);
        self.history -= n;
        self.display_offset = self.display_offset.min(self.history);
    }

    /// Erase the scrollback (ED 3).
    pub(crate) fn clear_history(&mut self) {
        self.drop_oldest(self.history);
        self.display_offset = 0;
    }

    /// Scroll the rows in `top..bottom` (screen lines) up by `n`, filling
    /// the bottom with `blank` rows. When `keep` is true and the region
    /// starts at the top, the rows leaving the screen go into scrollback.
    pub(crate) fn scroll_up(
        &mut self,
        top: usize,
        bottom: usize,
        n: usize,
        blank: Cell,
        keep: bool,
    ) {
        let bottom = bottom.min(self.lines);
        if top >= bottom || n == 0 {
            return;
        }
        let n = n.min(bottom - top);
        if top == 0 && keep {
            for _ in 0..n {
                self.push_line(blank);
            }
            // The new rows were appended below the old screen; move the rows
            // under the region back down below them.
            if bottom < self.lines {
                self.rotate_right(bottom - n, self.lines, n);
            }
            if self.display_offset != 0 {
                self.display_offset = (self.display_offset + n).min(self.history);
            }
            return;
        }
        for y in top..bottom - n {
            let a = self.phys(self.history + y);
            let b = self.phys(self.history + y + n);
            self.rows.swap(a, b);
        }
        for y in bottom - n..bottom {
            self.row_mut(y).clear(blank);
        }
    }

    /// Rotate screen lines `lo..hi` right by `n` (by reversals, in place).
    fn rotate_right(&mut self, lo: usize, hi: usize, n: usize) {
        let reverse = |g: &mut Grid, mut a: usize, mut b: usize| {
            while a + 1 < b {
                b -= 1;
                let pa = g.phys(g.history + a);
                let pb = g.phys(g.history + b);
                g.rows.swap(pa, pb);
                a += 1;
            }
        };
        reverse(self, lo, hi);
        reverse(self, lo, lo + n);
        reverse(self, lo + n, hi);
    }

    /// Move the whole screen up one row, the top row entering history.
    #[inline]
    fn push_line(&mut self, blank: Cell) {
        self.scrolled += 1;
        if self.history < self.max_history {
            debug_assert_eq!(self.start, 0);
            let mut row = Row::new(self.cols);
            if blank != Cell::BLANK {
                row.clear(blank);
            }
            self.rows.push(row);
            self.history += 1;
        } else {
            // Recycle the oldest row (or, without history, the top row).
            let old = self.start;
            self.start += 1;
            if self.start == self.rows.len() {
                self.start = 0;
            }
            self.rows[old].clear(blank);
        }
    }

    /// Scroll `top..bottom` down by `n`, inserting blank rows at `top`.
    pub(crate) fn scroll_down(&mut self, top: usize, bottom: usize, n: usize, blank: Cell) {
        let bottom = bottom.min(self.lines);
        if top >= bottom || n == 0 {
            return;
        }
        let n = n.min(bottom - top);
        for y in (top + n..bottom).rev() {
            let a = self.phys(self.history + y);
            let b = self.phys(self.history + y - n);
            self.rows.swap(a, b);
        }
        for y in top..top + n {
            self.row_mut(y).clear(blank);
        }
    }

    /// Clear every visible row.
    pub(crate) fn clear_screen(&mut self, blank: Cell) {
        for y in 0..self.lines {
            self.row_mut(y).clear(blank);
        }
    }

    /// Push the visible rows up to the last one that holds anything into
    /// history and leave a clear screen (ED 2 on the main screen, so the
    /// cleared text stays reachable in scrollback).
    ///
    /// `compat` reproduces the previous engine: with no scrollback yet at least one
    /// row is pushed, tabs and
    /// bold/italic/dim/hidden blanks count as empty and a soft-wrapped row
    /// counts as content.
    pub(crate) fn scroll_screen_into_history(&mut self, blank: Cell, compat: bool) {
        let mut last = 0;
        for y in 0..self.lines {
            let row = self.row(y);
            let used = if compat {
                row.wrapped || row.content_len_compat() > 0
            } else {
                row.content_len() > 0
            };
            if used {
                last = y + 1;
            }
        }
        if compat && last == 0 && self.history == 0 {
            last = 1;
        }
        for _ in 0..last {
            self.push_line(blank);
        }
        if self.display_offset != 0 {
            // Keep the view on the same text, as with new output.
            self.display_offset = (self.display_offset + last).min(self.history);
        }
        self.clear_screen(blank);
    }

    /// Record the right-aligned part of the prompt lines on logical rows
    /// `rows` (a finished prompt): each line of one row, filled up to the
    /// last column, with a run of blanks between a left and a right part.
    pub(crate) fn mark_prompt_lines(&mut self, rows: std::ops::Range<usize>) {
        for i in rows {
            if i > 0 && self.row_logical(i - 1).wrapped {
                continue;
            }
            let row = self.logical_mut(i);
            row.prompt_right = if row.wrapped {
                0
            } else {
                prompt_split(&row.cells).map_or(0, |(_, _, right)| right as u16)
            };
        }
    }

    /// Resize without reflow (alternate screen, or a lines-only change).
    /// With `drop_below`, rows below the cursor are dropped even when they
    /// hold text (compatibility; normally only blank ones are).
    /// `cursor_y` is kept on screen; returns how many rows the content moved
    /// down (negative: up), which the caller applies to the cursor and
    /// anything else positioned in screen coordinates.
    pub(crate) fn resize_plain(
        &mut self,
        cols: usize,
        lines: usize,
        cursor_y: usize,
        drop_below: bool,
    ) -> isize {
        let cols = cols.max(1);
        let lines = lines.max(1);
        if cols != self.cols {
            for row in self.rows.iter_mut() {
                row.resize_cols(cols);
            }
            self.cols = cols;
        }
        let mut shift: isize = 0;
        if lines < self.lines {
            let delta = self.lines - lines;
            // First drop blank rows below the cursor, then push rows off the
            // top so the cursor stays visible.
            let mut drop_bottom = 0;
            for y in (cursor_y + 1..self.lines).rev() {
                if drop_bottom == delta || (!drop_below && self.row(y).content_len() > 0) {
                    break;
                }
                drop_bottom += 1;
            }
            let into_history = delta - drop_bottom;
            self.normalize();
            let total = self.history + self.lines;
            self.rows.truncate(total - drop_bottom);
            self.lines -= drop_bottom;
            // The rows above the new screen become history.
            self.history += into_history;
            self.lines -= into_history;
            self.scrolled += into_history as u64;
            shift = -(into_history as isize);
            if self.display_offset > 0 {
                // A view scrolled back stays on its text.
                self.display_offset += into_history;
            }
            if self.history > self.max_history {
                let extra = self.history - self.max_history;
                self.rows.drain(..extra);
                self.history -= extra;
            }
        } else if lines > self.lines {
            let delta = lines - self.lines;
            let pull = delta.min(self.history);
            self.history -= pull;
            self.lines += pull;
            self.scrolled -= pull as u64;
            // A view scrolled back stays on its text, as far as the
            // shorter history allows.
            self.display_offset = self.display_offset.saturating_sub(pull);
            shift = pull as isize;
            self.normalize();
            for _ in 0..delta - pull {
                self.rows.push(Row::new(self.cols));
            }
            self.lines = lines;
        }
        self.display_offset = self.display_offset.min(self.history);
        shift
    }

    /// Resize with reflow: soft-wrapped lines are rejoined and rewrapped to
    /// the new width. `cursor` is (col, screen line); returns the new cursor
    /// position (col, line, pending wrap) and a map from old absolute line
    /// to new absolute line for the first row of each old row that survived.
    ///
    /// Blank rows below the cursor are dropped unless `compat` is set
    /// (`Quirks::resize_lines_first`), which also keeps a dangling soft wrap
    /// on a full last row. The third value places those dropped rows: the
    /// old absolute line of the first one and the new absolute line it
    /// stands for, right below the kept rows and the cursor; the rows after
    /// it keep their distance from it.
    ///
    /// `saved` is a second point (col, screen line), the saved cursor, that
    /// moves with its text like the cursor; the fourth value is where it
    /// went (col, absolute line, pending wrap), or `None` when its row was
    /// one of the dropped blank rows.
    pub(crate) fn resize_reflow(
        &mut self,
        cols: usize,
        lines: usize,
        cursor: (usize, usize),
        saved: Option<(usize, usize)>,
        compat: bool,
    ) -> Reflowed {
        let cols = cols.max(1);
        let lines = lines.max(1);
        self.normalize();
        // The absolute line at the top of a view scrolled back into history.
        let view_top = (self.display_offset > 0).then(|| self.scrolled - self.display_offset as u64);
        let cy = cursor.1.min(self.lines - 1);
        // The screen line the cursor should end up on if the text above it
        // kept its height: where it is now, moved as a height change alone
        // would move it (rows come back from scrollback when the screen
        // grows; when it shrinks, blank rows below the cursor go first, then
        // rows at the top).
        let target_y = if lines > self.lines {
            cy + (lines - self.lines).min(self.history)
        } else {
            let shrink = self.lines - lines;
            let blank_below = (cy + 1..self.lines)
                .rev()
                .take_while(|&y| self.row(y).content_len() == 0)
                .count();
            cy.saturating_sub(shrink.saturating_sub(blank_below))
        }
        .min(lines - 1);
        let mut old_rows = std::mem::take(&mut self.rows);
        let old_oldest = self.oldest_abs();
        let cursor_logical = self.history + cy;
        let saved_logical = saved.map(|s| self.history + s.1.min(self.lines - 1));
        let mut new_saved: Option<(usize, usize, bool)> = None;
        let old_top = self.history;
        let mut new_top = 0usize;
        let old_cols = self.cols;

        // Rows after the cursor that are blank carry nothing worth keeping.
        let mut end = old_rows.len();
        while !compat
            && end > cursor_logical + 1
            && old_rows[end - 1].content_len() == 0
            && !old_rows[end - 2].wrapped
        {
            end -= 1;
        }

        let mut out: Vec<Row> = Vec::with_capacity(end + 4);
        // Rows of lines already rewrapped, whose storage the new rows reuse:
        // the whole scrollback is copied, and allocating a second one while
        // the first is still held would leave the process that much larger.
        let mut spare: Vec<Row> = Vec::new();
        let mut map = Vec::new();
        let mut new_cursor = (0usize, 0usize);
        let mut pending = false;
        // The row (relative to `out`) that holds the start of `view_top`.
        let mut view_top_new: Option<u64> = None;
        let mut i = 0;
        while i < end {
            // One logical line: rows i..=j.
            let mut j = i;
            while j + 1 < end && old_rows[j].wrapped {
                j += 1;
            }
            let line_start = out.len();
            // Marks of the line's later rows, with the output row (relative
            // to `out`) that holds the first cell of their row. A mark does
            // not record its column, so that row is the closest known place.
            let mut later_marks: Vec<(usize, SemanticMark)> = Vec::new();
            let mut w = Rewrapper::new(cols, &mut out, &mut spare);
            w.mark = old_rows[i].mark;
            // A finished prompt's line that was filled up to the right edge
            // is laid out again for the new width: its gap grows or shrinks
            // so that the right part ends at the last column, or, when the
            // two parts do not fit side by side, shrinks to one blank and
            // the line wraps as usual. Only blank cells of the gap are added
            // or dropped, so the layout comes back exactly at the old width.
            // (gap's first column, its length, its new length)
            let mut relayout = None;
            let right = old_rows[i].prompt_right as usize;
            if right != 0
                && !compat
                && !(i..=j).contains(&cursor_logical)
                && saved_logical.is_none_or(|s| !(i..=j).contains(&s))
                && let Some((start, gap)) = prompt_gap(&old_rows[i..=j], right)
            {
                let new = if start + 1 + right <= cols {
                    cols - start - right
                } else {
                    1
                };
                relayout = Some((start, gap, new));
                w.prompt_right = right as u16;
            }
            // Column within the line of the next cell, for `relayout`.
            let mut col = 0;
            let mut full_before_last = false;
            // Set when the cursor needs a blank row of its own after the
            // line's text.
            let mut cursor_row = false;
            for (k, row) in old_rows[i..=j].iter().enumerate() {
                let logical = i + k;
                if logical == j {
                    full_before_last = w.x >= cols;
                }
                if logical == old_top {
                    new_top = w.position_abs() as usize;
                }
                map.push((old_oldest + logical as u64, w.position_abs()));
                // Where the row's first cell lands (a wide one that does not
                // fit at the end of a row goes to the next).
                let first_at = match row.cells.first() {
                    Some(cell) => w.next_position(cell).1,
                    None => w.position_abs() as usize,
                };
                if view_top == Some(old_oldest + logical as u64) {
                    view_top_new = Some(first_at as u64);
                }
                if k > 0 && row.mark != SemanticMark::None {
                    later_marks.push((first_at, row.mark));
                }
                let len = if row.wrapped {
                    let mut n = row.cells.len();
                    if n > 0 && row.cells[n - 1].flags.contains(Flags::LEADING_SPACER) {
                        n -= 1;
                    }
                    n
                } else if compat {
                    // The previous engine keeps the cells that fill up the current
                    // output row as they are and trims only what moves on to
                    // further rows.
                    let prefix = if w.x >= cols { 0 } else { w.x };
                    if cols > old_cols {
                        // Growing pulls what fits onto the row above and
                        // keeps the rest as it was unless it is all empty.
                        let n = row.cells.len();
                        if prefix == 0 {
                            n
                        } else {
                            let mut pulled = n.min(cols - prefix);
                            if pulled > 0 && row.cells[pulled - 1].flags.contains(Flags::WIDE) {
                                pulled -= 1;
                            }
                            if row.cells[pulled..].iter().all(|c| row.is_empty_compat(c)) {
                                pulled.max(row.content_len_compat())
                            } else {
                                n
                            }
                        }
                    } else {
                        row.content_len_compat()
                            .max(row.cells.len().min(cols - prefix))
                    }
                } else {
                    row.content_len()
                };
                let cursor_here = logical == cursor_logical;
                let saved_x = saved.filter(|_| saved_logical == Some(logical)).map(|s| s.0);
                for x in 0..len {
                    if cursor_here && x == cursor.0 {
                        new_cursor = w.place_on(row, x);
                    }
                    if saved_x == Some(x) {
                        let (sx, sy) = w.place_on(row, x);
                        new_saved = Some((sx, sy, false));
                    }
                    if let Some((start, gap, new)) = relayout
                        && !row.cells[x].flags.contains(Flags::LEADING_SPACER)
                    {
                        col += 1;
                        if (start..start + gap).contains(&(col - 1)) {
                            if col - 1 == start {
                                for _ in 0..new {
                                    w.push(row, &row.cells[x]);
                                }
                            }
                            continue;
                        }
                    }
                    w.push(row, &row.cells[x]);
                }
                // Past the text the saved cursor goes where the cursor
                // would; when the cursor would need a row of its own it
                // stops at the last column instead.
                if let Some(sx) = saved_x.filter(|&sx| sx >= len) {
                    let off = w.x + (sx - len);
                    let open = compat || j + 1 >= end || logical < j;
                    new_saved = Some(if open && off == cols {
                        (cols - 1, w.out.len(), true)
                    } else if open || off < cols {
                        (off % cols, w.out.len() + off / cols, false)
                    } else {
                        (cols - 1, w.out.len(), false)
                    });
                }
                if cursor_here && cursor.0 >= len {
                    // The cursor is past the text: keep its distance from
                    // the end of the text without storing blank cells. Right
                    // after a full row it waits there with a pending wrap.
                    // Only the last line kept, or a row in the middle of a
                    // line, has rows of its own after it; at the end of any
                    // other line the next rows belong to the line after,
                    // where a pending wrap or a spill would write. There
                    // the cursor stops at the last column, or, when the
                    // last row is full and has no blank cell left, the line
                    // gets one blank row more for the cursor (as a blank
                    // last row that `blank_tail` keeps).
                    let off = w.x + (cursor.0 - len);
                    let last_line = compat || j + 1 >= end;
                    if (last_line || logical < j) && off == cols {
                        new_cursor = (cols - 1, w.out.len());
                        pending = true;
                    } else if last_line || logical < j || off < cols {
                        new_cursor = (off % cols, w.out.len() + off / cols);
                    } else if w.x >= cols {
                        cursor_row = true;
                        new_cursor = ((off - cols).min(cols - 1), w.out.len() + 1);
                    } else {
                        new_cursor = (cols - 1, w.out.len());
                    }
                }
            }
            // Compatibility: a soft wrap into a row that is gone (dropped
            // below the cursor) stays when the last row ends up full.
            let open_end = compat && old_rows[j].wrapped && w.x == cols;
            // A blank last row of a wrapped line (left by IL, for example)
            // stays a row of its own when the text before it ends up filling
            // a whole row; otherwise it would silently disappear.
            // (In compatibility mode its cells were pushed already.)
            let blank_tail = cursor_row
                || (!compat && j > i && full_before_last && old_rows[j].content_len() == 0);
            w.finish();
            spare.extend(
                old_rows[i..=j]
                    .iter_mut()
                    .map(|r| std::mem::replace(r, Row::new(0))),
            );
            if open_end && let Some(last) = out.last_mut() {
                last.wrapped = true;
            }
            if blank_tail {
                if let Some(last) = out.last_mut() {
                    last.wrapped = true;
                }
                out.push(fresh_row(&mut spare, cols));
            }
            // A row that already has a mark (several old rows joined into
            // one when widening) keeps the first.
            for (at, mark) in later_marks {
                let at = at.clamp(line_start, out.len() - 1);
                if out[at].mark == SemanticMark::None {
                    out[at].mark = mark;
                }
            }
            i = j + 1;
        }
        // Old row `end` (dropped, if there is one) sits right below
        // everything kept.
        let tail = (
            old_oldest + end as u64,
            old_oldest + out.len().max(new_cursor.1 + 1) as u64,
        );
        while out.len() <= new_cursor.1 {
            out.push(fresh_row(&mut spare, cols));
        }

        // Where the screen starts. Text that rewraps into more rows flows
        // down into the blank rows below the cursor: the top line of the
        // screen stays (moved only as the height change moves it), and rows
        // go into scrollback only when the cursor would pass the bottom.
        // Text that rewraps into fewer rows pulls rows back from scrollback
        // so the cursor keeps its line. Text below the cursor is never
        // dropped; if that pushes the cursor's row into scrollback the
        // cursor stays on the top line. (Compatibility: the screen is the
        // last `lines` rows.)
        let total = out.len();
        let screen_top = if compat {
            total.saturating_sub(lines)
        } else {
            let top = (new_top + cy).saturating_sub(target_y);
            let keep_cursor_line = new_cursor.1.saturating_sub(target_y);
            top.min(keep_cursor_line)
                .max(new_cursor.1.saturating_sub(lines - 1))
                .max(total.saturating_sub(lines))
        };
        while out.len() < screen_top + lines {
            out.push(fresh_row(&mut spare, cols));
        }
        out.truncate(screen_top + lines);
        let mut history = screen_top;
        let mut dropped = 0;
        if history > self.max_history {
            dropped = history - self.max_history;
            out.drain(..dropped);
            history = self.max_history;
        }
        // Absolute numbering: keep the oldest row's number stable.
        let new_oldest = old_oldest + dropped as u64;
        let map = map
            .into_iter()
            .filter_map(|(old, new_rel)| {
                let new_rel = new_rel.checked_sub(dropped as u64)?;
                Some((old, new_oldest + new_rel))
            })
            .collect();
        self.rows = out;
        self.start = 0;
        self.history = history;
        self.lines = lines;
        self.cols = cols;
        self.scrolled = new_oldest + history as u64;
        // A view scrolled back keeps the same text at its top: the row that
        // holds the start of the old top row. If that row is gone from
        // scrollback, the view shows the oldest row left. A view at the
        // bottom stays there.
        self.display_offset = match view_top_new {
            None => 0,
            Some(rel) => {
                let new_top = new_oldest + rel.saturating_sub(dropped as u64);
                (self.scrolled.saturating_sub(new_top) as usize).min(history)
            }
        };
        let cy = new_cursor.1.saturating_sub(dropped + history);
        let new_saved = new_saved.map(|(x, rel, pending)| {
            let abs = new_oldest + (rel as u64).saturating_sub(dropped as u64);
            (x.min(cols - 1), abs, pending)
        });
        (
            (new_cursor.0.min(cols - 1), cy.min(lines - 1), pending),
            map,
            tail,
            new_saved,
        )
    }
}

/// What [`Grid::resize_reflow`] returns: the cursor (col, line, pending
/// wrap), the map from old to new absolute lines, where the blank rows it
/// dropped stand (old absolute line of the first one, new absolute line),
/// and the saved cursor (col, absolute line, pending wrap).
pub(crate) type Reflowed = (
    (usize, usize, bool),
    Vec<(u64, u64)>,
    (u64, u64),
    Option<(usize, u64, bool)>,
);

/// A blank row of `cols` cells, reusing a spare row's storage if there is one.
fn fresh_row(spare: &mut Vec<Row>, cols: usize) -> Row {
    match spare.pop() {
        Some(row) => row.recycle(cols),
        None => Row::new(cols),
    }
}

/// Fewest blanks between the left and the right part of a prompt line for
/// it to count as filled up to the right edge: a single one is an ordinary
/// space between words.
const PROMPT_MIN_GAP: usize = 2;

/// A blank that may be added to or taken from the gap of a prompt line: a
/// space on the default background with nothing that would show (no
/// inverse, lines or side data) and no part in a wide character.
fn is_gap_cell(c: &Cell) -> bool {
    c.ch == ' '
        && c.bg.is_default()
        && c.extra == 0
        && !c.flags.intersects(
            Flags::INVERSE
                | Flags::UNDERLINE_MASK
                | Flags::STRIKE
                | Flags::OVERLINE
                | Flags::WIDE_MASK,
        )
}

/// A row filled up to its last column as a left part, a gap and a right
/// part: the gap is the longest run (the last of equally long ones) of at
/// least `PROMPT_MIN_GAP` identical gap cells with text on both sides.
/// Returns the cells of each: (left, gap, right).
fn prompt_split(cells: &[Cell]) -> Option<(usize, usize, usize)> {
    let n = cells.len();
    if n == 0 || is_gap_cell(&cells[n - 1]) {
        return None;
    }
    let mut best: Option<(usize, usize)> = None;
    let mut x = 0;
    while x < n {
        if !is_gap_cell(&cells[x]) {
            x += 1;
            continue;
        }
        let start = x;
        while x < n && cells[x] == cells[start] {
            x += 1;
        }
        let len = x - start;
        if start > 0 && x < n && len >= PROMPT_MIN_GAP && best.is_none_or(|b| len >= b.1) {
            best = Some((start, len));
        }
    }
    best.map(|(start, len)| (start, len, n - start - len))
}

/// The gap of a prompt line held in `rows` (one logical line) whose right
/// part is `right` cells: (first column, length) in columns of the line,
/// or `None` when the line no longer has that shape (rewritten since).
fn prompt_gap(rows: &[Row], right: usize) -> Option<(usize, usize)> {
    let mut cells: Vec<Cell> = Vec::new();
    for (k, row) in rows.iter().enumerate() {
        let len = if k + 1 < rows.len() {
            row.cells.len()
        } else {
            row.content_len()
        };
        cells.extend(
            row.cells[..len]
                .iter()
                .filter(|c| !c.flags.contains(Flags::LEADING_SPACER)),
        );
    }
    let n = cells.len();
    if right == 0 || n < right + 2 || is_gap_cell(&cells[n - 1]) {
        return None;
    }
    let end = n - right;
    let fill = cells[end - 1];
    if !is_gap_cell(&fill) || cells[end] == fill {
        return None;
    }
    let mut start = end - 1;
    while start > 0 && cells[start - 1] == fill {
        start -= 1;
    }
    (start > 0).then_some((start, end - start))
}

/// Lays cells of one logical line out into rows of a new width.
struct Rewrapper<'a> {
    cols: usize,
    out: &'a mut Vec<Row>,
    spare: &'a mut Vec<Row>,
    row: Row,
    x: usize,
    mark: SemanticMark,
    /// The line's `prompt_right`, for its first row.
    prompt_right: u16,
    started: bool,
}

impl<'a> Rewrapper<'a> {
    fn new(cols: usize, out: &'a mut Vec<Row>, spare: &'a mut Vec<Row>) -> Self {
        Rewrapper {
            cols,
            out,
            row: fresh_row(spare, cols),
            spare,
            x: 0,
            mark: SemanticMark::None,
            prompt_right: 0,
            started: false,
        }
    }

    /// Relative logical index (in `out`) of the row the next cell goes to.
    /// A full row, the line's first one included, sends it to the next row.
    fn position_abs(&self) -> u64 {
        self.out.len() as u64 + u64::from(self.x >= self.cols)
    }

    /// Where a cursor on cell `x` of `row` lands when that cell is pushed
    /// next: (col, logical row).
    fn place_on(&self, row: &Row, x: usize) -> (usize, usize) {
        if row.cells[x].flags.contains(Flags::WIDE_SPACER) && self.x > 0 {
            // The spacer is re-created right after its wide character,
            // which was just pushed: the cursor stays on that right half.
            (self.x - 1, self.out.len())
        } else {
            self.next_position(&row.cells[x])
        }
    }

    /// Where `cell` will land if pushed next: (col, logical row).
    fn next_position(&self, cell: &Cell) -> (usize, usize) {
        let wide = cell.flags.contains(Flags::WIDE) && self.cols >= 2;
        if self.x >= self.cols || (wide && self.x + 1 >= self.cols) {
            (0, self.out.len() + 1)
        } else {
            (self.x, self.out.len())
        }
    }

    fn wrap(&mut self) {
        let mut row = std::mem::replace(&mut self.row, fresh_row(self.spare, self.cols));
        row.wrapped = true;
        if !self.started {
            row.mark = self.mark;
            row.prompt_right = self.prompt_right;
            self.started = true;
        }
        self.out.push(row);
        self.x = 0;
    }

    fn push(&mut self, src: &Row, cell: &Cell) {
        if cell.flags.contains(Flags::WIDE_SPACER) {
            // Re-created after its wide character.
            return;
        }
        if cell.flags.contains(Flags::LEADING_SPACER) {
            return;
        }
        let mut c = *cell;
        let wide = c.flags.contains(Flags::WIDE);
        if wide && self.cols < 2 {
            // A double-width character cannot be shown in one column.
            c = Cell::blank_with_bg(c.bg);
        }
        let wide = c.flags.contains(Flags::WIDE);
        if self.x >= self.cols {
            self.wrap();
        }
        if wide && self.x + 1 >= self.cols {
            let mut lead = Cell::blank_with_bg(Cell::BLANK.bg);
            lead.flags = Flags::LEADING_SPACER;
            self.row.cells[self.x] = lead;
            self.row.touch(self.x, self.x + 1);
            self.wrap();
        }
        c.extra = self.row.import_extra(src, cell);
        self.row.cells[self.x] = c;
        self.x += 1;
        if wide {
            // The spacer carries the character's attributes, like one
            // written by printing.
            self.row.cells[self.x] = Cell {
                ch: ' ',
                flags: Flags::WIDE_SPACER | (c.flags & Flags::SGR_MASK),
                ..c
            };
            self.x += 1;
        }
        self.row.touch(0, self.x);
    }

    fn finish(mut self) {
        if !self.started {
            self.row.mark = self.mark;
            self.row.prompt_right = self.prompt_right;
        }
        self.row.wrapped = false;
        self.out.push(self.row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(g: &mut Grid, y: usize, s: &str) {
        let row = g.row_mut(y);
        for (x, ch) in s.chars().enumerate() {
            row.cells[x].ch = ch;
        }
        row.touch(0, s.chars().count());
    }

    fn text(g: &Grid, y: usize) -> String {
        let r = g.row(y);
        r.cells[..r.content_len()].iter().map(|c| c.ch).collect()
    }

    #[test]
    fn scroll_into_history_and_recycle() {
        let mut g = Grid::new(4, 2, 2);
        for i in 0..5 {
            put(&mut g, 1, &format!("{i}"));
            g.scroll_up(0, 2, 1, Cell::BLANK, true);
        }
        assert_eq!(g.history(), 2);
        assert_eq!(g.scrolled(), 5);
        assert_eq!(text(&g, 0), "4");
        assert_eq!(text(&g, 1), "");
        assert_eq!(g.row_abs(g.oldest_abs()).map(|r| r.cells[0].ch), Some('2'));
        assert!(g.row_abs(g.oldest_abs() - 1).is_none());
    }

    #[test]
    fn region_scroll_keeps_fixed_rows() {
        let mut g = Grid::new(3, 4, 10);
        for y in 0..4 {
            put(&mut g, y, &format!("{y}"));
        }
        g.scroll_up(0, 3, 1, Cell::BLANK, true);
        assert_eq!(g.history(), 1);
        assert_eq!(text(&g, 0), "1");
        assert_eq!(text(&g, 1), "2");
        assert_eq!(text(&g, 2), "");
        assert_eq!(text(&g, 3), "3");
        g.scroll_down(1, 4, 2, Cell::BLANK);
        assert_eq!(text(&g, 0), "1");
        assert_eq!(text(&g, 1), "");
        assert_eq!(text(&g, 2), "");
        assert_eq!(text(&g, 3), "2");
    }

    #[test]
    fn reflow_rewraps() {
        let mut g = Grid::new(4, 3, 10);
        put(&mut g, 0, "abcd");
        g.row_mut(0).wrapped = true;
        put(&mut g, 1, "ef");
        let (cur, ..) = g.resize_reflow(6, 3, (2, 1), None, false);
        assert_eq!(text(&g, 0), "abcdef");
        assert!(!g.row(0).is_wrapped());
        assert_eq!(cur, (5, 0, true));
        let (cur, ..) = g.resize_reflow(3, 3, (cur.0, cur.1), None, false);
        assert_eq!(text(&g, 0), "abc");
        assert_eq!(text(&g, 1), "def");
        assert!(g.row(0).is_wrapped());
        assert_eq!(cur, (2, 1, false));
    }

    #[test]
    fn reflow_reuses_row_storage() {
        let mut g = Grid::new(10, 3, 100);
        for i in 0..60 {
            put(&mut g, 2, &format!("line {i} xx"));
            g.scroll_up(0, 3, 1, Cell::BLANK, true);
        }
        let old: std::collections::HashSet<*const Cell> = (0..g.history() + g.lines())
            .map(|i| g.row_logical(i).cells.as_ptr())
            .collect();
        g.resize_reflow(8, 3, (0, 2), None, false);
        let (rows, cols) = (g.history() + g.lines(), g.cols());
        let reused = (0..rows)
            .filter(|&i| old.contains(&g.row_logical(i).cells.as_ptr()))
            .count();
        // Lines that wrap into two rows need one new row each; every other
        // row is an old one with its cells cleared and rewritten.
        assert!(reused * 2 >= rows, "{reused} of {rows} rows reused");
        for i in 0..rows {
            let row = g.row_logical(i);
            assert_eq!(row.cells.len(), cols);
            assert!(
                row.cells[row.content_len()..]
                    .iter()
                    .all(|c| *c == Cell::BLANK)
            );
        }
        // The text survives: the newest lines, each rejoined from its rows.
        let mut lines = vec![String::new()];
        for i in 0..rows {
            let row = g.row_logical(i);
            let len = if row.is_wrapped() {
                cols
            } else {
                row.content_len()
            };
            lines
                .last_mut()
                .unwrap()
                .extend(row.cells[..len].iter().map(|c| c.ch));
            if !row.is_wrapped() {
                lines.push(String::new());
            }
        }
        let text: Vec<&str> = lines
            .iter()
            .map(String::as_str)
            .filter(|l| !l.is_empty())
            .collect();
        assert_eq!(text.last(), Some(&"line 59 xx"));
    }

    #[test]
    fn wider_rows_take_no_more_room_than_they_need() {
        let mut g = Grid::new(134, 38, 1000);
        for i in 0..1000 {
            put(&mut g, 37, &format!("line {i}"));
            g.scroll_up(0, 38, 1, Cell::BLANK, true);
        }
        let room = |g: &Grid| -> usize {
            (0..g.history() + g.lines())
                .map(|i| g.row_logical(i).cells.capacity())
                .sum()
        };
        g.resize_reflow(144, 38, (0, 37), None, false);
        let rows = g.history() + g.lines();
        assert!(rows > 1000);
        assert_eq!(room(&g), rows * 144);
        g.resize_plain(150, 38, 37, false);
        assert_eq!(room(&g), rows * 150);
    }

    #[test]
    fn resize_to_one_by_one() {
        let mut g = Grid::new(10, 5, 10);
        put(&mut g, 4, "hello");
        let (cur, ..) = g.resize_reflow(1, 1, (3, 4), None, false);
        assert_eq!(g.cols(), 1);
        assert_eq!(g.lines(), 1);
        assert_eq!((cur.0, cur.1), (0, 0));
        g.resize_plain(1, 1, 0, false);
        g.resize_plain(5, 3, 0, false);
        assert_eq!(g.lines(), 3);
    }
}
