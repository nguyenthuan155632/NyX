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
/// Lines a review is about: their rows, and the bar left of their numbers,
/// as the Git panel marks them in a diff.
const MARKED: Rgb = rgb(0x322E26);
const MARK_BAR: &str = "▎";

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

/// One row being composed. A row starts and ends with the default pen, so
/// it draws the same wherever it is written.
struct Row {
    s: String,
    pen: Pen,
    cols: usize,
    width: usize,
}

/// SGR for a colour: `38` or `48`, then the RGB.
fn colour(s: &mut String, which: &str, c: Rgb) {
    s.push_str(which);
    s.push_str(";2");
    for v in c {
        s.push(';');
        if v >= 100 {
            s.push((b'0' + v / 100) as char);
        }
        if v >= 10 {
            s.push((b'0' + v / 10 % 10) as char);
        }
        s.push((b'0' + v % 10) as char);
    }
}

/// Cells taken by grapheme `g` at column `col`, plain ASCII first.
fn cells(g: &str, col: usize, tab: usize) -> usize {
    match g.as_bytes() {
        [b' '..=b'~'] => 1,
        _ => text::grapheme_width(g, col, tab),
    }
}

impl Row {
    fn new(width: usize) -> Row {
        Row { s: String::new(), pen: Pen::default(), cols: 0, width }
    }

    fn room(&self) -> usize {
        self.width.saturating_sub(self.cols)
    }

