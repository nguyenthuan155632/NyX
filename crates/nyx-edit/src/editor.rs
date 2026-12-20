//! The editor's state and what each key does to it. No terminal here:
//! events go in, the state (and text to put on the clipboard) comes out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{Disk, Doc, Indent, LineEnding, OpenError, Stamp};
use crate::highlight::Highlighter;
use crate::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use crate::lang::{self, Language};
use crate::text::{self, Class, Marks};
use crate::wrap::{self, Layout};

/// What the editor is set up with.
#[derive(Clone, Debug)]
pub struct Options {
    /// Width of a tab stop.
    pub tab_width: usize,
    /// Fill of selected text.
    pub selection: [u8; 3],
    /// Wrap long lines; `None` decides by the language (prose wraps).
    pub wrap: Option<bool>,
    /// Most bytes of base64 a copy may take on its way to the clipboard
    /// (OSC 52); a larger copy or cut is refused, and a cut then deletes
    /// nothing. `None`: no limit, where pbcopy takes it.
    pub clipboard_limit: Option<usize>,
    /// Text rows one wheel report scrolls; `None`: 3, what one notch of a
    /// mouse wheel brings in most terminals. NyX sends a report per row
    /// of trackpad travel and three per notch, so in it this is 1.
    pub wheel_rows: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            tab_width: 4,
            selection: [0x26, 0x32, 0x4F],
            wrap: None,
            clipboard_limit: Some(OSC52_LIMIT),
            wheel_rows: None,
        }
    }
}

/// Most bytes of base64 NyX takes in one OSC 52, its clipboard limit
/// (256 MiB encoded, about 192 MiB of text); it drops a larger one whole.
pub const OSC52_LIMIT: usize = 256 << 20;

/// Bytes of base64 for `n` bytes.
pub fn base64_len(n: usize) -> usize {
    n.div_ceil(3) * 4
}

/// Whether text in `lang` is prose, which wraps unless told otherwise.
pub fn prose(lang: &Language) -> bool {
    matches!(lang.name, "Plain Text" | "Markdown" | "reStructuredText")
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
    /// A reload's line ending and byte order mark, before and after.
    format: Option<[(LineEnding, bool); 2]>,
}

/// Bytes of text undo and redo keep, together; past it the oldest steps
/// go (the newest always stays, however large).
pub const UNDO_BUDGET: usize = 64 << 20;

/// Bytes a change counts for in the undo budget.
fn change_bytes(c: &Change) -> usize {
    c.removed.len() + c.inserted.len() + std::mem::size_of::<Change>()
}

fn step_bytes(s: &Step) -> usize {
    s.changes.iter().map(change_bytes).sum()
}

/// What the bottom line is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Edit,
    Find,
    GoTo(String),
    /// Closing with unsaved changes: save, discard or cancel.
    Close,
    /// Saving over a file that changed on disk: overwrite, reload or
    /// cancel; then quit when the save came from closing.
    Conflict { quit: bool },
}

/// The file on disk is not what the buffer is based on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskNote {
    /// Changed while the buffer has unsaved changes.
    Changed,
    /// Deleted, or no longer readable.
    Deleted,
}

/// Rows of wrapped lines and column marks of long lines. Edits made
/// through `replace` move them along, so typing in a long line lays out
/// only the rows near the edit again.
#[derive(Default)]
struct Lines {
    /// The text version they are for; any other version starts over.
    version: u64,
    /// Text columns and tab width the rows are for.
    key: (usize, usize),
    wraps: HashMap<usize, Arc<Layout>>,
    /// Tab width the marks are for.
    tab: usize,
    marks: HashMap<usize, Marks>,
}

