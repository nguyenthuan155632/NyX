//! Printing characters into the grid: the hottest code in the crate.

use crate::cell::{Cell, CellExtra, Flags};
use crate::grid::Row;
use crate::modes::TermMode;
use crate::unicode;

use super::{Pen, Terminal};

/// Side-storage value for cells printed with `pen` on `row`.
#[inline]
fn pen_extra(row: &mut Row, pen: &Pen) -> u16 {
    if pen.generation == 0 {
        return 0;
    }
    if row.pen_gen == pen.generation {
        return row.pen_extra;
    }
    let idx = row.add_extra(CellExtra {
        zerowidth: Vec::new(),
        hyperlink: pen.link.clone(),
        underline_color: pen.underline_color,
    });
    row.pen_gen = pen.generation;
    row.pen_extra = idx;
    idx
}

/// Turn the first half of a wide character back into a blank. Colours,
/// attributes and the hyperlink stay; attached marks go with the glyph.
#[inline]
pub(super) fn clear_wide(row: &mut Row, x: usize) {
    let cell = row.cells[x];
    row.cells[x].flags.remove(Flags::WIDE);
    row.cells[x].ch = ' ';
    if let Some(e) = row.extra(&cell)
        && !e.zerowidth.is_empty()
    {
        let keep = CellExtra {
            zerowidth: Vec::new(),
            ..e.clone()
        };
        row.cells[x].extra = if keep.hyperlink.is_none() && keep.underline_color.is_none() {
            0
        } else {
            row.add_extra(keep)
        };
    }
}

impl Terminal {
    /// Before overwriting columns `x..end` of screen line `y`, undo wide
    /// characters that the write would cut in half.
    #[inline(always)]
    fn fix_wide_edges(&mut self, y: usize, x: usize, end: usize) {
        let row = self.screens[self.active & 1].grid.row(y);
        let first = row.cells[x].flags;
        let last = row.cells[end - 1].flags;
        let second_cell = if x == 0 && end >= 2 {
            row.cells[1].flags
        } else {
            Flags(0)
        };
        if (first | last | second_cell).intersects(Flags::WIDE | Flags::WIDE_SPACER) {
            self.fix_wide_edges_slow(y, x, end, first, last, second_cell);
        }
    }

    #[inline(never)]
    fn fix_wide_edges_slow(
        &mut self,
        y: usize,
        x: usize,
        end: usize,
        first: Flags,
        last: Flags,
        second_cell: Flags,
    ) {
        let cols = self.cols;
        let scr = &mut self.screens[self.active & 1];
        let row = scr.grid.row_mut(y);
        if first.contains(Flags::WIDE_SPACER) && x > 0 {
            clear_wide(row, x - 1);
        }
        // Compatibility: a wide character left alone in the last column (only
        // possible with `edits_keep_wide_halves`) is treated like a spacer.
        if first.contains(Flags::WIDE)
            && x == cols - 1
            && x > 0
            && self.config.quirks.edits_keep_wide_halves
        {
            clear_wide(row, x - 1);
        }
        if last.contains(Flags::WIDE) && end < cols {
            row.cells[end].flags.remove(Flags::WIDE_SPACER);
        }
        // A wide character at the start of a row may have left a leading
        // spacer at the end of the row above; it no longer applies. (The
        // second cell of a wide write counts too unless it was the spacer
        // of the first.)
        let second = !first.contains(Flags::WIDE)
            && second_cell.intersects(Flags::WIDE | Flags::WIDE_SPACER);
        if (x <= 1 && first.intersects(Flags::WIDE | Flags::WIDE_SPACER)) || second {
            if y > 0 {
                let above = scr.grid.row_mut(y - 1);
                above.cells[cols - 1].flags.remove(Flags::LEADING_SPACER);
            } else if scr.grid.history() > 0 {
                let i = scr.grid.history() - 1;
                scr.grid.logical_mut(i).cells[cols - 1]
                    .flags
                    .remove(Flags::LEADING_SPACER);
            }
        }
    }

