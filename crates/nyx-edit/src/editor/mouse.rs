use super::*;

impl Editor {
    // ----- mouse -------------------------------------------------------------------

    /// The text position under a cell; rows above or below the text count
    /// as its first or last row.
    fn pos_at_cell(&self, col: usize, row: usize) -> usize {
        let Some((line, row)) = self.row_at(row.clamp(1, self.text_rows()) - 1) else {
            return self.doc.rope.len_chars();
        };
        let col = col.saturating_sub(self.gutter()) + self.left;
        self.pos_at(line, row, col)
    }

    /// The run of graphemes of one class around `pos`, in its line.
    fn word_at(&self, pos: usize) -> Range<usize> {
        let (line, byte) = self.line_byte(pos);
        let s = text::line_slice(&self.doc.rope, line);
        let len = s.len_bytes();
        if len == 0 {
            return pos..pos;
        }
        // The grapheme at `pos`, or the last one at the end of the line.
        let mut from = if byte >= len || !text::is_boundary_in(s, byte) { text::prev_boundary_in(s, byte) } else { byte };
        let mut to = text::next_boundary_in(s, from);
        let class = text::grapheme_class(&text::window(s, from..to));
        while from > 0 {
            let prev = text::prev_boundary_in(s, from);
            if text::grapheme_class(&text::window(s, prev..from)) != class {
                break;
            }
            from = prev;
        }
        while to < len {
            let next = text::next_boundary_in(s, to);
            if text::grapheme_class(&text::window(s, to..next)) != class {
                break;
            }
            to = next;
        }
        self.pos_of(line, from)..self.pos_of(line, to)
    }

    fn line_at(&self, pos: usize) -> Range<usize> {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let end = if line + 1 < rope.len_lines() { rope.line_to_char(line + 1) } else { rope.len_chars() };
        rope.line_to_char(line)..end
    }

    fn unit_at(&self, unit: Unit, pos: usize) -> Range<usize> {
        match unit {
            Unit::Char => pos..pos,
            Unit::Word => self.word_at(pos),
            Unit::Line => self.line_at(pos),
        }
    }

    pub(super) fn mouse(&mut self, m: Mouse, now: Instant) {
        let wheel = matches!(
            m.kind,
            MouseKind::WheelUp | MouseKind::WheelDown | MouseKind::WheelLeft | MouseKind::WheelRight
        );
        if self.mode != Mode::Edit && !wheel {
            // A click in the text leaves the find or go-to field.
            if m.kind == MouseKind::Press && m.row > 0 && m.row <= self.text_rows() && !matches!(self.mode, Mode::Close | Mode::Conflict { .. }) {
                self.mode = Mode::Edit;
            } else {
                return;
            }
        }
        let rows = self.text_rows();
        // A report scrolls the same rows wherever it lands, and with wrap on
        // they are rows on screen, however many a long line takes up.
        let notch = self.opts.wheel_rows.unwrap_or(3).max(1);
        // Sideways, 4 columns for 3 rows.
        let cols = notch * 4 / 3;
        match m.kind {
            MouseKind::WheelUp => self.scroll(-(notch as isize)),
            MouseKind::WheelDown => self.scroll(notch as isize),
            MouseKind::WheelLeft if !self.wrap => self.left = self.left.saturating_sub(cols),
            MouseKind::WheelRight if !self.wrap => {
                // No further than the widest line shown reaches (measured
                // up to a length; a longer one by a bound on its width).
                let rope = &self.doc.rope;
                let last = (self.top + self.text_rows()).min(rope.len_lines());
                let width = |l: usize| match text::line_len(rope, l) {
                    n if n <= 4096 => self.col_of(text::line_end(rope, l)),
                    n => n.saturating_mul(self.tab().max(2)),
                };
                let widest = (self.top..last).map(width).max().unwrap_or(0);
                let most = widest.saturating_sub(self.text_cols() / 2);
                self.left = (self.left + cols).min(most.max(self.left));
            }
            MouseKind::Press if m.button == 0 => {
                if m.row == 0 || m.row > rows {
                    return;
                }
                self.message = None;
                let pos = self.pos_at_cell(m.col, m.row);
                let count = match self.last_click {
                    Some((t, p, n)) if now.duration_since(t) < Duration::from_millis(400) && p == pos => n % 3 + 1,
                    _ => 1,
                };
                self.last_click = Some((now, pos, count));
                self.group_break = true;
                self.goal = None;
                if m.mods.shift() {
                    self.sel.head = pos;
                    self.drag = Some((Unit::Char, self.sel.anchor..self.sel.anchor));
                    return;
                }
                let unit = match count {
                    1 => Unit::Char,
                    2 => Unit::Word,
                    _ => Unit::Line,
                };
                let r = self.unit_at(unit, pos);
                self.sel = Sel { anchor: r.start, head: r.end };
                self.drag = Some((unit, r));
            }
            MouseKind::Drag if m.button == 0 => {
                let Some((unit, first)) = self.drag.clone() else {
                    return;
                };
                let len = self.doc.rope.len_chars();
                let first = first.start.min(len)..first.end.min(len);
                if m.row == 0 {
                    self.scroll(-1);
                } else if m.row > rows {
                    self.scroll(1);
                }
                let pos = self.pos_at_cell(m.col, m.row);
                let r = self.unit_at(unit, pos);
                self.sel = if r.start < first.start {
                    Sel { anchor: first.end, head: r.start }
                } else {
                    Sel { anchor: first.start, head: r.end.max(first.end) }
                };
                let (line, row, _) = self.visual(self.sel.head);
                if self.screen_row((line, row)).is_none() {
                    self.scroll_to_cursor();
                }
            }
            MouseKind::Release => self.drag = None,
            _ => {}
        }
    }
}
