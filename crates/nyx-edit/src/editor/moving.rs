use super::*;

impl Editor {
    // ----- moving ------------------------------------------------------------

    pub(super) fn left(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let (line, byte) = self.line_byte(pos);
        if byte == 0 {
            return pos - 1;
        }
        self.pos_of(line, text::prev_boundary_in(text::line_slice(&self.doc.rope, line), byte))
    }

    pub(super) fn right(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        if pos >= rope.len_chars() {
            return rope.len_chars();
        }
        let (line, byte) = self.line_byte(pos);
        let s = text::line_slice(rope, line);
        if byte >= s.len_bytes() {
            return pos + 1;
        }
        self.pos_of(line, text::next_boundary_in(s, byte))
    }

    /// The start of the word before `pos` (Option+Left). Steps go by
    /// grapheme, a cluster counting as its base character.
    pub(super) fn word_left(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let mut p = pos;
        let mut in_word = false;
        loop {
            let (line, mut byte) = self.line_byte(p);
            let start = rope.line_to_char(line);
            let s = text::line_slice(rope, line);
            while byte > 0 {
                let prev = text::prev_boundary_in(s, byte);
                let word = text::grapheme_class(&text::window(s, prev..byte)) == Class::Word;
                if in_word && !word {
                    return self.pos_of(line, byte);
                }
                in_word |= word;
                byte = prev;
            }
            if in_word || start == 0 {
                return start;
            }
            // The line break before this line is a space.
            p = start - 1;
        }
    }

    /// The end of the word after `pos` (Option+Right).
    pub(super) fn word_right(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let len = rope.len_chars();
        let mut p = pos;
        let mut in_word = false;
        loop {
            if p >= len {
                return len;
            }
            let (line, mut byte) = self.line_byte(p);
            let s = text::line_slice(rope, line);
            while byte < s.len_bytes() {
                let next = text::next_boundary_in(s, byte);
                let word = text::grapheme_class(&text::window(s, byte..next)) == Class::Word;
                if in_word && !word {
                    return self.pos_of(line, byte);
                }
                in_word |= word;
                byte = next;
            }
            let end = text::line_end(rope, line);
            if in_word {
                return end;
            }
            p = end + 1;
        }
    }

    /// The first non-blank of the line, or its start when already there.
    fn smart_home(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let start = rope.line_to_char(line);
        let s = text::line_slice(rope, line);
        let indent = s.chars().take_while(|c| BLANK.contains(c)).count();
        if pos == start + indent || indent == s.len_chars() { start } else { start + indent }
    }

    /// The end of `pos`'s line, before a CR that ends it (part of its
    /// line break, in a file whose breaks are mostly LF).
    fn line_end_of(&self, pos: usize) -> usize {
        self.before_cr(text::line_end(&self.doc.rope, self.doc.rope.char_to_line(pos)))
    }

    /// `pos`, or the place before a CR that ends its line when `pos` is
    /// that line's end.
    fn before_cr(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        if pos > rope.line_to_char(line) && pos == text::line_end(rope, line) && rope.char(pos - 1) == '\r' {
            pos - 1
        } else {
            pos
        }
    }

    /// Home: the start of a wrapped row, then of the line's text.
    pub(super) fn home(&self, pos: usize) -> usize {
        let (line, row, _) = self.visual(pos);
        if row > 0 {
            let start = self.pos_at(line, row, 0);
            if pos != start {
                return start;
            }
        }
        self.smart_home(pos)
    }

    /// End: the end of a wrapped row, then of the line.
    pub(super) fn end(&self, pos: usize) -> usize {
        let (line, row, _) = self.visual(pos);
        let end = self.before_cr(self.pos_at(line, row, usize::MAX));
        if pos != end { end } else { self.line_end_of(pos) }
    }

    /// The line's start, or the end of the line before when already there.
    pub(super) fn line_start_or_join(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let start = rope.line_to_char(rope.char_to_line(pos));
        if pos == start { pos.saturating_sub(1) } else { start }
    }

    pub(super) fn line_end_or_join(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let end = self.line_end_of(pos);
        let full = text::line_end(rope, rope.char_to_line(pos));
        if pos >= end { (full + 1).min(rope.len_chars()) } else { end }
    }

    /// The next (or previous) blank line, or the end of the text.
    pub(super) fn paragraph(&self, pos: usize, down: bool) -> usize {
        let rope = &self.doc.rope;
        let blank = |l: usize| text::line_slice(rope, l).chars().all(char::is_whitespace);
        let mut line = rope.char_to_line(pos);
        let last = rope.len_lines() - 1;
        if down {
            while line < last && blank(line) {
                line += 1;
            }
            while line < last && !blank(line) {
                line += 1;
            }
            if line == last && !blank(line) { rope.len_chars() } else { rope.line_to_char(line) }
        } else {
            while line > 0 && blank(line) {
                line -= 1;
            }
            while line > 0 && !blank(line) {
                line -= 1;
            }
            rope.line_to_char(line)
        }
    }

