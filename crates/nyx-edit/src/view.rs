//! Drawing: the editor's state to escape sequences.
//!
//! Each frame is composed row by row and only rows that differ from the
//! last frame are written, inside a synchronized update (mode 2026). Text
//! rows keep the terminal's default background so the window's glass shows
//! through; only the title and status bars have a fill of their own.

use std::fmt::Write as _;

use crate::editor::{DiskNote, Editor, Mode, Tone};
use crate::highlight::{Span, Style};
use crate::text;
use unicode_segmentation::UnicodeSegmentation;

type Rgb = [u8; 3];

const fn rgb(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// NyX's bar colours (src/ui.rs).
const BAR: Rgb = rgb(0x1F222B);
const BAR_TEXT: Rgb = rgb(0xC9CDD8);
const MUTED: Rgb = rgb(0x8D93A3);
const BRIGHT: Rgb = rgb(0xECEFF8);
const MINT: Rgb = rgb(0x7FD6B0);
const RED: Rgb = rgb(0xFF7A85);
const YELLOW: Rgb = rgb(0xF0C674);
/// Line numbers away from the cursor.
const NUMBER: Rgb = rgb(0x5E6475);
/// Find matches other than the current one.
const MATCH: Rgb = rgb(0x4A3F22);

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
struct Pen {
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    bold: bool,
    italic: bool,
}

impl Pen {
    fn fg(fg: Rgb) -> Pen {
        Pen { fg: Some(fg), ..Pen::default() }
    }
    fn on(self, bg: Rgb) -> Pen {
        Pen { bg: Some(bg), ..self }
    }
    fn bold(self) -> Pen {
        Pen { bold: true, ..self }
    }
}

/// One row being composed.
struct Row {
    s: String,
    pen: Pen,
    cols: usize,
    width: usize,
}

impl Row {
    fn new(width: usize) -> Row {
        Row { s: String::from("\x1b[0m"), pen: Pen::default(), cols: 0, width }
    }

    fn room(&self) -> usize {
        self.width.saturating_sub(self.cols)
    }

    fn set(&mut self, pen: Pen) {
        if pen == self.pen {
            return;
        }
        self.pen = pen;
        self.s.push_str("\x1b[0");
        if pen.bold {
            self.s.push_str(";1");
        }
        if pen.italic {
            self.s.push_str(";3");
        }
        if let Some([r, g, b]) = pen.fg {
            let _ = write!(self.s, ";38;2;{r};{g};{b}");
        }
        if let Some([r, g, b]) = pen.bg {
            let _ = write!(self.s, ";48;2;{r};{g};{b}");
        }
        self.s.push('m');
    }

    /// Text of `width` cells, left out when it does not fit.
    fn put(&mut self, pen: Pen, s: &str, width: usize) {
        if width > self.room() {
            return;
        }
        self.set(pen);
        self.s.push_str(s);
        self.cols += width;
    }

    fn spaces(&mut self, pen: Pen, n: usize) {
        let n = n.min(self.room());
        self.set(pen);
        self.s.extend(std::iter::repeat_n(' ', n));
        self.cols += n;
    }

    /// Plain text cut to the room left (and to `max` cells).
    fn text(&mut self, pen: Pen, s: &str, max: usize) {
        let max = max.min(self.room());
        let mut used = 0;
        self.set(pen);
        for g in s.graphemes(true) {
            let (shown, w) = bar_glyph(g);
            if used + w > max {
                break;
            }
            self.s.push_str(shown);
            used += w;
        }
        self.cols += used;
    }

    /// The rest of the row: filled with `pen`'s background, or erased.
    fn finish(mut self, fill: Option<Pen>) -> String {
        match fill {
            Some(pen) => {
                let n = self.room();
                self.spaces(pen, n);
            }
            None => {
                self.set(Pen::default());
                // At the last column EL would erase the last character.
                if self.cols < self.width {
                    self.s.push_str("\x1b[K");
                }
            }
        }
        self.s.push_str("\x1b[0m");
        self.s
    }
}

/// What a bar draws for grapheme `g` and the cells it takes: a control
/// character (a tab too, and CR LF as one) shows as its caret form.
fn bar_glyph(g: &str) -> (&str, usize) {
    match g.chars().next().and_then(text::control_glyph) {
        Some(glyph) => (glyph, text::line_width(glyph, 1)),
        None => (g, text::grapheme_width(g, 0, 1)),
    }
}

/// Cells `s` takes on a bar.
fn width_of(s: &str) -> usize {
    s.graphemes(true).map(|g| bar_glyph(g).1).sum()
}

pub struct Screen {
    rows: Vec<String>,
    cursor: Option<(usize, usize)>,
    size: (usize, usize),
    /// The file's directory as shown in the title.
    pub dir: String,
}

impl Screen {
    pub fn new(dir: String) -> Screen {
        Screen { rows: Vec::new(), cursor: None, size: (0, 0), dir }
    }

    /// The next frame redraws everything.
    pub fn invalidate(&mut self) {
        self.rows.clear();
        self.size = (0, 0);
    }

    /// Appends to `out` what brings the terminal to the editor's state;
    /// nothing when it already shows it.
    pub fn draw(&mut self, ed: &mut Editor, out: &mut Vec<u8>) {
        let (width, height) = (ed.width, ed.height);
        let mut body = String::new();
        if self.size != (width, height) {
            self.size = (width, height);
            self.rows.clear();
            body.push_str("\x1b[0m\x1b[2J");
        }
        let rows = compose(ed, &self.dir);
        self.rows.resize(rows.len(), String::new());
        let mut wrote = !body.is_empty();
        for (y, row) in rows.into_iter().enumerate() {
            if self.rows[y] != row {
                let _ = write!(body, "\x1b[{};1H", y + 1);
                body.push_str(&row);
                self.rows[y] = row;
                wrote = true;
            }
        }
        let cursor = cursor_cell(ed);
        if !wrote && cursor == self.cursor {
            return;
        }
        self.cursor = cursor;
        out.extend_from_slice(b"\x1b[?2026h\x1b[?25l");
        out.extend_from_slice(body.as_bytes());
        if let Some((x, y)) = cursor {
            out.extend_from_slice(format!("\x1b[{};{}H\x1b[?25h", y + 1, x + 1).as_bytes());
        }
        out.extend_from_slice(b"\x1b[?2026l");
    }
}

/// Where the terminal's cursor goes: at the insertion point (input methods
/// draw what they compose there), or in the find and go-to fields.
fn cursor_cell(ed: &Editor) -> Option<(usize, usize)> {
    let last = ed.height.checked_sub(1)?;
    if ed.height < 3 {
        return None;
    }
    match &ed.mode {
        Mode::Edit => {
            let (line, row, col) = ed.visual(ed.sel.head);
            let y = ed.screen_row((line, row))?;
            if col < ed.left || col >= ed.left + ed.text_cols() {
                return None;
            }
            let x = ed.gutter() + col - ed.left;
            (x < ed.width).then_some((x, 1 + y))
        }
        Mode::Find => Some(((PROMPT_PAD + width_of(FIND) + width_of(&ed.find.query)).min(ed.width.saturating_sub(1)), last)),
        Mode::GoTo(text) => Some(((PROMPT_PAD + width_of(GOTO) + text.len()).min(ed.width.saturating_sub(1)), last)),
        Mode::Close | Mode::Conflict { .. } => None,
    }
}

const PROMPT_PAD: usize = 1;
const FIND: &str = "Find  ";
const GOTO: &str = "Go to line  ";

fn compose(ed: &mut Editor, dir: &str) -> Vec<String> {
    let (width, height) = (ed.width, ed.height);
    if height < 3 {
        return vec![Row::new(width).finish(None); height];
    }
    let mut rows = Vec::with_capacity(height);
    rows.push(title(ed, dir));
    let ready = ed.hl.ready();
    ed.hl.begin_frame();
    ed.clamp_top();
    let mut at = Some((ed.top, ed.top_row));
    let mut line: Option<Line> = None;
    let text_rows = ed.text_rows();
    for y in 0..text_rows {
        let Some((l, r)) = at else {
            rows.push(Row::new(width).finish(None));
            continue;
        };
        if line.as_ref().is_none_or(|x| x.line != l) {
            line = Some(Line::new(ed, l, ready, r, text_rows - y));
        }
        rows.push(text_row(ed, line.as_ref().unwrap(), r));
        at = ed.next_row((l, r));
    }
    ed.hl.end_frame();
    rows.push(status(ed));
    rows
}

fn title(ed: &Editor, dir: &str) -> String {
    let mut row = Row::new(ed.width);
    let bar = Pen::fg(BAR_TEXT).on(BAR);
    let muted = Pen::fg(MUTED).on(BAR);
    let name = ed.doc.file_name();
    let lang = ed.lang.name;
    let right = width_of(lang) + 2;
    let room = ed.width.saturating_sub(right);
    row.spaces(bar, 1);
    row.text(Pen::fg(BRIGHT).on(BAR).bold(), &name, room.saturating_sub(2));
    if ed.modified() {
        row.text(Pen::fg(MINT).on(BAR), " ●", room.saturating_sub(row.cols));
    }
    if ed.doc.new_file {
        row.text(muted, "  new file", room.saturating_sub(row.cols));
    }
    let left = room.saturating_sub(row.cols + 2);
    if !dir.is_empty() && left > 4 {
        row.spaces(bar, 2);
        // A long directory loses its start.
        let w = width_of(dir);
        if w <= left {
            row.text(muted, dir, left);
        } else {
            let mut cut = 0;
            for (i, _) in dir.char_indices() {
                if width_of(&dir[i..]) < left {
                    cut = i;
                    break;
                }
            }
            row.text(muted, "…", 1);
            row.text(muted, &dir[cut..], left - 1);
        }
    }
    let pad = room.saturating_sub(row.cols);
    row.spaces(bar, pad);
    row.text(muted, lang, right);
    row.finish(Some(bar))
}

fn status(ed: &Editor) -> String {
    let mut row = Row::new(ed.width);
    let bar = Pen::fg(BAR_TEXT).on(BAR);
    let muted = Pen::fg(MUTED).on(BAR);
    row.spaces(bar, PROMPT_PAD);
    let mut right = String::new();
    match &ed.mode {
        Mode::Find => {
            row.text(muted, FIND, usize::MAX);
            row.text(bar, &ed.find.query, usize::MAX);
            if !ed.find.query.is_empty() {
                right = match (ed.find.matches.len(), ed.find.current) {
                    (0, _) => "No results".into(),
                    (n, Some(i)) => format!("{} of {n}{}", i + 1, if ed.find.capped { "+" } else { "" }),
                    (n, None) => format!("{n}{} found", if ed.find.capped { "+" } else { "" }),
                };
            }
        }
        Mode::GoTo(text) => {
            row.text(muted, GOTO, usize::MAX);
            row.text(bar, text, usize::MAX);
            right = format!("1 to {}", ed.rope().len_lines());
        }
        Mode::Close => {
            row.text(Pen::fg(YELLOW).on(BAR), "Save changes?", usize::MAX);
            row.text(muted, "  (Enter) save · (D) discard · (Esc) cancel", usize::MAX);
        }
        Mode::Conflict { .. } => {
            row.text(Pen::fg(YELLOW).on(BAR), "File changed on disk:", usize::MAX);
            row.text(muted, "  (O) overwrite · (R) reload and lose changes · (Esc) cancel", usize::MAX);
        }
        Mode::Edit => {
            let rope = ed.rope();
            let line = ed.cursor_line();
            let col = ed.col_of(ed.sel.head);
            row.text(bar, &format!("Ln {}, Col {}", line + 1, col + 1), usize::MAX);
            if !ed.sel.is_empty() {
                let r = ed.sel.range();
                let lines = rope.char_to_line(r.end) - rope.char_to_line(r.start) + 1;
                let text = if lines > 1 {
                    format!("  ({} selected, {lines} lines)", r.len())
                } else {
                    format!("  ({} selected)", r.len())
                };
                row.text(muted, &text, usize::MAX);
            }
            if let Some(note) = ed.disk_note {
                let text = match note {
                    DiskNote::Changed => "File changed on disk",
                    DiskNote::Deleted => "Deleted on disk",
                };
                row.spaces(bar, 3);
                row.text(Pen::fg(YELLOW).on(BAR), text, usize::MAX);
            }
            if let Some((text, tone)) = &ed.message {
                let pen = match tone {
                    Tone::Info => bar,
                    Tone::Good => Pen::fg(MINT).on(BAR),
                    Tone::Error => Pen::fg(RED).on(BAR),
                };
                row.spaces(bar, 3);
                row.text(pen, text, usize::MAX);
            }
            let encoding = if ed.doc.bom { "UTF-8 BOM" } else { "UTF-8" };
            right = format!("{}   {}   {encoding}", ed.doc.indent.label(), ed.doc.ending.name());
            if ed.wrap {
                right.insert_str(0, "Wrap   ");
            }
        }
    }
    let w = width_of(&right) + PROMPT_PAD;
    if !right.is_empty() && row.cols + 2 + w <= ed.width {
        let pad = ed.width - w - row.cols;
        row.spaces(bar, pad);
        row.text(muted, &right, usize::MAX);
    }
    row.finish(Some(bar))
}

/// What the rows of one line need, worked out once for them all. Only
/// the part of the line those rows show is read, so a long line costs
/// what is on screen.
struct Line {
    line: usize,
    /// Bytes in the line.
    len: usize,
    /// The part shown, from byte `base` of the line, at column `base_col`
    /// when not wrapping.
    text: String,
    base: usize,
    base_col: usize,
    layout: std::sync::Arc<crate::wrap::Layout>,
    spans: Vec<Span>,
    /// Bytes selected, and whether the selection runs on past the end.
    selected: std::ops::Range<usize>,
    newline_selected: bool,
    matches: Vec<std::ops::Range<usize>>,
}

impl Line {
    /// Line `line`, drawn from its row `row` for at most `rows` rows.
    fn new(ed: &mut Editor, line: usize, ready: bool, row: usize, rows: usize) -> Line {
        let layout = ed.layout(line);
        let rope = &ed.doc.rope;
        let s = text::line_slice(rope, line);
        let len = s.len_bytes();
        let (base, end, base_col) = if ed.wrap {
            let last = (row + rows).min(layout.rows());
            (layout.starts[row.min(layout.rows() - 1)], layout.starts.get(last).copied().unwrap_or(len), 0)
        } else {
            // From the grapheme under the left edge to the one under the right.
            let base = ed.byte_at_col_in(line, ed.left);
            let right = ed.byte_at_col_in(line, ed.left + ed.text_cols());
            (base, text::next_boundary_in(s, right), ed.col_in(line, base))
        };
        let text = text::window(s, base..end).into_owned();
        let start = rope.line_to_char(line);
        let chars = s.len_chars();
        let byte = |c: usize| s.char_to_byte(c.saturating_sub(start).min(chars));
        let sel = ed.sel.range();
        let selected = byte(sel.start)..byte(sel.end);
        let newline_selected = sel.start <= start + chars && sel.end > start + chars;
        let mut matches = Vec::new();
        if ed.mode == Mode::Find {
            let (from, to) = (start + s.byte_to_char(base), start + s.byte_to_char(end));
            let first = ed.find.matches.partition_point(|m| m.end <= from);
            for m in ed.find.matches[first..].iter().take_while(|m| m.start <= to) {
                matches.push(byte(m.start)..byte(m.end));
            }
        }
        let spans = if ready { ed.hl.spans(rope, line).map(<[Span]>::to_vec).unwrap_or_default() } else { Vec::new() };
        Line { line, len, text, base, base_col, layout, spans, selected, newline_selected, matches }
    }
}

/// Row `r` of a line: the line number on its first row, then the text.
fn text_row(ed: &Editor, l: &Line, r: usize) -> String {
    let mut row = Row::new(ed.width);
    let gutter = ed.gutter();
    // Without room for the line numbers and a column of text the rows
    // stay blank; the bars still show.
    if ed.width <= gutter {
        return row.finish(None);
    }
    if r == 0 {
        let current = l.line == ed.cursor_line();
        let number = format!("{:>w$}", l.line + 1, w = gutter - 3);
        row.spaces(Pen::default(), 1);
        row.put(Pen::fg(if current { BAR_TEXT } else { NUMBER }), &number, number.len());
        row.spaces(Pen::default(), 2);
    } else {
        row.spaces(Pen::default(), gutter);
    }
    let range = l.layout.range(r, l.len);
    let last = r + 1 == l.layout.rows();
    let spans = &l.spans;
    let tab = ed.tab();
    let left = ed.left;
    let selection = ed.opts.selection;
    let text_cols = ed.text_cols();
    let indent = l.layout.indent_of(r);
    row.spaces(Pen::default(), indent);
    // The part of the row in the text read: all of it when wrapping.
    let from = range.start.max(l.base);
    let to = range.end.min(l.base + l.text.len()).max(from);
    let mut span_at = spans.partition_point(|sp| sp.end <= from);
    let mut col = if from == range.start { indent } else { l.base_col };
    for (i, g) in l.text[from - l.base..to - l.base].grapheme_indices(true) {
        let i = from + i;
        if col >= left + text_cols {
            break;
        }
        let w = text::grapheme_width(g, col, tab);
        while span_at < spans.len() && spans[span_at].end <= i {
            span_at += 1;
        }
        let style = spans.get(span_at).filter(|sp| sp.start <= i).map_or(Style::default(), |sp| sp.style);
        let mut pen = Pen { fg: style.fg, bg: None, bold: style.bold, italic: style.italic };
        if l.selected.contains(&i) {
            pen.bg = Some(selection);
        } else if l.matches.iter().any(|m| m.contains(&i)) {
            pen.bg = Some(MATCH);
        }
        if col + w <= left {
            col += w;
            continue;
        }
        if col < left || col + w > left + text_cols {
            // Cut by an edge: the visible part as blanks.
            let visible = (col + w).min(left + text_cols) - col.max(left);
            row.spaces(Pen { fg: None, ..pen }, visible);
            col += w;
            continue;
        }
        if g == "\t" {
            row.spaces(pen, w);
        } else if let Some(glyph) = g.chars().next().and_then(text::control_glyph) {
            row.put(Pen { fg: Some(MUTED), ..pen }, glyph, w);
        } else {
            row.put(pen, g, w);
        }
        col += w;
    }
    if last && l.newline_selected && col >= left && col < left + text_cols {
        row.spaces(Pen { bg: Some(selection), ..Pen::default() }, 1);
    }
    row.finish(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Doc;
    use crate::editor::Options;
    use crate::input::{Code, Event, Key, Mods};
    use std::time::Instant;

    fn editor(name: &str, text: &str, width: usize, height: usize) -> Editor {
        let doc = Doc::from_bytes(name.into(), text.as_bytes().to_vec()).unwrap();
        let mut ed = Editor::new(doc, Options::default());
        ed.resize(width, height);
        ed
    }

    /// Draws into nyx-vt's terminal model and reads the screen back.
    struct Term {
        term: nyx_vt::Terminal,
        screen: Screen,
    }

    impl Term {
        fn new(width: usize, height: usize) -> Term {
            Term {
                term: nyx_vt::Terminal::new(width, height, nyx_vt::Config::default()),
                screen: Screen::new("~/src".into()),
            }
        }

        fn draw(&mut self, ed: &mut Editor) -> Vec<u8> {
            let mut out = Vec::new();
            self.screen.draw(ed, &mut out);
            self.term.advance(&out);
            out
        }

        fn row(&self, y: usize) -> String {
            let mut s = String::new();
            for cell in self.term.viewport_row(y).cells() {
                if cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
                    continue;
                }
                s.push(cell.ch);
            }
            s.trim_end().to_string()
        }

        fn cell(&self, x: usize, y: usize) -> nyx_vt::Cell {
            self.term.viewport_row(y).cells()[x]
        }
    }

    fn key(ed: &mut Editor, code: Code, mods: Mods) {
        ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
    }

    #[test]
    fn draws_title_gutter_text_and_status() {
        let mut ed = editor("notes.txt", "hello\n日本 wide\n\tx\n", 40, 6);
        let mut t = Term::new(40, 6);
        t.draw(&mut ed);
        let title = t.row(0);
        assert!(title.starts_with(" notes.txt"), "{title:?}");
        assert!(title.contains("~/src"), "{title:?}");
        assert!(title.ends_with("Plain Text"), "{title:?}");
        assert_eq!(t.row(1), "   1  hello");
        assert_eq!(t.row(2), "   2  日本 wide");
        assert_eq!(t.row(3), "   3      x");
        assert_eq!(t.row(4), "   4");
        let status = t.row(5);
        assert!(status.starts_with(" Ln 1, Col 1"), "{status:?}");
        assert!(status.ends_with("Wrap   Tabs   LF   UTF-8"), "{status:?}");
        // The wide characters take two cells each.
        assert_eq!(t.cell(6, 2).ch, '日');
        assert!(t.cell(6, 2).flags.contains(nyx_vt::Flags::WIDE));
        assert_eq!(t.cell(8, 2).ch, '本');
        assert_eq!(t.cell(11, 2).ch, 'w');
        // Bars have their fill; the text rows keep the default background.
        assert_eq!(t.cell(39, 0).bg, nyx_vt::Color::rgb(0x1F, 0x22, 0x2B));
        assert_eq!(t.cell(20, 1).bg, nyx_vt::Color::DEFAULT);
        // The cursor is at the insertion point.
        assert_eq!({ let c = t.term.cursor(); (c.line, c.col) }, (1, 6));
    }

    #[test]
    fn scrolls_sideways_with_wide_characters() {
        let long = format!("{}日本語のテキスト end", "a".repeat(30));
        let mut ed = editor("w.rs", &long, 30, 4);
        let mut t = Term::new(30, 4);
        key(&mut ed, Code::End, Mods::NONE);
        t.draw(&mut ed);
        // The view has moved so the end of the line shows.
        assert!(ed.left > 0);
        let row = t.row(1);
        assert!(row.ends_with(" end"), "{row:?}");
        assert!(row.starts_with("   1  "), "{row:?}");
        // Every cell of the text area is either text or a blank, never
        // half a wide character.
        for x in 6..30 {
            let c = t.cell(x, 1);
            if c.flags.contains(nyx_vt::Flags::WIDE) {
                assert!(x + 1 < 30);
            }
        }
        let (row_y, col) = { let c = t.term.cursor(); (c.line, c.col) };
        assert_eq!(row_y, 1);
        assert_eq!(col, 6 + ed.col_of(ed.sel.head) - ed.left);
        // A wide character cut by the left edge shows as a blank: scroll
        // so the edge falls in the middle of one.
        ed.left = 31;
        t.draw(&mut ed);
        assert_eq!(t.cell(6, 1).ch, ' ');
        assert_eq!(t.cell(7, 1).ch, '本');
    }

    #[test]
    fn selection_and_find_are_drawn() {
        let mut ed = editor("a.txt", "one two one\nthree\n", 30, 5);
        let mut t = Term::new(30, 5);
        key(&mut ed, Code::Right, Mods::SHIFT);
        key(&mut ed, Code::Right, Mods::SHIFT);
        t.draw(&mut ed);
        let sel = nyx_vt::Color::rgb(0x26, 0x32, 0x4F);
        assert_eq!(t.cell(6, 1).bg, sel);
        assert_eq!(t.cell(7, 1).bg, sel);
        assert_eq!(t.cell(8, 1).bg, nyx_vt::Color::DEFAULT);
        assert!(t.row(4).contains("(2 selected)"));
        key(&mut ed, Code::Char('f'), Mods::CMD);
        t.draw(&mut ed);
        assert!(t.row(4).starts_with(" Find  on"), "{:?}", t.row(4));
        assert!(t.row(4).ends_with("1 of 2"), "{:?}", t.row(4));
        // The other match has the match fill.
        assert_eq!(t.cell(14, 1).bg, nyx_vt::Color::rgb(0x4A, 0x3F, 0x22));
    }

    #[test]
    fn wrapped_rows_are_drawn_under_their_line() {
        // Ten text columns: nine for text.
        let mut ed = editor("a.md", "aaaa bbbb cccc dddd\n  - item one two three\nend\n", 16, 9);
        assert!(ed.wrap);
        let mut t = Term::new(16, 9);
        t.draw(&mut ed);
        assert_eq!(t.row(1), "   1  aaaa bbbb");
        // No number on the line's second row.
        assert_eq!(t.row(2), "      cccc dddd");
        assert_eq!(t.row(3), "   2    - item");
        // Rows after the first keep the line's indentation.
        assert_eq!(t.row(4), "        one two");
        assert_eq!(t.row(5), "        three");
        assert_eq!(t.row(6), "   3  end");
        // The current line's number is bright on its first row.
        assert_eq!(t.cell(3, 1).fg, nyx_vt::Color::rgb(0xC9, 0xCD, 0xD8));
        assert_eq!(t.cell(3, 3).fg, nyx_vt::Color::rgb(0x5E, 0x64, 0x75));
        // A selection across the break is drawn on both rows.
        ed.go_to(1, Some(8));
        key(&mut ed, Code::Down, Mods::SHIFT);
        t.draw(&mut ed);
        let sel = nyx_vt::Color::rgb(0x26, 0x32, 0x4F);
        assert_eq!(t.cell(13, 1).bg, sel);
        assert_eq!(t.cell(14, 1).bg, sel); // the blank at the row's end
        assert_eq!(t.cell(6, 2).bg, sel);
        assert_eq!(t.cell(12, 2).bg, sel);
        assert_eq!(t.cell(13, 2).bg, nyx_vt::Color::DEFAULT);
        let c = t.term.cursor();
        assert_eq!((c.line, c.col), (2, 13));
        // Find marks matches on any row.
        key(&mut ed, Code::Esc, Mods::NONE);
        key(&mut ed, Code::Char('f'), Mods::CMD);
        ed.handle(Event::Paste("d".into()), Instant::now());
        t.draw(&mut ed);
        assert_eq!(t.cell(11, 2).bg, nyx_vt::Color::rgb(0x4A, 0x3F, 0x22));
    }

    #[test]
    fn the_disk_notice_stays_beside_messages() {
        let mut ed = editor("a.txt", "x\n", 60, 5);
        let mut t = Term::new(60, 5);
        ed.disk_note = Some(crate::editor::DiskNote::Changed);
        ed.set_message("Nothing to undo", Tone::Info);
        t.draw(&mut ed);
        assert!(t.row(4).starts_with(" Ln 1, Col 1   File changed on disk   Nothing to undo"), "{:?}", t.row(4));
        ed.mode = Mode::Conflict { quit: false };
        t.draw(&mut ed);
        assert!(t.row(4).starts_with(" File changed on disk:  (O) overwrite"), "{:?}", t.row(4));
    }

    #[test]
    fn only_changed_rows_are_written() {
        let text: String = (0..50).map(|i| format!("line {i}\n")).collect();
        let mut ed = editor("a.txt", &text, 30, 10);
        let mut t = Term::new(30, 10);
        t.draw(&mut ed);
        assert!(t.draw(&mut ed).is_empty());
        key(&mut ed, Code::Char('x'), Mods::NONE);
        let out = String::from_utf8(t.draw(&mut ed)).unwrap();
        // The title (modified dot), the line typed in and the status line.
        assert_eq!(out.matches(";1H").count(), 3, "{out:?}");
        assert!(out.starts_with("\x1b[?2026h"));
        assert!(out.ends_with("\x1b[?2026l"));
    }
}