impl Lines {
    /// Lines [line, line + old) were replaced by `new` lines: in the text
    /// now in `rope`, bytes `at..at + removed` of line `line` became
    /// `inserted` bytes. `version` was the text's version before.
    #[allow(clippy::too_many_arguments)]
    fn edited(&mut self, rope: &Rope, version: u64, key: (usize, usize), line: usize, old: usize, new: usize, at: usize, removed: usize, inserted: usize) {
        if self.version != version {
            self.wraps.clear();
            self.marks.clear();
        }
        self.version = version + 1;
        if let Some(m) = self.marks.get_mut(&line) {
            m.cut(at);
        }
        if old == 1 && new == 1 {
            if self.key != key {
                self.wraps.clear();
            } else if let Some(l) = self.wraps.get(&line).cloned() {
                let s = text::line_slice(rope, line);
                self.wraps.insert(line, Arc::new(wrap::relayout(&l, s, at, removed, inserted, key.0, key.1)));
            }
            return;
        }
        fn shift<T>(map: &mut HashMap<usize, T>, line: usize, old: usize, new: usize, keep_first: bool) {
            *map = map
                .drain()
                .filter(|(l, _)| *l < line || *l >= line + old || (keep_first && *l == line))
                .map(|(l, v)| if l >= line + old { (l + new - old, v) } else { (l, v) })
                .collect();
        }
        shift(&mut self.wraps, line, old, new, false);
        // The first line keeps its marks before the edit.
        shift(&mut self.marks, line, old, new, true);
    }
}

/// Lines kept in `Lines` before it starts over.
const MAX_WRAPS: usize = 4096;
const MAX_MARKS: usize = 256;

/// Lines longer than this keep column marks.
const LONG_LINE: usize = 16 * 1024;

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
    /// First line and first column shown, and rows of the first line
    /// scrolled past when wrapping.
    pub top: usize,
    pub top_row: usize,
    pub left: usize,
    /// Long lines wrap at the window's edge.
    pub wrap: bool,
    lines: RefCell<Lines>,
    single: Arc<Layout>,
    /// Terminal size.
    pub width: usize,
    pub height: usize,
    pub opts: Options,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Bytes `undo` and `redo` hold, as `step_bytes` counts them.
    history: usize,
    /// The state with every step in `undo` undone: 0, the text as opened,
    /// or the last step dropped from the history.
    base_id: u64,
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
    /// What is wrong with the file on disk, shown until it is put right.
    pub disk_note: Option<DiskNote>,
    /// The change on disk could not be read in: looked at again only once
    /// the file changes again.
    reload_failed: bool,
}

