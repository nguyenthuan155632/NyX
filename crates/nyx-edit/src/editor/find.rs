use super::*;

impl Editor {
    // ----- find ----------------------------------------------------------------

    pub(super) fn open_find(&mut self) {
        let r = self.sel.range();
        if !r.is_empty() && r.len() < 1000 {
            let s: String = self.doc.rope.slice(r.clone()).into();
            if !s.contains('\n') {
                self.find.query = s;
            }
        }
        self.find.origin = r.start;
        self.mode = Mode::Find;
        self.search(true);
    }

    /// Finds every match of the query, then selects the first at or after
    /// the origin when `jump`. Case is ignored unless the query has an
    /// uppercase letter.
    pub(super) fn search(&mut self, jump: bool) {
        let query = self.find.query.clone();
        self.find.matches.clear();
        self.find.capped = false;
        self.find.current = None;
        self.find.version = self.version;
        if query.is_empty() {
            return;
        }
        let exact = query.chars().any(char::is_uppercase);
        let needle = if exact { query } else { fold(&query) };
        let rope = &self.doc.rope;
        let qlen = needle.chars().count();
        let (matches, capped) = (&mut self.find.matches, &mut self.find.capped);
        each_match(rope, &needle, !exact, |byte| {
            if matches.len() == MAX_MATCHES {
                *capped = true;
                return false;
            }
            // Whole graphemes only: not `e` of `e` and an accent, nor half a flag.
            let n = rope.byte_to_line(byte);
            let s = text::line_slice(rope, n);
            let from = byte - rope.line_to_byte(n);
            if text::is_boundary_in(s, from) && text::is_boundary_in(s, from + needle.len()) {
                let start = rope.byte_to_char(byte);
                matches.push(start..start + qlen);
            }
            true
        });
        if jump && !self.find.matches.is_empty() {
            let origin = self.find.origin;
            let i = self.find.matches.iter().position(|m| m.start >= origin).unwrap_or(0);
            self.select_match(i);
        }
    }

    fn select_match(&mut self, i: usize) {
        self.find.current = Some(i);
        let m = self.find.matches[i].clone();
        self.sel = Sel { anchor: m.start, head: m.end };
        self.group_break = true;
        self.goal = None;
        // Centre a match that is off screen.
        self.reveal(2);
    }

    /// The next match after the selection (or the one before), wrapping.
    pub(super) fn find_step(&mut self, forward: bool) {
        if self.find.query.is_empty() {
            self.open_find();
            return;
        }
        if self.find.version != self.version || self.find.matches.is_empty() {
            self.search(false);
        }
        let n = self.find.matches.len();
        if n == 0 {
            self.set_message("No results", Tone::Info);
            return;
        }
        let r = self.sel.range();
        let i = if forward {
            let after = if r.is_empty() { r.start } else { r.start + 1 };
            self.find.matches.iter().position(|m| m.start >= after).unwrap_or(0)
        } else {
            self.find.matches.iter().rposition(|m| m.start < r.start).unwrap_or(n - 1)
        };
        self.select_match(i);
    }

    pub(super) fn find_key(&mut self, key: Key) {
        let Key { code, mods } = key;
        match (code, mods.base()) {
            (Code::Esc, _) => self.mode = Mode::Edit,
            (Code::Enter, _) => self.find_step(!mods.shift()),
            (Code::Char('g'), Mods::CMD) => self.find_step(!mods.shift()),
            (Code::Char('f'), Mods::CMD | Mods::CTRL) => {}
            (Code::Backspace, Mods::NONE) => {
                self.find.query.pop();
                self.search(true);
            }
            (Code::Backspace, _) => {
                self.find.query.clear();
                self.search(true);
            }
            (Code::Char(c), Mods::NONE) => {
                self.find.query.push(c);
                self.search(true);
            }
            // Anything else closes the field and acts on the text.
            _ => {
                self.mode = Mode::Edit;
                self.edit_key(key);
            }
        }
    }

