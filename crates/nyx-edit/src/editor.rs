//! The editor's state and what each key does to it. No terminal here:
//! events go in, the state (and text to put on the clipboard) comes out.

use std::ops::Range;
use std::time::{Duration, Instant};

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{Doc, Indent};
use crate::highlight::Highlighter;
use crate::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use crate::lang::{self, Language};
use crate::text::{self, Class};

/// What the editor is set up with.
#[derive(Clone, Debug)]
pub struct Options {
    /// Width of a tab stop.
    pub tab_width: usize,
    /// Fill of selected text.
    pub selection: [u8; 3],
}

impl Default for Options {
    fn default() -> Self {
        Options {
            tab_width: 4,
            selection: [0x26, 0x32, 0x4F],
        }
    }
}

/// The selection; collapsed (anchor == head) it is the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Sel {
    pub anchor: usize,
    pub head: usize,
}

impl Sel {
    pub fn at(pos: usize) -> Sel {
        Sel { anchor: pos, head: pos }
    }
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

#[derive(Clone, Debug)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Typing,
    Backspace,
    Delete,
    Other,
}

#[derive(Clone, Debug)]
struct Step {
    changes: Vec<Change>,
    before: Sel,
    after: Sel,
    kind: Kind,
    id: u64,
}

/// What the bottom line is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Find,
    GoTo(String),
    /// Closing with unsaved changes: save, discard or cancel.
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Error,
}

/// Find in the file.
#[derive(Default)]
pub struct Find {
    pub query: String,
    /// Where the search started: typing looks from here.
    origin: usize,
    /// Matches as char ranges, in order; at most `MAX_MATCHES`.
    pub matches: Vec<Range<usize>>,
    pub capped: bool,
    pub current: Option<usize>,
    /// The text version the matches are for.
    version: u64,
}

const MAX_MATCHES: usize = 100_000;

/// What a drag extends by, from the click that started it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Char,
    Word,
    Line,
}

pub struct Editor {
    pub doc: Doc,
    pub lang: &'static Language,
    pub hl: Highlighter,
    pub sel: Sel,
    /// Column kept while moving up and down.
    goal: Option<usize>,
    /// First line and first column shown.
    pub top: usize,
    pub left: usize,
    /// Terminal size.
    pub width: usize,
    pub height: usize,
    pub opts: Options,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The next undo step starts fresh rather than joining the last one.
    group_break: bool,
    next_id: u64,
    saved_id: u64,
    /// Bumped on every change, for caches of the text.
    pub version: u64,
    pub mode: Mode,
    pub message: Option<(String, Tone)>,
    pub find: Find,
    /// Text to put on the clipboard, taken by the terminal layer.
    pub clipboard: Option<String>,
    pub quit: bool,
    last_click: Option<(Instant, usize, u8)>,
    drag: Option<(Unit, Range<usize>)>,
}