impl Editor {
    pub fn new(doc: Doc, opts: Options) -> Editor {
        let first = text::line_text(&doc.rope, 0).into_owned();
        let lang = lang::detect(&doc.path, &first);
        let hl = Highlighter::new(lang, doc.bytes);
        let wrap = opts.wrap.unwrap_or_else(|| prose(lang));
        Editor {
            doc,
            lang,
            hl,
            sel: Sel::default(),
            goal: None,
            top: 0,
            top_row: 0,
            left: 0,
            wrap,
            lines: RefCell::default(),
            single: Arc::new(Layout::single()),
            width: 80,
            height: 24,
            opts,
            undo: Vec::new(),
            redo: Vec::new(),
            history: 0,
            base_id: 0,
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
            disk_note: None,
            reload_failed: false,
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.doc.rope
    }

    /// Unsaved changes, or a file deleted on disk that a save makes again.
    pub fn modified(&self) -> bool {
        self.edited() || self.disk_note == Some(DiskNote::Deleted)
    }

    /// The text differs from what was read or last saved.
    fn edited(&self) -> bool {
        self.state_id() != self.saved_id
    }

    /// The step the text is at. Once the step that was saved has left the
    /// history no state has its id, so the text never counts as saved
    /// again until the next save.
    fn state_id(&self) -> u64 {
        self.undo.last().map_or(self.base_id, |s| s.id)
    }

    /// Bytes the undo history holds.
    pub fn history_bytes(&self) -> usize {
        self.history
    }

    pub fn tab(&self) -> usize {
        self.opts.tab_width.max(1)
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.clamp_top();
        (self.top, self.top_row) = (self.top, self.top_row).min(self.max_top());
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
        let (line, byte) = self.line_byte(pos);
        self.col_in(line, byte)
    }

    /// The line of char `pos` and its byte offset in that line.
    fn line_byte(&self, pos: usize) -> (usize, usize) {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        (line, rope.char_to_byte(pos) - rope.line_to_byte(line))
    }

    /// Char index of byte offset `byte` in line `line`.
    fn pos_of(&self, line: usize, byte: usize) -> usize {
        let rope = &self.doc.rope;
        rope.byte_to_char(rope.line_to_byte(line) + byte)
    }

    /// Runs `f` on the column marks of long line `line`.
    fn with_marks<R>(&self, line: usize, f: impl FnOnce(&mut Marks, ropey::RopeSlice) -> R) -> R {
        let mut lines = self.lines.borrow_mut();
        let tab = self.tab();
        if lines.version != self.version || lines.tab != tab || lines.marks.len() >= MAX_MARKS {
            if lines.version != self.version {
                lines.wraps.clear();
            }
            lines.version = self.version;
            lines.tab = tab;
            lines.marks.clear();
        }
        f(lines.marks.entry(line).or_default(), text::line_slice(&self.doc.rope, line))
    }

    /// Screen column of byte offset `byte` in line `line`.
    pub fn col_in(&self, line: usize, byte: usize) -> usize {
        let s = text::line_slice(&self.doc.rope, line);
        if s.len_bytes() <= LONG_LINE {
            return text::col_of_byte(&text::window(s, 0..s.len_bytes()), byte, self.tab());
        }
        let tab = self.tab();
        self.with_marks(line, |m, s| m.col_of_byte(s, byte, tab))
    }

    /// Byte offset in line `line` at screen column `col`: the start of the
    /// grapheme that covers it, or the line's end.
    pub fn byte_at_col_in(&self, line: usize, col: usize) -> usize {
        let s = text::line_slice(&self.doc.rope, line);
        if s.len_bytes() <= LONG_LINE {
            return text::byte_at_col(&text::window(s, 0..s.len_bytes()), col, self.tab());
        }
        let tab = self.tab();
        self.with_marks(line, |m, s| m.byte_at_col(s, col, tab))
    }

    /// Char index in `line` at screen column `col`.
    fn pos_at_col(&self, line: usize, col: usize) -> usize {
        self.pos_of(line, self.byte_at_col_in(line, col))
    }

    pub fn set_message(&mut self, text: impl Into<String>, tone: Tone) {
        self.message = Some((text.into(), tone));
    }

    /// The editor is asking whether to save before it quits.
    pub fn asking(&self) -> bool {
        matches!(self.mode, Mode::Close | Mode::Conflict { quit: true })
    }

    // ----- rows ----------------------------------------------------------------

    /// The rows of `line`: one when not wrapping.
    pub fn layout(&self, line: usize) -> Arc<Layout> {
        if !self.wrap {
            return self.single.clone();
        }
        let key = (self.text_cols(), self.tab());
        let mut lines = self.lines.borrow_mut();
        if lines.version != self.version || lines.key != key || lines.wraps.len() >= MAX_WRAPS {
            if lines.version != self.version {
                lines.marks.clear();
            }
            lines.version = self.version;
            lines.key = key;
            lines.wraps.clear();
        }
        lines
            .wraps
            .entry(line)
            .or_insert_with(|| Arc::new(wrap::layout_slice(text::line_slice(&self.doc.rope, line), key.0, key.1)))
            .clone()
    }

    fn rows_of(&self, line: usize) -> usize {
        if self.wrap { self.layout(line).rows() } else { 1 }
    }

    /// The line and row char `pos` shows on, and its column on that row.
    pub fn visual(&self, pos: usize) -> (usize, usize, usize) {
        let rope = &self.doc.rope;
        let line = rope.char_to_line(pos);
        if !self.wrap {
            return (line, 0, self.col_of(pos));
        }
        let byte = rope.char_to_byte(pos) - rope.line_to_byte(line);
        let (row, x) = self.layout(line).x_of_slice(text::line_slice(rope, line), byte, self.tab());
        (line, row, x)
    }

    /// The char on row `row` of `line` nearest to column `x`.
    fn pos_at(&self, line: usize, row: usize, x: usize) -> usize {
        if !self.wrap {
            return self.pos_at_col(line, x);
        }
        let layout = self.layout(line);
        let s = text::line_slice(&self.doc.rope, line);
        let byte = layout.byte_at_slice(s, row.min(layout.rows() - 1), x, self.tab());
        self.pos_of(line, byte)
    }

    /// The row `n` rows after (before, when negative) `at`, stopping at the
    /// ends of the text; and the rows actually moved.
    fn step(&self, at: (usize, usize), n: isize) -> ((usize, usize), usize) {
        let last = self.doc.rope.len_lines() - 1;
        if !self.wrap {
            let line = (at.0 as isize + n).clamp(0, last as isize) as usize;
            return ((line, 0), line.abs_diff(at.0));
        }
        let (mut line, mut row) = at;
        let mut moved = 0;
        while moved < n.unsigned_abs() {
            if n > 0 {
                if row + 1 < self.rows_of(line) {
                    row += 1;
                } else if line < last {
                    (line, row) = (line + 1, 0);
                } else {
                    break;
                }
            } else if row > 0 {
                row -= 1;
            } else if line > 0 {
                line -= 1;
                row = self.rows_of(line) - 1;
            } else {
                break;
            }
            moved += 1;
        }
        ((line, row), moved)
    }

    /// The line and row shown on text row `y` (from 0), if any.
    pub fn row_at(&self, y: usize) -> Option<(usize, usize)> {
        let (at, moved) = self.step((self.top, self.top_row), y as isize);
        if moved < y || (!self.wrap && self.top + y >= self.doc.rope.len_lines()) {
            return None;
        }
        Some(at)
    }

    /// The row after `at`, if there is one.
    pub fn next_row(&self, at: (usize, usize)) -> Option<(usize, usize)> {
        let (next, moved) = self.step(at, 1);
        (moved == 1).then_some(next)
    }

    /// The text row (from 0) row `at` shows on, if it is in view.
    pub fn screen_row(&self, at: (usize, usize)) -> Option<usize> {
        let top = (self.top, self.top_row);
        if at < top {
            return None;
        }
        if !self.wrap {
            return (at.0 - top.0 < self.text_rows()).then_some(at.0 - top.0);
        }
        let mut row = top;
        for y in 0..self.text_rows() {
            if row == at {
                return Some(y);
            }
            let (next, moved) = self.step(row, 1);
            if moved == 0 {
                break;
            }
            row = next;
        }
        None
    }

    /// Turns wrapping on or off.
    pub fn set_wrap(&mut self, on: bool) {
        self.wrap = on;
        self.left = 0;
        self.top_row = 0;
        self.goal = None;
        self.scroll_to_cursor();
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
                    Mode::Conflict { quit } => self.conflict_key(key, quit),
                }
            }
            Event::PasteTooLarge => self.set_message(
                format!("Not pasted: larger than {} MB", crate::input::PASTE_MAX >> 20),
                Tone::Error,
            ),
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
                Mode::Close | Mode::Conflict { .. } => {}
            },
            Event::Mouse(mouse) => self.mouse(mouse, now),
            Event::Focus(true) => self.check_disk(),
            Event::Focus(false) => {}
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
            (Code::Left, Mods::CMD) | (Code::Home, Mods::NONE) => self.move_to(shift, |e, p| e.home(p)),
            (Code::Right, Mods::CMD) | (Code::End, Mods::NONE) => self.move_to(shift, |e, p| e.end(p)),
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
                self.goal = None;
            }
            // Option+Z, as NyX sends it with Option as Alt.
            (Code::Char('z' | 'Z'), Mods::ALT) => {
                self.set_wrap(!self.wrap);
                self.set_message(if self.wrap { "Wrapping long lines" } else { "Not wrapping long lines" }, Tone::Info);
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
                self.save_then(false);
            }
            'z' if shift => self.redo(),
            'z' => self.undo(),
            'y' if !cmd => self.redo(),
            'c' if cmd => self.copy(false),
            'x' if cmd => self.copy(true),
            'a' if cmd => {
                self.group_break = true;
                self.goal = None;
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
        let (line, byte) = self.line_byte(pos);
        if byte == 0 {
            return pos - 1;
        }
        self.pos_of(line, text::prev_boundary_in(text::line_slice(&self.doc.rope, line), byte))
    }

    fn right(&self, pos: usize) -> usize {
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
    fn word_left(&self, pos: usize) -> usize {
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
    fn word_right(&self, pos: usize) -> usize {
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
    fn home(&self, pos: usize) -> usize {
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
    fn end(&self, pos: usize) -> usize {
        let (line, row, _) = self.visual(pos);
        let end = self.before_cr(self.pos_at(line, row, usize::MAX));
        if pos != end { end } else { self.line_end_of(pos) }
    }

    /// The line's start, or the end of the line before when already there.
    fn line_start_or_join(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let start = rope.line_to_char(rope.char_to_line(pos));
        if pos == start { pos.saturating_sub(1) } else { start }
    }

    fn line_end_or_join(&self, pos: usize) -> usize {
        let rope = &self.doc.rope;
        let end = self.line_end_of(pos);
        let full = text::line_end(rope, rope.char_to_line(pos));
        if pos >= end { (full + 1).min(rope.len_chars()) } else { end }
    }

    /// The next (or previous) blank line, or the end of the text.
    fn paragraph(&self, pos: usize, down: bool) -> usize {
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

    /// Up and Down: by row, wrapped rows too, keeping the column.
    fn move_v(&mut self, extend: bool, dir: isize) {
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

    fn page(&mut self, extend: bool, dir: isize) {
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
    fn max_top(&self) -> (usize, usize) {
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
    fn reveal(&mut self, part: usize) {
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
        let at = rope.char_to_byte(range.start) - rope.line_to_byte(line);
        let old = removed.matches('\n').count() + 1;
        let new = text.matches('\n').count() + 1;
        rope.remove(range.clone());
        rope.insert(range.start, text);
        self.hl.edited(line, old, new);
        let key = (self.text_cols(), self.tab());
        self.lines.get_mut().edited(&self.doc.rope, self.version, key, line, old, new, at, removed.len(), text.len());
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
    fn newline(&mut self) {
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

    /// Saves, unless the file changed on disk: then asks first. Whether the
    /// file now holds the text.
    pub fn save(&mut self) -> bool {
        self.save_then(false)
    }

    /// Saves, and with `quit` quits once saved (also after the question
    /// about a file changed on disk).
    fn save_then(&mut self, quit: bool) -> bool {
        let saved = match self.doc.disk(false) {
            Some(Disk::Changed(bytes, stamp)) if bytes != self.doc.encode() => {
                if self.edited() {
                    self.disk_note = Some(DiskNote::Changed);
                    self.mode = Mode::Conflict { quit };
                    return false;
                }
                // Nothing of ours to write over the newer file.
                self.reload(bytes, stamp)
            }
            // Changed into what the buffer holds: nothing to ask.
            Some(Disk::Changed(bytes, stamp)) => {
                self.doc.based_on(&bytes, stamp);
                self.write()
            }
            // Changed into a file too large to read: ask, edited or not.
            Some(Disk::TooBig(_)) => {
                self.disk_note = Some(DiskNote::Changed);
                self.mode = Mode::Conflict { quit };
                return false;
            }
            _ => self.write(),
        };
        if !saved {
            return false;
        }
        if quit {
            self.quit = true;
        }
        true
    }

    fn write(&mut self) -> bool {
        match self.doc.save() {
            Ok(()) => {
                self.saved_id = self.state_id();
                self.group_break = true;
                self.disk_note = None;
                self.set_message("Saved", Tone::Good);
                true
            }
            Err(err) => {
                self.set_message(format!("Cannot save: {err}"), Tone::Error);
                false
            }
        }
    }

    /// The file changed on disk and the buffer has changes: (O)verwrite,
    /// (R)eload and lose them, or Esc.
    fn conflict_key(&mut self, key: Key, quit: bool) {
        let plain = key.mods.base() == Mods::NONE;
        match key.code {
            Code::Char('o' | 'O') if plain => {
                self.mode = Mode::Edit;
                if self.write() && quit {
                    self.quit = true;
                }
            }
            Code::Char('r' | 'R') if plain => {
                self.mode = Mode::Edit;
                let ok = match self.doc.read_now() {
                    Ok((bytes, stamp)) => self.reload(bytes, stamp),
                    Err(err) => {
                        self.reload_failed = true;
                        self.set_message(format!("Cannot reload: {err}"), Tone::Error);
                        false
                    }
                };
                if ok && quit {
                    self.quit = true;
                }
            }
            Code::Esc => self.mode = Mode::Edit,
            // Closing while asking: the answer then closes too.
            Code::Char('w' | 'W' | 'q' | 'Q') if matches!(key.mods.base(), Mods::CMD | Mods::CTRL) => {
                self.mode = Mode::Conflict { quit: true };
            }
            _ => {}
        }
    }

    /// Looks whether the file changed on disk (a stat; it is read only when
    /// that has changed since the last look) and acts: a buffer without
    /// changes is reloaded, one with changes gets a notice.
    pub fn check_disk(&mut self) {
        // The changes that held a reload back are undone: read it now. A
        // reload that failed is not tried again until the file changes.
        if self.disk_note == Some(DiskNote::Changed) && !self.edited() && !self.reload_failed {
            self.doc.look_again();
        }
        let Some(disk) = self.doc.disk(true) else {
            return;
        };
        self.reload_failed = false;
        match disk {
            Disk::Same => self.disk_note = None,
            Disk::Gone => self.disk_note = Some(DiskNote::Deleted),
            Disk::TooBig(size) => {
                self.disk_note = Some(DiskNote::Changed);
                if !self.edited() {
                    self.reload_failed = true;
                    self.set_message(format!("Cannot reload: {}", OpenError::TooBig(size)), Tone::Error);
                }
            }
            Disk::Changed(bytes, stamp) => {
                if bytes == self.doc.encode() {
                    // Changed into what the buffer holds.
                    self.doc.based_on(&bytes, stamp);
                    self.saved_id = self.state_id();
                    self.disk_note = None;
                } else if self.edited() {
                    self.disk_note = Some(DiskNote::Changed);
                } else {
                    self.reload(bytes, stamp);
                }
            }
        }
    }

    /// Puts `bytes`, the file as read now, in the buffer as one undo step
    /// (undo gives back what was there). The cursor keeps its line and
    /// column, the view its place.
    fn reload(&mut self, bytes: Vec<u8>, stamp: Stamp) -> bool {
        let fresh = match Doc::from_bytes(self.doc.path.clone(), bytes.clone()) {
            Ok(doc) => doc,
            Err(err) => {
                self.disk_note = Some(DiskNote::Changed);
                self.reload_failed = true;
                self.set_message(format!("Cannot reload: {err}"), Tone::Error);
                return false;
            }
        };
        let rope = &self.doc.rope;
        let line_col = |p: usize| {
            let line = rope.char_to_line(p);
            (line, p - rope.line_to_char(line))
        };
        let (head, anchor) = (line_col(self.sel.head), line_col(self.sel.anchor));
        let view = (self.top, self.top_row, self.left);
        let old: String = rope.to_string();
        let new: String = fresh.rope.to_string();
        // Only what differs: a small undo step, and colours kept elsewhere.
        let prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
        let prefix = (0..=prefix).rev().find(|&i| old.is_char_boundary(i) && new.is_char_boundary(i)).unwrap_or(0);
        let room = old.len().min(new.len()) - prefix;
        let suffix = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
        let suffix = (0..=suffix)
            .rev()
            .find(|&i| old.is_char_boundary(old.len() - i) && new.is_char_boundary(new.len() - i))
            .unwrap_or(0);
        let from = text::byte_to_char(&old, prefix);
        let to = from + old[prefix..old.len() - suffix].chars().count();
        let before = self.sel;
        let mut changes = Vec::new();
        self.replace(&mut changes, from..to, &new[prefix..new.len() - suffix]);
        self.group_break = true;
        let format = [(self.doc.ending, self.doc.bom), (fresh.ending, fresh.bom)];
        let id = self.state_id();
        self.commit(changes, before, Kind::Other);
        // Undo puts the old line ending and byte order mark back too; a
        // change of only those is a step of its own.
        if format[0] != format[1] {
            if self.state_id() == id {
                let id = self.next_id;
                self.next_id += 1;
                let sel = self.sel;
                self.history -= self.redo.iter().map(step_bytes).sum::<usize>();
                self.redo.clear();
                self.undo.push(Step { changes: Vec::new(), before: sel, after: sel, kind: Kind::Other, id, format: None });
            }
            if let Some(step) = self.undo.last_mut() {
                step.format = Some(format);
            }
        }
        self.saved_id = self.state_id();
        self.doc.ending = fresh.ending;
        self.doc.bom = fresh.bom;
        self.doc.indent = fresh.indent;
        self.doc.bytes = fresh.bytes;
        self.doc.based_on(&bytes, stamp);
        let rope = &self.doc.rope;
        let at = |(line, col): (usize, usize)| {
            let line = line.min(rope.len_lines() - 1);
            let pos = rope.line_to_char(line) + col.min(text::line_len(rope, line));
            // Not inside a grapheme cluster.
            let text = text::line_text(rope, line);
            let start = rope.line_to_char(line);
            let byte = text::char_to_byte(&text, pos - start);
            let byte = text.grapheme_indices(true).map(|(i, _)| i).take_while(|&i| i <= byte).last().unwrap_or(0);
            start + text::byte_to_char(&text, if pos - start >= text::line_len(rope, line) { text.len() } else { byte })
        };
        self.sel = Sel { anchor: at(anchor), head: at(head) };
        (self.top, self.top_row, self.left) = view;
        self.clamp_top();
        (self.top, self.top_row) = (self.top, self.top_row).min(self.max_top());
        self.scroll_to_cursor();
        self.goal = None;
        self.drag = None;
        self.disk_note = None;
        if self.mode == Mode::Find {
            self.search(false);
        }
        self.set_message("Reloaded", Tone::Good);
        true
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
            self.save_then(true);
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

    fn mouse(&mut self, m: Mouse, now: Instant) {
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

/// Blanks around a line, as `text::indent_of` counts them.
/// Blanks, and a CR that ends a line in a mostly-LF file.
const BLANK: [char; 3] = [' ', '\t', '\r'];

/// Whether `rest` starts with line comment `token`. A token that ends in a
/// letter (`REM`) is a word: any case, followed by a blank or nothing.
fn starts_with_comment(rest: &str, token: &str) -> bool {
    if !token.ends_with(|c: char| c.is_ascii_alphabetic()) {
        return rest.starts_with(token);
    }
    rest.get(..token.len()).is_some_and(|t| t.eq_ignore_ascii_case(token))
        && rest[token.len()..].chars().next().is_none_or(char::is_whitespace)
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

#[cfg(test)]
mod tests;