    // ----- go to line ------------------------------------------------------------

    pub(super) fn goto_key(&mut self, key: Key, mut text: String) {
        match key.code {
            Code::Esc => self.mode = Mode::Edit,
            Code::Enter => {
                self.mode = Mode::Edit;
                let mut parts = text.split(':');
                let line = parts.next().and_then(|s| s.parse::<usize>().ok());
                let col = parts.next().and_then(|s| s.parse::<usize>().ok());
                match line {
                    Some(line) => self.go_to(line, col),
                    None if text.is_empty() => {}
                    None => self.set_message("Not a line number", Tone::Error),
                }
            }
            Code::Backspace => {
                text.pop();
                self.mode = Mode::GoTo(text);
            }
            Code::Char(c) if (c.is_ascii_digit() || c == ':') && key.mods.base() == Mods::NONE => {
                text.push(c);
                self.mode = Mode::GoTo(text);
            }
            // Commands close the field and act on the text.
            _ if key.mods.cmd() || key.mods.ctrl() => {
                self.mode = Mode::Edit;
                self.edit_key(key);
            }
            _ => {}
        }
    }

    /// Puts the cursor on line `line` (from 1), at char column `col` (from 1).
    pub fn go_to(&mut self, line: usize, col: Option<usize>) {
        let rope = &self.doc.rope;
        let line = line.max(1).min(rope.len_lines()) - 1;
        let len = text::line_len(rope, line);
        let pos = rope.line_to_char(line) + col.unwrap_or(1).max(1).min(len + 1) - 1;
        self.sel = Sel::at(pos);
        self.group_break = true;
        self.goal = None;
        self.reveal(3);
    }
}

/// Calls `found` with the byte offset of each match of `needle` in the
/// text, in order and not overlapping, as `str::match_indices` over the
/// whole text would (folded with `fold` when `fold_case`), until it returns
/// false. The text is read in blocks of chunks, folded block by block; the
/// end of a block that a match may still start in carries over to the next.
fn each_match(rope: &Rope, needle: &str, fold_case: bool, mut found: impl FnMut(usize) -> bool) {
    const BLOCK: usize = 64 * 1024;
    let mut chunks = rope.chunks().peekable();
    let mut buf = String::with_capacity(BLOCK + 4096);
    // Where `buf` starts in the text, and where the next match may start.
    let (mut buf_start, mut next) = (0, 0);
    loop {
        while buf.len() < BLOCK {
            let Some(c) = chunks.next() else { break };
            if fold_case {
                push_folded(&mut buf, c);
            } else {
                buf.push_str(c);
            }
        }
        let from = next.max(buf_start) - buf_start;
        for (i, _) in buf[from..].match_indices(needle) {
            let at = buf_start + from + i;
            if !found(at) {
                return;
            }
            next = at + needle.len();
        }
        if chunks.peek().is_none() {
            return;
        }
        let mut cut = buf.len().saturating_sub(needle.len() - 1);
        while !buf.is_char_boundary(cut) {
            cut -= 1;
        }
        let cut = cut.max(next.saturating_sub(buf_start).min(buf.len()));
        buf.drain(..cut);
        buf_start += cut;
    }
}

/// Appends `s` to `buf` folded as `fold` does.
fn push_folded(buf: &mut String, s: &str) {
    if s.is_ascii() {
        let n = buf.len();
        buf.push_str(s);
        buf[n..].make_ascii_lowercase();
    } else {
        buf.extend(s.chars().map(fold_char));
    }
}

/// Lowercase of `c` when it has the same UTF-8 length; else `c`.
fn fold_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) if l.len_utf8() == c.len_utf8() => l,
        _ => c,
    }
}

/// Lowercase for a search that ignores case, keeping every byte offset: a
/// character whose lowercase has another UTF-8 length stays as it is.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    push_folded(&mut out, s);
    out
}