    /// The selection is dropped when text is written over its lines.
    #[inline]
    pub(crate) fn touch_selection(&mut self, y: usize) {
        if let Some(sel) = &self.selection {
            let abs = self.scr().grid.scrolled() + y as u64;
            if sel.intersects_lines(abs, abs) {
                self.selection = None;
                self.full_damage = true;
            }
        }
    }

    /// Move to the start of the next line after a soft wrap.
    #[inline]
    pub(crate) fn wrap_line(&mut self) {
        let (x, y) = (self.scr().cursor.x, self.scr().cursor.y);
        // Compatibility: a pending wrap kept through a resize can sit before
        // the last column; the previous engine then marks that cell, not the row end.
        if x + 1 >= self.cols || !self.config.quirks.resize_lines_first {
            self.scr_mut().grid.row_mut(y).wrapped = true;
        }
        self.index_raw();
        let c = &mut self.scr_mut().cursor;
        c.x = 0;
        c.pending_wrap = false;
    }

    /// Write a run of printable ASCII.
    pub(crate) fn print_ascii_run(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if !self.scr().cursor.charsets.is_plain() || self.mode.contains(TermMode::INSERT) {
            for &b in bytes {
                self.print_char(b as char);
            }
            return;
        }
        self.last_char = Some(bytes[bytes.len() - 1] as char);
        let cols = self.cols;
        let autowrap = self.mode.contains(TermMode::LINE_WRAP);
        let mut s = bytes;
        while !s.is_empty() {
            if self.scr().cursor.pending_wrap && autowrap {
                self.wrap_line();
            }
            let (x, y) = {
                let c = &self.scr().cursor;
                (c.x, c.y)
            };
            let avail = cols - x;
            if !autowrap && s.len() > avail {
                // Without autowrap everything past the margin lands on the
                // last column; only the final character survives there.
                if avail > 1 {
                    self.write_ascii(x, y, &s[..avail - 1]);
                }
                self.write_ascii(cols - 1, y, &s[s.len() - 1..]);
                let c = &mut self.scr_mut().cursor;
                c.x = cols - 1;
                c.pending_wrap = true;
                return;
            }
            let n = s.len().min(avail);
            self.write_ascii(x, y, &s[..n]);
            s = &s[n..];
            let c = &mut self.scr_mut().cursor;
            if x + n == cols {
                c.x = cols - 1;
                c.pending_wrap = true;
            } else {
                c.x = x + n;
            }
        }
    }

    /// Store ASCII bytes at columns `x..x + bytes.len()` of line `y`.
    #[inline]
    fn write_ascii(&mut self, x: usize, y: usize, bytes: &[u8]) {
        let end = x + bytes.len();
        // Compatibility: with lone wide halves about (only possible with
        // `edits_keep_wide_halves`) every cell is repaired on its own, in
        // order, the way the previous engine does.
        let per_cell = self.config.quirks.edits_keep_wide_halves
            && end - x >= 2
            && self.scr().grid.row(y).cells[x..end]
                .iter()
                .any(|c| c.flags.intersects(Flags::WIDE | Flags::WIDE_SPACER));
        if per_cell {
            for (i, &b) in bytes.iter().enumerate() {
                self.write_ascii(x + i, y, &[b]);
            }
            return;
        }
        self.fix_wide_edges(y, x, end);
        let active = self.active & 1;
        let scr = &mut self.screens[active];
        let row = scr.grid.row_mut(y);
        let pen = &scr.cursor.pen;
        let template = Cell {
            ch: ' ',
            fg: pen.fg,
            bg: pen.bg,
            flags: pen.flags,
            extra: pen_extra(row, pen),
        };
        for (cell, &b) in row.cells[x..end].iter_mut().zip(bytes) {
            *cell = Cell {
                ch: b as char,
                ..template
            };
        }
        row.touch(x, end);
        if end == self.cols && self.config.quirks.last_column_write_clears_wrap {
            row.wrapped = false;
        }
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }

