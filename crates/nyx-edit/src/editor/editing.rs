use super::*;

impl Editor {
    // ----- editing -------------------------------------------------------------

    /// Replaces `range` with `text`, recording it in the step being built,
    /// and keeps the selection on the same text.
    pub(super) fn replace(&mut self, step: &mut Vec<Change>, range: Range<usize>, text: &str) {
        let rope = &mut self.doc.rope;
        let removed: String = rope.slice(range.clone()).into();
        if removed == text {
            return;
        }
        // A drag holds positions in the old text.
        self.drag = None;
        let line = rope.char_to_line(range.start);
        let at = rope.char_to_byte(range.start) - rope.line_to_byte(line);
        let old = removed.matches('\n').count() + 1;
        let new = text.matches('\n').count() + 1;
        if let Some(mark) = &mut self.mark {
            mark.edited(&range, text, at == 0);
        }
        rope.remove(range.clone());
        rope.insert(range.start, text);
        self.hl.edited(line, old, new);
        let key = (self.text_cols(), self.tab());
        self.lines.get_mut().edited(&self.doc.rope, self.version, key, line, old, new, at, removed.len(), text.len());
        self.version += 1;
        let inserted = text.chars().count();
        self.pins.edited(&self.doc.rope, range.start, range.len(), inserted);
        let map = |p: usize| {
            if p < range.start {
                p
            } else if p >= range.end {
                p - range.len() + inserted
            } else {
                range.start
            }
        };
        self.sel = Sel { anchor: map(self.sel.anchor), head: map(self.sel.head) };
        step.push(Change { at: range.start, removed, inserted: text.to_string() });
    }

    /// Records a finished edit as an undo step, joined to the last one when
    /// it is more of the same typing.
    pub(super) fn commit(&mut self, changes: Vec<Change>, before: Sel, kind: Kind) {
        if changes.is_empty() {
            // Nothing changed, but the cursor may have moved past it.
            if self.sel != before {
                self.goal = None;
                self.scroll_to_cursor();
            }
            return;
        }
        self.history -= self.redo.iter().map(step_bytes).sum::<usize>();
        self.redo.clear();
        self.history += changes.iter().map(change_bytes).sum::<usize>();
        let after = self.sel;
        let join = !self.group_break
            && kind != Kind::Other
            && self.undo.last().is_some_and(|s| s.kind == kind && s.after == before && s.id != self.saved_id);
        if join {
            let last = self.undo.last_mut().unwrap();
            last.changes.extend(changes);
            last.after = after;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.undo.push(Step { changes, before, after, kind, id, format: None });
        }
        self.trim_history();
        self.group_break = kind == Kind::Other;
        self.goal = None;
        self.scroll_to_cursor();
    }

    /// Drops the oldest undo steps while the history is over its budget.
    fn trim_history(&mut self) {
        let mut drop = 0;
        while self.history > UNDO_BUDGET && drop + 1 < self.undo.len() {
            self.history -= step_bytes(&self.undo[drop]);
            drop += 1;
        }
        if drop > 0 {
            self.base_id = self.undo[drop - 1].id;
            self.undo.drain(..drop);
        }
    }

    pub(super) fn type_text(&mut self, s: &str) {
        let before = self.sel;
        let mut changes = Vec::new();
        let range = self.sel.range();
        let kind = if range.is_empty() && !s.contains('\n') { Kind::Typing } else { Kind::Other };
        self.replace(&mut changes, range.clone(), s);
        self.sel = Sel::at(range.start + s.chars().count());
        self.commit(changes, before, kind);
    }

    /// A paste (or typing composed by an input method) is one undo step.
    pub(super) fn paste(&mut self, text: &str) {
        let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
        // A file with a NUL is binary to the editor: it would not open
        // what it saved.
        if text.contains('\0') {
            text.retain(|c| c != '\0');
            self.set_message("NUL characters left out of the paste", Tone::Info);
        }
        self.group_break = true;
        let before = self.sel;
        let mut changes = Vec::new();
        let range = self.sel.range();
        self.replace(&mut changes, range.clone(), &text);
        self.sel = Sel::at(range.start + text.chars().count());
        self.commit(changes, before, Kind::Other);
    }

