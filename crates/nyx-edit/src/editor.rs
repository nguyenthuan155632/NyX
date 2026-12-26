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
use crate::reviewed::Mark;
use crate::text::{self, Class, Marks};
use crate::wrap::{self, Layout};

mod editing;
mod files;
mod find;
mod mouse;
mod moving;
mod reviewed;

use editing::BLANK;
pub use find::fold;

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
    /// What NyX points at of the text.
    pub(crate) pins: crate::pointing::pins::Pins,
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
    /// The lines of a review the app asked for.
    mark: Option<Mark>,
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
            pins: Default::default(),
            mode: Mode::Edit,
            message: None,
            find: Find::default(),
            clipboard: None,
            quit: false,
            last_click: None,
            drag: None,
            disk_note: None,
            reload_failed: false,
            mark: None,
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
            Event::Show(show) => self.show(show),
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
                self.mark = None;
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
}

#[cfg(test)]
mod reviewed_tests;
#[cfg(test)]
mod tests;