    /// Print characters of any width.
    ///
    /// The common case (plain charsets, autowrap, no insert mode) writes
    /// whole row segments at once: widths are looked up in one pass, wide
    /// character repair and bookkeeping happen once per segment. Anything
    /// unusual (zero-width marks, a wide character that does not fit,
    /// compatibility quirks) goes through `print_char`.
    pub(crate) fn print_chars(&mut self, chars: &[char]) {
        let fast = self.mode.contains(TermMode::LINE_WRAP)
            && !self.mode.contains(TermMode::INSERT)
            && self.scr().cursor.charsets.is_plain()
            && !self.config.quirks.edits_keep_wide_halves
            && self.cols >= 2;
        if !fast {
            for &c in chars {
                self.print_char(c);
            }
            return;
        }
        let cols = self.cols;
        let mut widths = [0u8; 128];
        let mut rest = chars;
        while !rest.is_empty() {
            // The pictograph after a ZWJ may join the cell before it.
            if self.last_char == Some(ZWJ) {
                self.print_char(rest[0]);
                rest = &rest[1..];
                continue;
            }
            if self.scr().cursor.pending_wrap {
                // A mark arriving with the wrap pending belongs to the last
                // character of this row; only printable text wraps.
                if unicode::print_width(rest[0]) == 0 {
                    self.print_char(rest[0]);
                    rest = &rest[1..];
                    continue;
                }
                self.wrap_line();
            }
            let (x0, y) = {
                let c = &self.scr().cursor;
                (c.x, c.y)
            };
            // How many characters fit in this row as one segment?
            let mut x = x0;
            let mut n = 0;
            let limit = rest.len().min(widths.len());
            while n < limit {
                // Characters that may join the one before them read as
                // zero-width here, so they end the segment like marks.
                let w = unicode::print_width(rest[n]);
                if w == 0 || x + w as usize > cols {
                    break;
                }
                widths[n] = w;
                x += w as usize;
                n += 1;
                if x == cols {
                    break;
                }
            }
            if n == 0 {
                // A zero-width mark, a wide character at the margin or a
                // character that may join the one before it.
                self.print_char(rest[0]);
                rest = &rest[1..];
                continue;
            }
            self.fix_wide_edges(y, x0, x);
            let scr = &mut self.screens[self.active & 1];
            let row = scr.grid.row_mut(y);
            let pen = &scr.cursor.pen;
            let extra = pen_extra(row, pen);
            let base = Cell {
                ch: ' ',
                fg: pen.fg,
                bg: pen.bg,
                flags: pen.flags,
                extra,
            };
            let mut wide = base;
            wide.flags.insert(Flags::WIDE);
            let mut spacer = base;
            spacer.flags.insert(Flags::WIDE_SPACER);
            let cells = &mut row.cells[..cols];
            let mut cx = x0;
            for (&c, &w) in rest[..n].iter().zip(&widths[..n]) {
                if w == 1 {
                    cells[cx] = Cell { ch: c, ..base };
                    cx += 1;
                } else {
                    cells[cx] = Cell { ch: c, ..wide };
                    cells[cx + 1] = spacer;
                    cx += 2;
                }
            }
            row.touch(x0, x);
            if x == cols && self.config.quirks.last_column_write_clears_wrap {
                row.wrapped = false;
            }
            self.last_char = Some(rest[n - 1]);
            self.damage_line(y);
            if self.selection.is_some() {
                self.touch_selection(y);
            }
            let cur = &mut self.scr_mut().cursor;
            if x == cols {
                cur.x = cols - 1;
                cur.pending_wrap = true;
            } else {
                cur.x = x;
            }
            rest = &rest[n..];
        }
    }