    /// Enter: a new line with the current line's indentation.
    pub(super) fn newline(&mut self) {
        let rope = &self.doc.rope;
        let start = self.sel.range().start;
        let line = rope.char_to_line(start);
        let col = start - rope.line_to_char(line);
        let indent: String = text::line_slice(rope, line).chars().take_while(|c| BLANK.contains(c)).take(col).collect();
        self.group_break = true;
        self.type_text(&format!("\n{indent}"));
    }

    fn indent_unit(&self) -> String {
        match self.doc.indent {
            Indent::Tabs => "\t".into(),
            Indent::Spaces(n) => " ".repeat(n),
        }
    }

    /// Lines the selection covers; a selection ending at the start of a
    /// line leaves that line out.
    fn selected_lines(&self) -> Range<usize> {
        let rope = &self.doc.rope;
        let r = self.sel.range();
        let first = rope.char_to_line(r.start);
        let mut last = rope.char_to_line(r.end);
        if last > first && rope.line_to_char(last) == r.end {
            last -= 1;
        }
        first..last + 1
    }

    pub(super) fn tab_key(&mut self) {
        let lines = self.selected_lines();
        let r = self.sel.range();
        if lines.len() > 1 || self.doc.rope.slice(r).chars().any(|c| c == '\n') {
            return self.indent_lines(lines);
        }
        let unit = match self.doc.indent {
            Indent::Tabs => "\t".to_string(),
            Indent::Spaces(n) => {
                let col = self.col_of(self.sel.range().start);
                " ".repeat(n - col % n)
            }
        };
        self.group_break = true;
        self.type_text(&unit);
    }

    fn indent_lines(&mut self, lines: Range<usize>) {
        let before = self.sel;
        let starts = self.line_starts();
        let unit = self.indent_unit();
        let mut changes = Vec::new();
        for line in lines {
            if text::line_len(&self.doc.rope, line) == 0 {
                continue;
            }
            let at = self.doc.rope.line_to_char(line);
            self.replace(&mut changes, at..at, &unit);
        }
        self.keep_line_starts(starts);
        self.commit(changes, before, Kind::Other);
    }

    /// Shift+Tab: one level less indentation on the selected lines.
    pub(super) fn outdent(&mut self) {
        let before = self.sel;
        let starts = self.line_starts();
        let width = match self.doc.indent {
            Indent::Tabs => self.tab(),
            Indent::Spaces(n) => n,
        };
        let mut changes = Vec::new();
        for line in self.selected_lines() {
            let text = text::line_text(&self.doc.rope, line);
            let n = if text.starts_with('\t') {
                1
            } else {
                text.chars().take(width).take_while(|&c| c == ' ').count()
            };
            if n > 0 {
                let at = self.doc.rope.line_to_char(line);
                self.replace(&mut changes, at..at + n, "");
            }
        }
        self.keep_line_starts(starts);
        self.commit(changes, before, Kind::Other);
    }

    /// The lines whose start each end of the selection sits on, if it does.
    fn line_starts(&self) -> [Option<usize>; 2] {
        let rope = &self.doc.rope;
        let at = |p: usize| {
            let line = rope.char_to_line(p);
            (rope.line_to_char(line) == p).then_some(line)
        };
        if self.sel.is_empty() { [None, None] } else { [at(self.sel.anchor), at(self.sel.head)] }
    }

    /// Ends of the selection that were at a line start stay there after
    /// indenting (line numbers do not change), so whole lines stay selected.
    fn keep_line_starts(&mut self, starts: [Option<usize>; 2]) {
        let rope = &self.doc.rope;
        if let Some(line) = starts[0] {
            self.sel.anchor = rope.line_to_char(line);
        }
        if let Some(line) = starts[1] {
            self.sel.head = rope.line_to_char(line);
        }
    }