impl Editor {
    pub fn new(doc: Doc, opts: Options) -> Editor {
        let first = text::line_text(&doc.rope, 0).into_owned();
        let lang = lang::detect(&doc.path, &first);
        let hl = Highlighter::new(lang, doc.bytes);
        Editor {
            doc,
            lang,
            hl,
            sel: Sel::default(),
            goal: None,
            top: 0,
            left: 0,
            width: 80,
            height: 24,
            opts,
            undo: Vec::new(),
            redo: Vec::new(),
            group_break: true,
            next_id: 1,
            saved_id: 0,
            version: 0,
            mode: Mode::Edit,
            message: None,
            find: Find::default(),
            clipboard: None,
            quit: false,
            last_click: None,
            drag: None,
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.doc.rope
    }

    pub fn modified(&self) -> bool {
        self.undo.last().map_or(0, |s| s.id) != self.saved_id
    }

    pub fn tab(&self) -> usize {
        self.opts.tab_width.max(1)
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.top = self.top.min(self.max_top());
        self.scroll_to_cursor();
    }

    /// Rows of text between the title and the status line.
    pub fn text_rows(&self) -> usize {
        self.height.saturating_sub(2).max(1)
    }

    /// Cells before the text: the line numbers and the gap after them.
    pub fn gutter(&self) -> usize {
        let digits = self.doc.rope.len_lines().to_string().len().max(3);
        digits + 3
    }

    pub fn text_cols(&self) -> usize {
        self.width.saturating_sub(self.gutter()).max(1)
    }

    pub fn cursor_line(&self) -> usize {
        self.doc.rope.char_to_line(self.sel.head)
    }

    /// Screen column of char `pos` in its line (from the line's start).
    pub fn col_of(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let text = text::line_text(rope, line);
        let byte = text::char_to_byte(&text, pos - rope.line_to_char(line));
        text::col_of_byte(&text, byte, self.tab())
    }

    /// Char index in `line` at screen column `col`.
    fn pos_at_col(&self, line: usize, col: usize) -> usize {
        let rope = &self.doc.rope;
        let text = text::line_text(rope, line);
        let byte = text::byte_at_col(&text, col, self.tab());
        rope.line_to_char(line) + text::byte_to_char(&text, byte)
    }

    pub fn set_message(&mut self, text: impl Into<String>, tone: Tone) {
        self.message = Some((text.into(), tone));
    }

    // ----- events ----------------------------------------------------------

    pub fn handle(&mut self, event: Event, now: Instant) {
        match event {
            Event::Key(key) => {
                self.message = None;
                match self.mode.clone() {
                    Mode::Edit => self.edit_key(key),
                    Mode::Find => self.find_key(key),
                    Mode::GoTo(text) => self.goto_key(key, text),
                    Mode::Close => self.close_key(key),
                }
            }
            Event::Paste(text) => match &mut self.mode {
                Mode::Edit => self.paste(&text),
                Mode::Find => {
                    let line = text.lines().next().unwrap_or("").to_string();
                    self.find.query.push_str(&line);
                    self.search(true);
                }
                Mode::GoTo(query) => {
                    query.extend(text.chars().filter(|c| c.is_ascii_digit() || *c == ':'));
                }
                Mode::Close => {}
            },
            Event::Mouse(mouse) => self.mouse(mouse, now),
            Event::Focus(_) => {}
        }
    }

    fn edit_key(&mut self, key: Key) {
        let Key { code, mods } = key;
        let shift = mods.shift();
        let base = mods.base();
        match (code, base) {
            // Typing.
            (Code::Char(c), Mods::NONE) => self.type_text(&c.to_string()),
            (Code::Enter, m) if !m.cmd() && !m.ctrl() => self.newline(),
            (Code::Tab, Mods::NONE) if shift => self.outdent(),
            (Code::Tab, Mods::NONE) => self.tab_key(),
            (Code::Backspace, Mods::NONE | Mods::CTRL) => self.backspace(),
            (Code::Backspace, Mods::ALT) => self.delete_to(|e, p| e.word_left(p)),
            (Code::Backspace, Mods::CMD) => self.delete_to(|e, p| e.line_start_or_join(p)),
            (Code::Delete, Mods::NONE) => self.delete_forward(),
            (Code::Delete, Mods::ALT) => self.delete_to(|e, p| e.word_right(p)),
            (Code::Delete, Mods::CMD) => self.delete_to(|e, p| e.line_end_or_join(p)),

            // Moving.
            (Code::Left, Mods::NONE) => self.move_h(shift, |e, p| e.left(p), true),
            (Code::Right, Mods::NONE) => self.move_h(shift, |e, p| e.right(p), false),
            (Code::Left, Mods::ALT) => self.move_to(shift, |e, p| e.word_left(p)),
            (Code::Right, Mods::ALT) => self.move_to(shift, |e, p| e.word_right(p)),
            (Code::Left, Mods::CMD) | (Code::Home, Mods::NONE) => self.move_to(shift, |e, p| e.smart_home(p)),
            (Code::Right, Mods::CMD) | (Code::End, Mods::NONE) => self.move_to(shift, |e, p| e.line_end_of(p)),
            (Code::Up, Mods::NONE) => self.move_v(shift, -1),
            (Code::Down, Mods::NONE) => self.move_v(shift, 1),
            (Code::Up, Mods::ALT) => self.move_to(shift, |e, p| e.paragraph(p, false)),
            (Code::Down, Mods::ALT) => self.move_to(shift, |e, p| e.paragraph(p, true)),
            (Code::PageUp, Mods::NONE) => self.page(shift, -1),
            (Code::PageDown, Mods::NONE) => self.page(shift, 1),
            (Code::Up, Mods::CMD) | (Code::Home, Mods::CTRL | Mods::CMD) => self.move_to(shift, |_, _| 0),
            (Code::Down, Mods::CMD) | (Code::End, Mods::CTRL | Mods::CMD) => {
                self.move_to(shift, |e, _| e.doc.rope.len_chars())
            }
            (Code::Esc, _) => {
                if !self.sel.is_empty() {
                    self.sel = Sel::at(self.sel.head);
                }
            }

            // Commands: Cmd as NyX sends it, Ctrl for other terminals.
            (Code::Char(c), m) if m == Mods::CMD || m == Mods::CTRL => {
                self.command(c.to_ascii_lowercase(), shift, m == Mods::CMD)
            }
            _ => {}
        }
    }

    fn command(&mut self, c: char, shift: bool, cmd: bool) {
        match c {
            's' => {
                self.save();
            }
            'z' if shift => self.redo(),
            'z' => self.undo(),
            'y' if !cmd => self.redo(),
            'c' if cmd => self.copy(false),
            'x' if cmd => self.copy(true),
            'a' if cmd => {
                self.group_break = true;
                self.sel = Sel { anchor: 0, head: self.doc.rope.len_chars() };
            }
            'f' => self.open_find(),
            'g' if cmd => self.find_step(!shift),
            'g' | 'l' => self.mode = Mode::GoTo(String::new()),
            '/' if cmd => self.toggle_comment(),
            'w' | 'q' => self.close(),
            _ => {}
        }
    }

    // ----- moving ------------------------------------------------------------

    fn left(&self, pos: usize) -> usize {
        if pos == 0 {
            return 0;
        }
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let start = rope.line_to_char(line);
        if pos == start {
            return pos - 1;
        }
        let text = text::line_text(rope, line);
        let byte = text::char_to_byte(&text, pos - start);
        start + text::byte_to_char(&text, text::prev_boundary(&text, byte))
    }

    fn right(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        if pos >= rope.len_chars() {
            return rope.len_chars();
        }
        let line = rope.char_to_line(pos);
        let start = rope.line_to_char(line);
        let text = text::line_text(rope, line);
        let byte = text::char_to_byte(&text, pos - start);
        if byte >= text.len() {
            return pos + 1;
        }
        start + text::byte_to_char(&text, text::next_boundary(&text, byte))
    }

    /// The start of the word before `pos` (Option+Left). Steps go by
    /// grapheme, a cluster counting as its base character.
    fn word_left(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let mut p = pos;
        let mut in_word = false;
        loop {
            let line = rope.char_to_line(p);
            let start = rope.line_to_char(line);
            let text = text::line_text(rope, line);
            let mut byte = text::char_to_byte(&text, p - start);
            for g in text[..byte].graphemes(true).rev() {
                let word = text::grapheme_class(g) == Class::Word;
                if in_word && !word {
                    return start + text::byte_to_char(&text, byte);
                }
                in_word |= word;
                byte -= g.len();
            }
            if in_word || start == 0 {
                return start;
            }
            // The line break before this line is a space.
            p = start - 1;
        }
    }

    /// The end of the word after `pos` (Option+Right).
    fn word_right(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let len = rope.len_chars();
        let mut p = pos;
        let mut in_word = false;
        loop {
            if p >= len {
                return len;
            }
            let line = rope.char_to_line(p);
            let start = rope.line_to_char(line);
            let text = text::line_text(rope, line);
            let mut byte = text::char_to_byte(&text, p - start);
            for g in text[byte..].graphemes(true) {
                let word = text::grapheme_class(g) == Class::Word;
                if in_word && !word {
                    return start + text::byte_to_char(&text, byte);
                }
                in_word |= word;
                byte += g.len();
            }
            let end = start + text.chars().count();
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
        let text = text::line_text(rope, line);
        let indent = text::indent_of(&text).chars().count();
        if pos == start + indent || indent == text.chars().count() { start } else { start + indent }
    }

    fn line_end_of(&self, pos: usize) -> usize {
        text::line_end(&self.doc.rope, self.doc.rope.char_to_line(pos))
    }

    /// The line's start, or the end of the line before when already there.
    fn line_start_or_join(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let start = rope.line_to_char(rope.char_to_line(pos));
        if pos == start { pos.saturating_sub(1) } else { start }
    }

    fn line_end_or_join(&self, pos: usize) -> usize {
        let end = self.line_end_of(pos);
        if pos == end { (pos + 1).min(self.doc.rope.len_chars()) } else { end }
    }

    /// The next (or previous) blank line, or the end of the text.
    fn paragraph(&self, pos: usize, down: bool) -> usize {
        let rope = &self.doc.rope;
        let blank = |l: usize| text::line_text(rope, l).trim().is_empty();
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
    fn move_to(&mut self, extend: bool, to: impl Fn(&Self, usize) -> usize) {
        let head = to(self, self.sel.head);
        self.place(head, extend);
        self.goal = None;
    }

    /// Left and Right: without Shift a selection collapses to its start
    /// (`to_start`) or end instead.
    fn move_h(&mut self, extend: bool, to: impl Fn(&Self, usize) -> usize, to_start: bool) {
        if !extend && !self.sel.is_empty() {
            let r = self.sel.range();
            self.place(if to_start { r.start } else { r.end }, false);
            self.goal = None;
            return;
        }
        self.move_to(extend, to);
    }

    fn move_v(&mut self, extend: bool, dir: isize) {
        let line = self.cursor_line();
        let goal = self.goal.unwrap_or_else(|| self.col_of(self.sel.head));
        let last = self.doc.rope.len_lines() - 1;
        let head = if dir < 0 && line == 0 {
            0
        } else if dir > 0 && line == last {
            self.doc.rope.len_chars()
        } else {
            self.pos_at_col((line as isize + dir) as usize, goal)
        };
        self.place(head, extend);
        self.goal = Some(goal);
    }

    fn page(&mut self, extend: bool, dir: isize) {
        let rows = self.text_rows().saturating_sub(1).max(1);
        let line = self.cursor_line();
        let last = self.doc.rope.len_lines() - 1;
        let goal = self.goal.unwrap_or_else(|| self.col_of(self.sel.head));
        let target = if dir < 0 { line.saturating_sub(rows) } else { (line + rows).min(last) };
        self.top = if dir < 0 { self.top.saturating_sub(rows) } else { (self.top + rows).min(self.max_top()) };
        let head = self.pos_at_col(target, goal);
        self.place(head, extend);
        self.goal = Some(goal);
    }

    fn place(&mut self, head: usize, extend: bool) {
        self.group_break = true;
        self.sel = if extend { Sel { anchor: self.sel.anchor, head } } else { Sel::at(head) };
        self.scroll_to_cursor();
    }

    fn max_top(&self) -> usize {
        self.doc.rope.len_lines().saturating_sub(self.text_rows())
    }

    /// Scrolls so the cursor is in view.
    pub fn scroll_to_cursor(&mut self) {
        let rows = self.text_rows();
        let line = self.cursor_line();
        if line < self.top {
            self.top = line;
        } else if line >= self.top + rows {
            self.top = line + 1 - rows;
        }
        let cols = self.text_cols();
        let col = self.col_of(self.sel.head);
        // Some room on either side when scrolling sideways.
        let margin = (cols / 6).min(8);
        if col < self.left {
            self.left = col.saturating_sub(margin);
        } else if col >= self.left + cols {
            self.left = (col + 1 + margin).saturating_sub(cols);
        }
    }

    /// Scrolls by `lines` without moving the cursor.
    pub fn scroll(&mut self, lines: isize) {
        let top = self.top as isize + lines;
        self.top = (top.max(0) as usize).min(self.max_top());
    }

    // ----- editing -------------------------------------------------------------

    /// Replaces `range` with `text`, recording it in the step being built,
    /// and keeps the selection on the same text.
    fn replace(&mut self, step: &mut Vec<Change>, range: Range<usize>, text: &str) {
        let rope = &mut self.doc.rope;
        let removed: String = rope.slice(range.clone()).into();
        if removed == text {
            return;
        }
        // A drag holds positions in the old text.
        self.drag = None;
        let line = rope.char_to_line(range.start);
        let old = removed.matches('\n').count() + 1;
        let new = text.matches('\n').count() + 1;
        rope.remove(range.clone());
        rope.insert(range.start, text);
        self.hl.edited(line, old, new);
        self.version += 1;
        let inserted = text.chars().count();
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
    fn commit(&mut self, changes: Vec<Change>, before: Sel, kind: Kind) {
        if changes.is_empty() {
            return;
        }
        self.redo.clear();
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
            self.undo.push(Step { changes, before, after, kind, id });
        }
        self.group_break = kind == Kind::Other;
        self.goal = None;
        self.scroll_to_cursor();
    }

    fn type_text(&mut self, s: &str) {
        let before = self.sel;
        let mut changes = Vec::new();
        let range = self.sel.range();
        let kind = if range.is_empty() && !s.contains('\n') { Kind::Typing } else { Kind::Other };
        self.replace(&mut changes, range.clone(), s);
        self.sel = Sel::at(range.start + s.chars().count());
        self.commit(changes, before, kind);
    }

    /// A paste (or typing composed by an input method) is one undo step.
    fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.group_break = true;
        let before = self.sel;
        let mut changes = Vec::new();
        let range = self.sel.range();
        self.replace(&mut changes, range.clone(), &text);
        self.sel = Sel::at(range.start + text.chars().count());
        self.commit(changes, before, Kind::Other);
    }

    /// Enter: a new line with the current line's indentation.
    fn newline(&mut self) {
        let rope = &self.doc.rope;
        let start = self.sel.range().start;
        let line = rope.char_to_line(start);
        let text = text::line_text(rope, line);
        let col = start - rope.line_to_char(line);
        let indent: String = text::indent_of(&text).chars().take(col).collect();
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

    fn tab_key(&mut self) {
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
    fn outdent(&mut self) {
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

    fn backspace(&mut self) {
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
        let text = text::line_text(rope, line);
        let col = pos - start;
        let from = match self.doc.indent {
            Indent::Spaces(n) if col > 0 && text.chars().take(col).all(|c| c == ' ') => {
                pos - match col % n {
                    0 => n,
                    r => r,
                }
            }
            _ => self.left(pos),
        };
        self.delete_range(from..pos, Kind::Backspace);
    }

    fn delete_forward(&mut self) {
        if !self.sel.is_empty() {
            return self.delete_selection();
        }
        let to = self.right(self.sel.head);
        self.delete_range(self.sel.head..to, Kind::Delete);
    }

    fn delete_to(&mut self, to: impl Fn(&Self, usize) -> usize) {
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
        self.undo.push(step);
        self.after_history();
    }

    fn after_history(&mut self) {
        self.group_break = true;
        self.goal = None;
        self.scroll_to_cursor();
    }

    /// Copy (or cut) the selection; with none, the whole line.
    fn copy(&mut self, cut: bool) {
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
        self.clipboard = Some(rope.slice(range.clone()).into());
        if cut {
            self.group_break = true;
            self.delete_range(range, Kind::Other);
        }
    }

    pub fn save(&mut self) -> bool {
        match self.doc.save() {
            Ok(()) => {
                self.saved_id = self.undo.last().map_or(0, |s| s.id);
                self.group_break = true;
                self.set_message("Saved", Tone::Good);
                true
            }
            Err(err) => {
                self.set_message(format!("Cannot save: {err}"), Tone::Error);
                false
            }
        }
    }

    fn close(&mut self) {
        if self.modified() {
            self.mode = Mode::Close;
        } else {
            self.quit = true;
        }
    }

    fn close_key(&mut self, key: Key) {
        let save = key.code == Code::Enter || (key.code == Code::Char('s') && (key.mods.cmd() || key.mods.ctrl()));
        if save {
            self.mode = Mode::Edit;
            if self.save() {
                self.quit = true;
            }
        } else if matches!(key.code, Code::Char('d' | 'D')) && key.mods.base() == Mods::NONE {
            self.quit = true;
        } else if key.code == Code::Esc {
            self.mode = Mode::Edit;
        }
    }

    // ----- comments ------------------------------------------------------------

    /// Cmd+/: comment the selected lines out, or back in when they all are.
    fn toggle_comment(&mut self) {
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

    // ----- find ----------------------------------------------------------------

    fn open_find(&mut self) {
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
    fn search(&mut self, jump: bool) {
        let query = self.find.query.clone();
        self.find.matches.clear();
        self.find.capped = false;
        self.find.current = None;
        self.find.version = self.version;
        if query.is_empty() {
            return;
        }
        let exact = query.chars().any(char::is_uppercase);
        let hay: String = self.doc.rope.to_string();
        let (hay, needle) = if exact { (hay, query) } else { (fold(&hay), fold(&query)) };
        let rope = &self.doc.rope;
        let qlen = needle.chars().count();
        for (byte, _) in hay.match_indices(&needle) {
            if self.find.matches.len() == MAX_MATCHES {
                self.find.capped = true;
                break;
            }
            let start = rope.byte_to_char(byte);
            self.find.matches.push(start..start + qlen);
        }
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
        let line = self.cursor_line();
        let rows = self.text_rows();
        if line < self.top || line >= self.top + rows {
            self.top = line.saturating_sub(rows / 2).min(self.max_top());
        }
        self.scroll_to_cursor();
    }

    /// The next match after the selection (or the one before), wrapping.
    fn find_step(&mut self, forward: bool) {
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

    fn find_key(&mut self, key: Key) {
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

    fn goto_key(&mut self, key: Key, mut text: String) {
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
        let rows = self.text_rows();
        if line < self.top || line >= self.top + rows {
            self.top = line.saturating_sub(rows / 3).min(self.max_top());
        }
        self.scroll_to_cursor();
    }

    // ----- mouse -------------------------------------------------------------------

    /// The text position under a cell; rows above or below the text count
    /// as its first or last row.
    fn pos_at_cell(&self, col: usize, row: usize) -> usize {
        let rope = &self.doc.rope;
        let row = row.clamp(1, self.text_rows()) - 1;
        let line = self.top + row;
        if line >= rope.len_lines() {
            return rope.len_chars();
        }
        let col = col.saturating_sub(self.gutter()) + self.left;
        self.pos_at_col(line, col)
    }

    /// The run of graphemes of one class around `pos`, in its line.
    fn word_at(&self, pos: usize) -> Range<usize> {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        let start = rope.line_to_char(line);
        let text = text::line_text(rope, line);
        let graphemes: Vec<(usize, &str)> = text.grapheme_indices(true).collect();
        if graphemes.is_empty() {
            return pos..pos;
        }
        let byte = text::char_to_byte(&text, pos - start);
        // The grapheme at `pos`, or the last one at the end of the line.
        let at = graphemes.iter().rposition(|&(i, _)| i <= byte).unwrap_or(0);
        let class = text::grapheme_class(graphemes[at].1);
        let mut first = at;
        while first > 0 && text::grapheme_class(graphemes[first - 1].1) == class {
            first -= 1;
        }
        let mut last = at;
        while last + 1 < graphemes.len() && text::grapheme_class(graphemes[last + 1].1) == class {
            last += 1;
        }
        let (from, (end_at, end_g)) = (graphemes[first].0, graphemes[last]);
        start + text::byte_to_char(&text, from)..start + text::byte_to_char(&text, end_at + end_g.len())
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

    fn mouse(&mut self, m: Mouse, now: Instant) {
        let wheel = matches!(
            m.kind,
            MouseKind::WheelUp | MouseKind::WheelDown | MouseKind::WheelLeft | MouseKind::WheelRight
        );
        if self.mode != Mode::Edit && !wheel {
            // A click in the text leaves the find or go-to field.
            if m.kind == MouseKind::Press && m.row > 0 && m.row <= self.text_rows() && self.mode != Mode::Close {
                self.mode = Mode::Edit;
            } else {
                return;
            }
        }
        let rows = self.text_rows();
        match m.kind {
            MouseKind::WheelUp => self.scroll(-3),
            MouseKind::WheelDown => self.scroll(3),
            MouseKind::WheelLeft => self.left = self.left.saturating_sub(4),
            MouseKind::WheelRight => self.left += 4,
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
                let line = self.cursor_line();
                if line < self.top || line >= self.top + rows {
                    self.scroll_to_cursor();
                }
            }
            MouseKind::Release => self.drag = None,
            _ => {}
        }
    }
}

/// Blanks around a line, as `text::indent_of` counts them.
const BLANK: [char; 2] = [' ', '\t'];

/// Whether `rest` starts with line comment `token`. A token that ends in a
/// letter (`REM`) is a word: any case, followed by a blank or nothing.
fn starts_with_comment(rest: &str, token: &str) -> bool {
    if !token.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return rest.starts_with(token);
    }
    rest.get(..token.len()).is_some_and(|t| t.eq_ignore_ascii_case(token))
        && rest[token.len()..].chars().next().is_none_or(char::is_whitespace)
}

/// Lowercase for a search that ignores case, keeping every byte offset: a
/// character whose lowercase has another UTF-8 length stays as it is.
pub fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars()
        .map(|c| {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) if l.len_utf8() == c.len_utf8() => l,
                _ => c,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