    /// Print one character.
    // Rare on the fast path; kept out of it so that stays compact.
    #[inline(never)]
    pub(crate) fn print_char(&mut self, c: char) {
        // REP replays the character as received, through the charset in
        // effect when it repeats.
        let after_zwj = self.last_char == Some(ZWJ);
        self.last_char = Some(c);
        let c = {
            let cs = &mut self.scr_mut().cursor.charsets;
            if cs.is_plain() { c } else { cs.map(c) }
        };
        let width = unicode::width(c) as usize;
        if width == 0 {
            self.attach_zerowidth(c);
            return;
        }
        if !self.config.quirks.per_codepoint_width
            && (after_zwj || unicode::may_join_previous(c))
            && self.join_previous(c, after_zwj)
        {
            return;
        }
        let cols = self.cols;
        let autowrap = self.mode.contains(TermMode::LINE_WRAP);
        if self.scr().cursor.pending_wrap && autowrap {
            self.wrap_line();
        }
        let width = if width == 2 && cols < 2 { 1 } else { width };
        let (mut x, mut y) = {
            let c = &self.scr().cursor;
            (c.x, c.y)
        };
        if width == 2 && x + 1 >= cols {
            if !autowrap {
                // Nowhere to put it.
                self.scr_mut().cursor.pending_wrap = true;
                return;
            }
            // Leave a marked blank and move the character to the next row.
            self.fix_wide_edges(y, x, x + 1);
            let scr = &mut self.screens[self.active & 1];
            let row = scr.grid.row_mut(y);
            let pen = &scr.cursor.pen;
            let extra = pen_extra(row, pen);
            row.cells[x] = Cell {
                ch: ' ',
                fg: pen.fg,
                bg: pen.bg,
                flags: pen.flags | Flags::LEADING_SPACER,
                extra,
            };
            row.touch(x, x + 1);
            self.damage_line(y);
            self.wrap_line();
            x = 0;
            y = self.scr().cursor.y;
        }
        if self.mode.contains(TermMode::INSERT) && x + width < cols {
            let keep_halves = self.config.quirks.edits_keep_wide_halves;
            if keep_halves {
                self.fix_wide_edges(y, x, x + 1);
            }
            let quirk = self.config.quirks.last_column_write_clears_wrap;
            let row = self.scr_mut().grid.row_mut(y);
            if quirk {
                row.wrapped = false;
            }
            // Inserting inside a wide character splits it: it becomes two
            // blanks. A wide character at the cursor just moves right.
            if !keep_halves && x > 0 && row.cells[x].flags.contains(Flags::WIDE_SPACER) {
                clear_wide(row, x - 1);
                row.cells[x].flags.remove(Flags::WIDE_SPACER);
                row.cells[x].ch = ' ';
            }
            row.cells[x..].rotate_right(width);
            if !keep_halves {
                // The cells rotated round from the margin are about to be
                // overwritten; blank them so the repair below does not
                // mistake them for halves of the neighbouring characters.
                row.cells[x..x + width].fill(Cell::BLANK);
            }
            // Whatever was pushed past the margin is gone; a wide character
            // cut there becomes a blank.
            if row.cells[cols - 1].flags.contains(Flags::WIDE) {
                clear_wide(row, cols - 1);
            }
            row.touch(x, cols);
        }
        let end = x + width;
        // Compatibility: with lone wide halves about, the two cells of a wide
        // character are repaired one after the other (see `write_ascii`).
        let per_cell = width == 2 && self.config.quirks.edits_keep_wide_halves;
        self.fix_wide_edges(y, x, if per_cell { x + 1 } else { end });
        let scr = &mut self.screens[self.active & 1];
        let row = scr.grid.row_mut(y);
        let pen = &scr.cursor.pen;
        let extra = pen_extra(row, pen);
        let cell = Cell {
            ch: c,
            fg: pen.fg,
            bg: pen.bg,
            flags: if width == 2 {
                pen.flags | Flags::WIDE
            } else {
                pen.flags
            },
            extra,
        };
        row.cells[x] = cell;
        if width == 2 {
            if per_cell {
                self.fix_wide_edges(y, x + 1, x + 2);
            }
            let row = self.screens[self.active & 1].grid.row_mut(y);
            let mut flags = cell.flags;
            flags.remove(Flags::WIDE);
            flags.insert(Flags::WIDE_SPACER);
            row.cells[x + 1] = Cell {
                ch: ' ',
                flags,
                ..cell
            };
        }
        let scr = &mut self.screens[self.active & 1];
        let row = scr.grid.row_mut(y);
        row.touch(x, end);
        if end == cols && self.config.quirks.last_column_write_clears_wrap {
            row.wrapped = false;
        }
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
        let cur = &mut self.scr_mut().cursor;
        if end < cols {
            cur.x = end;
        } else {
            cur.x = cols - 1;
            cur.pending_wrap = true;
        }
    }