    /// Changes the pen with the shorter of a reset to `pen` and the
    /// changes from the pen before.
    fn set(&mut self, pen: Pen) {
        if pen == self.pen {
            return;
        }
        let was = std::mem::replace(&mut self.pen, pen);
        if pen == Pen::default() {
            self.s.push_str("\x1b[m");
            return;
        }
        // Both written, the longer taken out again.
        let s = &mut self.s;
        let start = s.len();
        s.push_str("\x1b[0");
        if pen.bold {
            s.push_str(";1");
        }
        if pen.italic {
            s.push_str(";3");
        }
        if let Some(c) = pen.fg {
            s.push(';');
            colour(s, "38", c);
        }
        if let Some(c) = pen.bg {
            s.push(';');
            colour(s, "48", c);
        }
        s.push('m');
        let mid = s.len();
        s.push_str("\x1b[");
        if pen.bold != was.bold {
            s.push_str(if pen.bold { "1;" } else { "22;" });
        }
        if pen.italic != was.italic {
            s.push_str(if pen.italic { "3;" } else { "23;" });
        }
        if pen.fg != was.fg {
            match pen.fg {
                Some(c) => colour(s, "38", c),
                None => s.push_str("39"),
            }
            s.push(';');
        }
        if pen.bg != was.bg {
            match pen.bg {
                Some(c) => colour(s, "48", c),
                None => s.push_str("49"),
            }
            s.push(';');
        }
        s.pop();
        s.push('m');
        if s.len() - mid < mid - start {
            s.replace_range(start..mid, "");
        } else {
            s.truncate(mid);
        }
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

    /// Blanks: only the background shows on them, so the pen in use stays
    /// when its background is `pen`'s.
    fn spaces(&mut self, pen: Pen, n: usize) {
        let n = n.min(self.room());
        if n == 0 {
            return;
        }
        if self.pen.bg != pen.bg {
            self.set(Pen { bg: pen.bg, ..self.pen });
        }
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
        self.set(Pen::default());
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
        // Rows leave the default pen behind them; the frame starts from it.
        let mut body = String::from("\x1b[m");
        if self.size != (width, height) {
            self.size = (width, height);
            self.rows.clear();
            body.push_str("\x1b[2J");
        }
        let rows = compose(ed, &self.dir);
        let mut wrote = body.len() > 3;
        if self.rows.len() == rows.len()
            && let Some(k) = shift(&self.rows, &rows, &Row::new(width).finish(None))
        {
            // The text rows move by `k` inside a scroll region (DECSTBM
            // homes the cursor, set and reset alike); rows scrolled in are
            // blank in the default background.
            let n = rows.len();
            let _ = write!(body, "\x1b[2;{}r", n - 1);
            let text = &mut self.rows[1..n - 1];
            if k > 0 {
                let _ = write!(body, "\x1b[{k}S");
                text.rotate_left(k as usize);
            } else {
                let _ = write!(body, "\x1b[{}T", -k);
                text.rotate_right(-k as usize);
            }
            let blank = Row::new(width).finish(None);
            let t = text.len();
            let scrolled_in = if k > 0 { t - k as usize..t } else { 0..-k as usize };
            for row in &mut text[scrolled_in] {
                row.clone_from(&blank);
            }
            body.push_str("\x1b[r");
            wrote = true;
        }
        self.rows.resize(rows.len(), String::new());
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
        if wrote {
            out.extend_from_slice(body.as_bytes());
        }
        if let Some((x, y)) = cursor {
            out.extend_from_slice(format!("\x1b[{};{}H\x1b[?25h", y + 1, x + 1).as_bytes());
        }
        out.extend_from_slice(b"\x1b[?2026l");
    }
}

/// How far to scroll the text rows (between the title and the status
/// line) of frame `old` so that writing the rows of `new` that still differ
/// takes the fewest bytes: positive up, negative down, None to write rows
/// in place. Rows scrolled in read as `blank`. The shift tried is the one
/// most of the changed rows agree on.
fn shift(old: &[String], new: &[String], blank: &str) -> Option<isize> {
    let n = new.len();
    if n < 4 || old.len() != n || (1..n - 1).filter(|&y| old[y] != new[y]).nth(1).is_none() {
        return None;
    }
    let (old, new) = (&old[1..n - 1], &new[1..n - 1]);
    let t = new.len() as isize;
    // What writing row `y` costs, with the cursor move.
    let write = |y: usize| new[y].len() + 8;
    let cost = |k: isize| -> usize {
        (0..new.len())
            .filter(|&y| {
                let from = y as isize + k;
                let was = if (0..t).contains(&from) { old[from as usize].as_str() } else { blank };
                was != new[y]
            })
            .map(write)
            .sum()
    };
    let mut at = std::collections::HashMap::with_capacity(old.len());
    for (y, row) in old.iter().enumerate() {
        if row != blank {
            at.insert(row.as_str(), y as isize);
        }
    }
    let mut votes: Vec<(isize, usize)> = Vec::new();
    for (y, row) in new.iter().enumerate() {
        if *row == old[y] {
            continue;
        }
        if let Some(&from) = at.get(row.as_str()) {
            let k = from - y as isize;
            match votes.iter_mut().find(|v| v.0 == k) {
                Some(v) => v.1 += 1,
                None => votes.push((k, 1)),
            }
        }
    }
    let &(k, _) = votes.iter().max_by_key(|v| (v.1, -v.0.abs()))?;
    // The scroll region, the scroll and its reset.
    let overhead = 24;
    (cost(k) + overhead < cost(0)).then_some(k)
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
    // Whole or not at all, with the gap before the language.
    if ed.doc.new_file && row.cols + width_of("  new file") + 2 <= room {
        row.text(muted, "  new file", room.saturating_sub(row.cols));
    }
    // Two spaces before the directory, and two after it before the
    // language.
    let left = room.saturating_sub(row.cols + 4);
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
    /// One of the lines a review is about.
    marked: bool,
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
            let right = ed.left + ed.text_cols();
            // Far along a long line the walk would not get there.
            let walk = len <= WALK_LIMIT || right <= WALK_LIMIT / 4;
            walk.then(|| visible(s, ed.left, right, ed.tab())).flatten().unwrap_or_else(|| {
                // Far along a long line: from the grapheme under the left
                // edge to the one under the right, through the marks the
                // editor keeps for long lines.
                let base = ed.byte_at_col_in(line, ed.left);
                let right = ed.byte_at_col_in(line, ed.left + ed.text_cols());
                (base, text::next_boundary_in(s, right), ed.col_in(line, base))
            })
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
        // The spans over the part shown.
        let spans = match if ready { ed.hl.spans(rope, line) } else { None } {
            Some(all) => {
                let from = all.partition_point(|sp| sp.end <= base);
                let to = from + all[from..].partition_point(|sp| sp.start < end);
                all[from..to].to_vec()
            }
            _ => Vec::new(),
        };
        let marked = ed.marked().is_some_and(|lines| lines.contains(&line));
        Line { line, len, text, base, base_col, layout, spans, selected, newline_selected, matches, marked }
    }
}