    pub(super) fn backspace(&mut self) {
        if !self.sel.is_empty() {
            return self.delete_selection();
        }
        let pos = self.sel.head;
        if pos == 0 {
            return;
        }
        // In leading spaces, back to the previous indentation stop.
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let start = rope.line_to_char(line);
        let col = pos - start;
        let from = match self.doc.indent {
            Indent::Spaces(n) if col > 0 && text::line_slice(rope, line).chars().take(col).all(|c| c == ' ') => {
                pos - match col % n {
                    0 => n,
                    r => r,
                }
            }
            _ => self.left(pos),
        };
        self.delete_range(from..pos, Kind::Backspace);
    }

    pub(super) fn delete_forward(&mut self) {
        if !self.sel.is_empty() {
            return self.delete_selection();
        }
        let to = self.right(self.sel.head);
        self.delete_range(self.sel.head..to, Kind::Delete);
    }

    pub(super) fn delete_to(&mut self, to: impl Fn(&Self, usize) -> usize) {
        if !self.sel.is_empty() {
            return self.delete_selection();
        }
        let pos = self.sel.head;
        let other = to(self, pos);
        self.group_break = true;
        self.delete_range(pos.min(other)..pos.max(other), Kind::Other);
    }

    fn delete_selection(&mut self) {
        let range = self.sel.range();
        self.delete_range(range, Kind::Other);
    }

    fn delete_range(&mut self, range: Range<usize>, kind: Kind) {
        if range.is_empty() {
            return;
        }
        let before = self.sel;
        let mut changes = Vec::new();
        self.replace(&mut changes, range.clone(), "");
        self.sel = Sel::at(range.start);
        self.commit(changes, before, kind);
    }

    pub fn undo(&mut self) {
        let Some(step) = self.undo.pop() else {
            self.set_message("Nothing to undo", Tone::Info);
            return;
        };
        let mut scratch = Vec::new();
        for c in step.changes.iter().rev() {
            let end = c.at + c.inserted.chars().count();
            self.replace(&mut scratch, c.at..end, &c.removed);
        }
        self.sel = step.before;
        if let Some([(ending, bom), _]) = step.format {
            (self.doc.ending, self.doc.bom) = (ending, bom);
        }
        self.redo.push(step);
        self.after_history();
    }

    pub fn redo(&mut self) {
        let Some(step) = self.redo.pop() else {
            self.set_message("Nothing to redo", Tone::Info);
            return;
        };
        let mut scratch = Vec::new();
        for c in &step.changes {
            let end = c.at + c.removed.chars().count();
            self.replace(&mut scratch, c.at..end, &c.inserted);
        }
        self.sel = step.after;
        if let Some([_, (ending, bom)]) = step.format {
            (self.doc.ending, self.doc.bom) = (ending, bom);
        }
        self.undo.push(step);
        self.after_history();
    }

    fn after_history(&mut self) {
        self.group_break = true;
        self.goal = None;
        self.scroll_to_cursor();
    }

    /// Copy (or cut) the selection; with none, the whole line.
    pub(super) fn copy(&mut self, cut: bool) {
        let rope = &self.doc.rope;
        let range = if self.sel.is_empty() {
            let line = self.cursor_line();
            let end = if line + 1 < rope.len_lines() { rope.line_to_char(line + 1) } else { rope.len_chars() };
            rope.line_to_char(line)..end
        } else {
            self.sel.range()
        };
        if range.is_empty() {
            return;
        }
        let bytes = rope.slice(range.clone()).len_bytes();
        if let Some(limit) = self.opts.clipboard_limit
            && base64_len(bytes) > limit
        {
            let what = if cut { "cut" } else { "copied" };
            let most = limit / 4 * 3;
            self.set_message(
                format!("Not {what}: {} MB is more than the clipboard takes ({} MB)", bytes.div_ceil(1 << 20), most >> 20),
                Tone::Error,
            );
            return;
        }
        self.clipboard = Some(rope.slice(range.clone()).into());
        if cut {
            self.group_break = true;
            self.delete_range(range, Kind::Other);
        }
    }