    /// The cell holding the character printed just before the cursor, if
    /// the cursor is not at the start of its line.
    fn previous_cell(&self) -> Option<(usize, usize)> {
        let cur = &self.scr().cursor;
        let (mut x, y) = (cur.x, cur.y);
        if !cur.pending_wrap {
            x = x.checked_sub(1)?;
        }
        if self.scr().grid.row(y).cells[x]
            .flags
            .contains(Flags::WIDE_SPACER)
        {
            x = x.checked_sub(1)?;
        }
        Some((x, y))
    }

    /// Extend the emoji sequence before the cursor with `c`, a character
    /// that has a width of its own: an emoji modifier after a pictograph, a
    /// regional indicator completing a flag, or a pictograph following a
    /// ZWJ that follows a pictograph. The cell keeps the whole sequence and
    /// becomes two cells wide. Returns false when `c` does not join.
    #[cold]
    #[inline(never)]
    fn join_previous(&mut self, c: char, after_zwj: bool) -> bool {
        let Some((x, y)) = self.previous_cell() else {
            return false;
        };
        let row = self.scr().grid.row(y);
        let cell = row.cells[x];
        let marks = row.zerowidth(x);
        let tail = marks.last().copied().unwrap_or(cell.ch);
        let joins = if unicode::is_emoji_modifier(c) {
            unicode::is_extended_pictographic(tail)
        } else if unicode::is_regional_indicator(c) {
            unicode::is_regional_indicator(cell.ch) && marks.is_empty()
        } else {
            after_zwj
                && tail == ZWJ
                && unicode::is_extended_pictographic(c)
                && unicode::is_extended_pictographic(cell.ch)
        };
        if !joins {
            return false;
        }
        if self.push_mark(x, y, c) && !cell.flags.contains(Flags::WIDE) {
            self.widen(x, y);
        }
        true
    }

    /// Attach a zero-width character to the cell before the cursor.
    fn attach_zerowidth(&mut self, c: char) {
        let scr = &mut self.screens[self.active & 1];
        let (mut x, y) = (scr.cursor.x, scr.cursor.y);
        if !scr.cursor.pending_wrap {
            x = x.saturating_sub(1);
        }
        let row = scr.grid.row_mut(y);
        if row.cells[x].flags.contains(Flags::WIDE_SPACER) {
            x = x.saturating_sub(1);
        }
        if self.push_mark(x, y, c) && c == EMOJI_SELECTOR && !self.config.quirks.per_codepoint_width
        {
            self.emoji_selector(x, y);
        }
    }

    /// U+FE0F was just attached to cell `x` of line `y`: it asks for the
    /// emoji form of a text-default character, which is two cells wide.
    #[cold]
    #[inline(never)]
    fn emoji_selector(&mut self, x: usize, y: usize) {
        let row = self.scr().grid.row(y);
        let cell = &row.cells[x];
        let wants = !cell.flags.intersects(Flags::WIDE_MASK)
            && row.zerowidth(x) == [EMOJI_SELECTOR]
            && (unicode::is_extended_pictographic(cell.ch)
                || matches!(cell.ch, '0'..='9' | '#' | '*'));
        if wants && self.previous_cell() == Some((x, y)) {
            self.widen(x, y);
        }
    }