/// How far into a line `visible` walks before leaving it to the marks.
const WALK_LIMIT: usize = 16 * 1024;

/// The part of line `s` (not wrapped) from the grapheme under column
/// `left` to the one under column `right`: its first byte, the column that
/// byte is at, and the byte after it. Only the line up to `right` is read;
/// None when that is more than `WALK_LIMIT` bytes.
fn visible(s: ropey::RopeSlice, left: usize, right: usize, tab: usize) -> Option<(usize, usize, usize)> {
    let len = s.len_bytes();
    let (mut from, mut col) = (0, 0);
    let mut base = None;
    while from < len {
        if from >= WALK_LIMIT {
            return None;
        }
        // A piece likely to reach `right`, ending between graphemes.
        let guess = from + (2 * right.saturating_sub(col) + 64).min(4096);
        let to = if guess >= len { len } else { text::next_boundary_in(s, text::floor_char(s, guess)) };
        for (i, g) in text::window(s, from..to).grapheme_indices(true) {
            let w = cells(g, col, tab);
            if base.is_none() && left < col + w {
                base = Some((from + i, col));
            }
            if right < col + w {
                let (b, c) = base.unwrap_or((from + i, col));
                return Some((b, from + i + g.len(), c));
            }
            col += w;
        }
        from = to;
    }
    let (b, c) = base.unwrap_or((len, col));
    Some((b, len, c))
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
    // What is behind the text of the row.
    let ground = l.marked.then_some(MARKED);
    let blank = Pen { bg: ground, ..Pen::default() };
    let bar = |row: &mut Row| if l.marked { row.put(Pen { bg: ground, ..Pen::fg(YELLOW) }, MARK_BAR, 1) } else { row.spaces(blank, 1) };
    if r == 0 {
        let current = l.line == ed.cursor_line();
        let number = format!("{:>w$}", l.line + 1, w = gutter - 3);
        bar(&mut row);
        let ink = if l.marked { YELLOW } else if current { BAR_TEXT } else { NUMBER };
        row.put(Pen { bg: ground, ..Pen::fg(ink) }, &number, number.len());
        row.spaces(blank, 2);
    } else {
        bar(&mut row);
        row.spaces(blank, gutter - 1);
    }
    let range = l.layout.range(r, l.len);
    let last = r + 1 == l.layout.rows();
    let spans = &l.spans;
    let tab = ed.tab();
    let left = ed.left;
    let selection = ed.opts.selection;
    let text_cols = ed.text_cols();
    let indent = l.layout.indent_of(r);
    row.spaces(blank, indent);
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
        let w = cells(g, col, tab);
        while span_at < spans.len() && spans[span_at].end <= i {
            span_at += 1;
        }
        let style = spans.get(span_at).filter(|sp| sp.start <= i).map_or(Style::default(), |sp| sp.style);
        let mut pen = Pen { fg: style.fg, bg: ground, bold: style.bold, italic: style.italic };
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
        if g == "\t" || g == " " {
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
    row.finish(l.marked.then_some(blank))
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

    /// A long directory is cut at its start and keeps a gap before the
    /// language, at any width.
    #[test]
    fn the_title_keeps_a_gap_before_the_language() {
        for width in 20..=60 {
            let mut ed = editor("empty", "", width, 4);
            let mut t = Term { term: nyx_vt::Terminal::new(width, 4, nyx_vt::Config::default()), screen: Screen::new("~/work/a/rather/deep/folder/menu-test".into()) };
            t.draw(&mut ed);
            let title = t.row(0);
            assert!(title.ends_with("Plain Text"), "{width}: {title:?}");
            let before = title.trim_end_matches("Plain Text");
            assert!(before.ends_with("  "), "{width}: {title:?}");
        }
    }

    #[test]
    fn draws_title_gutter_text_and_status() {
        let mut ed = editor("notes.txt", "hello\n日本 wide\n\tx\n", 42, 6);
        let mut t = Term::new(42, 6);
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
    fn the_part_shown_is_found_by_walking_as_by_whole_line() {
        let pieces = ["a", "\t", "日", "e\u{301}", "\x01", "👍🏽", "🇯🇵", " ", "xyz", "\u{200b}"];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..300 {
            let len = next(3000);
            let line: String = (0..len).map(|_| pieces[next(pieces.len())]).collect();
            let rope = ropey::Rope::from_str(&line);
            let s = rope.slice(..);
            let width = text::line_width(&line, 4);
            for _ in 0..5 {
                let left = next(width + 10);
                let right = left + 1 + next(150);
                let base = text::byte_at_col(&line, left, 4);
                let end = text::next_boundary_in(s, text::byte_at_col(&line, right, 4));
                let want = (base, end, text::col_of_byte(&line, base, 4));
                assert_eq!(visible(s, left, right, 4), Some(want), "{line:?} {left}..{right}");
            }
        }
    }

    #[test]
    fn pens_change_by_the_shorter_sequence() {
        let mut row = Row::new(40);
        let red = Pen::fg([255, 0, 0]);
        row.put(red, "a", 1);
        row.put(red.bold(), "b", 1);
        row.put(Pen::default(), "c", 1);
        // Blanks keep the pen in use; a background still changes.
        row.put(red, "d", 1);
        row.spaces(Pen::default(), 2);
        row.spaces(Pen::default().on([1, 2, 3]), 1);
        let s = row.finish(None);
        assert_eq!(s, "\x1b[38;2;255;0;0ma\x1b[1mb\x1b[mc\x1b[38;2;255;0;0md  \x1b[48;2;1;2;3m \x1b[m\x1b[K");
    }

    #[test]
    fn scrolling_moves_the_rows_and_writes_the_new_ones() {
        let text: String = (0..50).map(|i| format!("line {i}\n")).collect();
        let mut ed = editor("a.txt", &text, 30, 10);
        let mut t = Term::new(30, 10);
        t.draw(&mut ed);
        let wheel = |kind| Event::Mouse(crate::input::Mouse { kind, button: 0, col: 5, row: 2, mods: Mods::NONE });
        ed.handle(wheel(crate::input::MouseKind::WheelDown), Instant::now());
        let top = ed.top;
        assert!(top > 0);
        let out = String::from_utf8(t.draw(&mut ed)).unwrap();
        assert!(out.contains(&format!("\x1b[2;9r\x1b[{top}S\x1b[r")), "{out:?}");
        // Only the rows scrolled in.
        assert_eq!(out.matches(";1H").count(), top, "{out:?}");
        assert_eq!(t.row(1), format!("  {:>2}  line {top}", top + 1));
        assert_eq!(t.row(8), format!("  {:>2}  line {}", top + 8, top + 7));
        ed.handle(wheel(crate::input::MouseKind::WheelUp), Instant::now());
        let out = String::from_utf8(t.draw(&mut ed)).unwrap();
        assert!(out.contains(&format!("\x1b[2;9r\x1b[{top}T\x1b[r")), "{out:?}");
        assert_eq!(t.row(1), "   1  line 0");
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