    /// Moves the head to `to(pos)`, extending the selection with Shift.
    pub(super) fn move_to(&mut self, extend: bool, to: impl Fn(&Self, usize) -> usize) {
        let head = to(self, self.sel.head);
        self.place(head, extend);
        self.goal = None;
    }

    /// Left and Right: without Shift a selection collapses to its start
    /// (`to_start`) or end instead.
    pub(super) fn move_h(&mut self, extend: bool, to: impl Fn(&Self, usize) -> usize, to_start: bool) {
        if !extend && !self.sel.is_empty() {
            let r = self.sel.range();
            self.place(if to_start { r.start } else { r.end }, false);
            self.goal = None;
            return;
        }
        self.move_to(extend, to);
    }

    /// Up and Down: by row, wrapped rows too, keeping the column.
    pub(super) fn move_v(&mut self, extend: bool, dir: isize) {
        let (line, row, x) = self.visual(self.sel.head);
        let goal = self.goal.unwrap_or(x);
        let last = self.doc.rope.len_lines() - 1;
        let head = if dir < 0 && line == 0 && row == 0 {
            0
        } else if dir > 0 && line == last && row + 1 == self.rows_of(last) {
            self.doc.rope.len_chars()
        } else {
            let ((line, row), _) = self.step((line, row), dir);
            self.pos_at(line, row, goal)
        };
        self.place(head, extend);
        self.goal = Some(goal);
    }

    pub(super) fn page(&mut self, extend: bool, dir: isize) {
        let rows = self.text_rows().saturating_sub(1).max(1) as isize * dir;
        let (line, row, x) = self.visual(self.sel.head);
        let goal = self.goal.unwrap_or(x);
        let (target, _) = self.step((line, row), rows);
        let (top, _) = self.step((self.top, self.top_row), rows);
        (self.top, self.top_row) = top.min(self.max_top());
        let head = self.pos_at(target.0, target.1, goal);
        self.place(head, extend);
        self.goal = Some(goal);
    }

    fn place(&mut self, head: usize, extend: bool) {
        self.group_break = true;
        self.sel = if extend { Sel { anchor: self.sel.anchor, head } } else { Sel::at(head) };
        self.scroll_to_cursor();
    }

    /// The furthest the view scrolls: the last row at the bottom.
    pub(super) fn max_top(&self) -> (usize, usize) {
        let last = self.doc.rope.len_lines() - 1;
        self.step((last, self.rows_of(last) - 1), 1 - self.text_rows() as isize).0
    }

    /// Keeps the first row shown within the text: edits and resizes
    /// change the rows.
    pub fn clamp_top(&mut self) {
        let last = self.doc.rope.len_lines() - 1;
        if self.top > last {
            (self.top, self.top_row) = (last, usize::MAX);
        }
        self.top_row = self.top_row.min(self.rows_of(self.top) - 1);
    }

    /// Scrolls so the cursor is in view.
    pub fn scroll_to_cursor(&mut self) {
        self.clamp_top();
        let rows = self.text_rows();
        let (line, row, col) = self.visual(self.sel.head);
        let at = (line, row);
        let top = (self.top, self.top_row);
        if at < top {
            (self.top, self.top_row) = at;
        } else if at > self.step(top, rows as isize - 1).0 {
            (self.top, self.top_row) = self.step(at, 1 - rows as isize).0;
        }
        if self.wrap {
            self.left = 0;
            return;
        }
        let cols = self.text_cols();
        // The whole character under the cursor, a wide one too.
        let width = self.width_at(self.sel.head, col).max(1);
        // Some room on either side when scrolling sideways.
        let margin = (cols / 6).min(8);
        if col < self.left {
            self.left = col.saturating_sub(margin);
        } else if col + width > self.left + cols {
            self.left = (col + width + margin).saturating_sub(cols).min(col);
        }
    }

    /// Cells the grapheme at `pos`, on column `col`, takes; 0 at the end of
    /// a line.
    fn width_at(&self, pos: usize, col: usize) -> usize {
        let (line, byte) = self.line_byte(pos);
        let g = text::grapheme_at(text::line_slice(&self.doc.rope, line), byte);
        if g.is_empty() { 0 } else { text::grapheme_width(&g, col, self.tab()) }
    }

    /// Scrolls the cursor's row into view about `1 / part` down the
    /// window, unless it shows already.
    pub(super) fn reveal(&mut self, part: usize) {
        let (line, row, _) = self.visual(self.sel.head);
        if self.screen_row((line, row)).is_none() {
            let up = (self.text_rows() / part) as isize;
            (self.top, self.top_row) = self.step((line, row), -up).0.min(self.max_top());
        }
        self.scroll_to_cursor();
    }

    /// Scrolls by `rows` without moving the cursor.
    pub fn scroll(&mut self, rows: isize) {
        self.clamp_top();
        let (top, _) = self.step((self.top, self.top_row), rows);
        (self.top, self.top_row) = top.min(self.max_top());
    }
}