    /// Append `c` to the marks of cell `x` on line `y`; false if the cell
    /// already holds as many as it may.
    #[inline]
    fn push_mark(&mut self, x: usize, y: usize, c: char) -> bool {
        let row = self.screens[self.active & 1].grid.row_mut(y);
        let cell = row.cells[x];
        let mut extra = row.extra(&cell).cloned().unwrap_or_default();
        // Bound the side storage a hostile stream of marks can create.
        if extra.zerowidth.len() >= 32 {
            return false;
        }
        extra.zerowidth.push(c);
        let idx = row.add_extra(extra);
        row.cells[x].extra = idx;
        row.touch(x, x + 1);
        self.damage_line(y);
        true
    }

    /// Make the narrow cell `x` of line `y`, the one just printed, two
    /// cells wide. In the last column it moves to the next line the way a
    /// wide character that does not fit does.
    #[cold]
    #[inline(never)]
    fn widen(&mut self, x: usize, y: usize) {
        let cols = self.cols;
        if cols < 2 {
            return;
        }
        if x + 1 < cols {
            self.fix_wide_edges(y, x + 1, x + 2);
            let scr = &mut self.screens[self.active & 1];
            let row = scr.grid.row_mut(y);
            make_wide(row, x);
            row.touch(x, x + 2);
            let cur = &mut scr.cursor;
            if !cur.pending_wrap && cur.y == y && cur.x == x + 1 {
                if x + 2 < cols {
                    cur.x = x + 2;
                } else {
                    cur.x = cols - 1;
                    cur.pending_wrap = true;
                }
            }
        } else {
            let pending = self.scr().cursor.pending_wrap;
            if !pending || !self.mode.contains(TermMode::LINE_WRAP) {
                // Nowhere to put the second half; it stays narrow.
                return;
            }
            let row = self.screens[self.active & 1].grid.row_mut(y);
            let cell = row.cells[x];
            let extra = row.extra(&cell).cloned();
            let blank_extra = extra_without_marks(row, &cell);
            row.cells[x] = Cell {
                ch: ' ',
                flags: Flags((cell.flags.0 & Flags::SGR_MASK.0) | Flags::LEADING_SPACER.0),
                extra: blank_extra,
                ..cell
            };
            row.touch(x, x + 1);
            self.damage_line(y);
            self.wrap_line();
            let y = self.scr().cursor.y;
            self.fix_wide_edges(y, 0, 2);
            let scr = &mut self.screens[self.active & 1];
            let row = scr.grid.row_mut(y);
            let idx = extra.map_or(0, |e| row.add_extra(e));
            row.cells[0] = Cell { extra: idx, ..cell };
            make_wide(row, 0);
            row.touch(0, 2);
            let cur = &mut scr.cursor;
            if cols > 2 {
                cur.x = 2;
            } else {
                cur.x = cols - 1;
                cur.pending_wrap = true;
            }
        }
        self.damage_line(y);
        if self.selection.is_some() {
            self.touch_selection(y);
        }
    }
}

const ZWJ: char = '\u{200D}';
const EMOJI_SELECTOR: char = '\u{FE0F}';

/// Side-storage value for a copy of `cell` without its marks.
fn extra_without_marks(row: &mut Row, cell: &Cell) -> u16 {
    match row.extra(cell) {
        None => 0,
        Some(e) if e.zerowidth.is_empty() => cell.extra,
        Some(e) if e.hyperlink.is_none() && e.underline_color.is_none() => 0,
        Some(e) => {
            let keep = CellExtra {
                zerowidth: Vec::new(),
                ..e.clone()
            };
            row.add_extra(keep)
        }
    }
}

/// Turn narrow cell `x` into the first half of a wide character and the
/// cell after it into its spacer, which keeps the attributes and hyperlink.
fn make_wide(row: &mut Row, x: usize) {
    let first = row.cells[x];
    let spacer_extra = extra_without_marks(row, &first);
    let cell = &mut row.cells[x];
    cell.flags.insert(Flags::WIDE);
    let mut flags = cell.flags;
    flags.remove(Flags::WIDE);
    flags.insert(Flags::WIDE_SPACER);
    row.cells[x + 1] = Cell {
        ch: ' ',
        flags,
        extra: spacer_extra,
        ..row.cells[x]
    };
}