    // ----- comments ------------------------------------------------------------

    /// Cmd+/: comment the selected lines out, or back in when they all are.
    pub(super) fn toggle_comment(&mut self) {
        let lines = self.selected_lines();
        let before = self.sel;
        let rope = &self.doc.rope;
        let filled: Vec<(usize, String)> = lines
            .clone()
            .map(|l| (l, text::line_text(rope, l).into_owned()))
            .filter(|(_, t)| !t.trim_matches(BLANK).is_empty())
            .collect();
        if filled.is_empty() {
            return;
        }
        let mut changes = Vec::new();
        if let Some(token) = self.lang.line_comment {
            let commented = filled.iter().all(|(_, t)| starts_with_comment(&t[text::indent_of(t).len()..], token));
            if commented {
                for (line, t) in &filled {
                    let indent = text::indent_of(t);
                    let rest = &t[indent.len() + token.len()..];
                    let n = token.chars().count() + usize::from(rest.starts_with(' '));
                    let at = self.doc.rope.line_to_char(*line) + indent.chars().count();
                    self.replace(&mut changes, at..at + n, "");
                }
            } else {
                let col = filled.iter().map(|(_, t)| text::indent_of(t).chars().count()).min().unwrap_or(0);
                let insert = format!("{token} ");
                for (line, _) in &filled {
                    let at = self.doc.rope.line_to_char(*line) + col;
                    self.replace(&mut changes, at..at, &insert);
                }
            }
        } else if let Some((open, close)) = self.lang.block_comment {
            // Commented when the line is one comment: `/* a */ b /* c */` is not.
            let commented = filled.iter().all(|(_, t)| {
                let body = &t.trim_end_matches(BLANK)[text::indent_of(t).len()..];
                body.len() >= open.len() + close.len()
                    && body.starts_with(open)
                    && body.ends_with(close)
                    && !body[open.len()..body.len() - close.len()].contains(close)
            });
            for (line, t) in &filled {
                let start = self.doc.rope.line_to_char(*line);
                let indent = text::indent_of(t);
                // A CR ending the line stays after the closing mark.
                let body = t.trim_end_matches(BLANK);
                let at = start + indent.chars().count();
                if commented {
                    // The closing mark first, so the opening one's offset holds.
                    let inner = &body[indent.len() + open.len()..body.len() - close.len()];
                    let n = close.chars().count() + usize::from(inner.ends_with(' ') && inner.len() > 1);
                    let end = start + body.chars().count();
                    self.replace(&mut changes, end - n..end, "");
                    let m = open.chars().count() + usize::from(inner.starts_with(' '));
                    self.replace(&mut changes, at..at + m, "");
                } else {
                    let end = start + body.chars().count();
                    self.replace(&mut changes, end..end, &format!(" {close}"));
                    self.replace(&mut changes, at..at, &format!("{open} "));
                }
            }
        } else {
            self.set_message(format!("{} has no comments", self.lang.name), Tone::Info);
            return;
        }
        if !before.is_empty() {
            let rope = &self.doc.rope;
            let start = rope.line_to_char(lines.start);
            let end = text::line_end(rope, lines.end - 1);
            self.sel = if before.anchor <= before.head {
                Sel { anchor: start, head: end }
            } else {
                Sel { anchor: end, head: start }
            };
        }
        self.group_break = true;
        self.commit(changes, before, Kind::Other);
    }
}

/// Blanks around a line, as `text::indent_of` counts them.
/// Blanks, and a CR that ends a line in a mostly-LF file.
pub(super) const BLANK: [char; 3] = [' ', '\t', '\r'];

/// Whether `rest` starts with line comment `token`. A token that ends in a
/// letter (`REM`) is a word: any case, followed by a blank or nothing.
fn starts_with_comment(rest: &str, token: &str) -> bool {
    if !token.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return rest.starts_with(token);
    }
    rest.get(..token.len()).is_some_and(|t| t.eq_ignore_ascii_case(token))
        && rest[token.len()..].chars().next().is_none_or(char::is_whitespace)
}
