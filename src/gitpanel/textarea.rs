//! A multi-line text field of the Git panel (the commit message, later a
//! review comment): ↩ makes a new line, the caret moves by whole
//! characters and between lines by column, an input method composes at
//! the caret. The field draws the lines around the caret (`view`).

use unicode_segmentation::UnicodeSegmentation;

use crate::tabs::{next_boundary, prev_boundary};

/// Longest text kept, in bytes.
const MAX: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextArea {
    pub text: String,
    /// Byte offset of the caret in `text`.
    pub cursor: usize,
    /// Everything is selected (⌘A): the next edit replaces it.
    pub all: bool,
    /// What an input method is composing, shown at the caret.
    pub preedit: String,
    /// Where a row of the field wraps when it does (`view_wrapped`): ↑
    /// and ↓ then move by the rows shown. `Wrap::Off`: by lines.
    pub wrap: Wrap,
}

/// Where the rows of a field wrap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wrap {
    /// They do not: ↑ and ↓ move by lines.
    #[default]
    Off,
    /// At this many characters: a mono font's field.
    Cols(usize),
    /// Where the text, measured in the interface font at `size` points
    /// (`markdown::ui_width_exact`), would be wider than `room` points.
    Ui { room: f32, size: f32 },
}

impl TextArea {
    /// It has `text` now, and the caret about where it was.
    pub fn replace(&mut self, text: &str) {
        let mut at = self.cursor.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        (self.text, self.cursor, self.all) = (text.into(), at, false);
    }
}

impl From<usize> for Wrap {
    fn from(cols: usize) -> Wrap {
        if cols == 0 { Wrap::Off } else { Wrap::Cols(cols) }
    }
}

/// How a field `width` points wide, its text in the interface font at
/// `size` points, wraps: by the characters' measured widths, inside its
/// padding (as `cols_for` takes it off).
pub fn ui_wrap(width: f32, size: f32) -> Wrap {
    Wrap::Ui { room: (width - 20.0).max(8.0 * size * 0.5), size }
}

/// The byte ranges of `line` wrapped as `w` says: after the last space of
/// a row that would be longer, else in the word; one empty range for an
/// empty line.
fn wrap_points(line: &str, w: Wrap) -> Vec<(usize, usize)> {
    match w {
        Wrap::Off => vec![(0, line.len())],
        Wrap::Cols(cols) => wrap_cols(line, cols),
        Wrap::Ui { room, size } => wrap_ui(line, room, size),
    }
}

/// `line` wrapped where its measured width would pass `room`: after the
/// last space that keeps the row's next word off it (a space ends a row
/// and is not counted against it), else in a word longer than a row.
fn wrap_ui(line: &str, room: f32, size: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    // The row's width so far, and where its last space ends (with the
    // width up to it).
    let mut used = 0.0;
    let mut space: Option<(usize, f32)> = None;
    let gs: Vec<(usize, &str)> = line.grapheme_indices(true).collect();
    let mut k = 0;
    while k < gs.len() {
        let (i, g) = gs[k];
        if g == " " {
            // A space may hang past the edge: the row breaks after it.
            used += super::markdown::ui_width_exact(g, size);
            space = Some((i + 1, used));
            k += 1;
            continue;
        }
        let gw = super::markdown::ui_width_exact(g, size);
        if used + gw > room && i > from {
            let to = match space {
                Some((at, _)) if at > from => at,
                _ => i,
            };
            out.push((from, to));
            from = to;
            space = None;
            used = 0.0;
            // The row starts again at `to`: what lies between is measured
            // anew.
            k = gs.partition_point(|&(j, _)| j < to);
            continue;
        }
        used += gw;
        k += 1;
    }
    out.push((from, line.len()));
    out
}

fn wrap_cols(line: &str, cols: usize) -> Vec<(usize, usize)> {
    let cols = cols.max(8);
    let marks: Vec<usize> = line.grapheme_indices(true).map(|(i, _)| i).chain(std::iter::once(line.len())).collect();
    let mut out = Vec::new();
    let mut from = 0;
    while marks.len() - 1 - from > cols {
        let cut = from + cols;
        // After the last space in the row, unless that leaves it short.
        let space = (from + cols / 3..cut).rev().find(|&g| line[marks[g]..marks[g + 1]] == *" ");
        let to = space.map_or(cut, |g| g + 1);
        out.push((marks[from], marks[to]));
        from = to;
    }
    out.push((marks[from], line.len()));
    out
}

/// Characters a row of a field `width` points wide holds, its text
/// `size` points with `advance` per point (the mono font's, or the
/// interface font's): where it wraps. The field's padding is taken off.
pub fn cols_for(width: f32, size: f32, advance: f32) -> usize {
    ((width - 20.0) / (size * advance.max(0.1))).floor().max(9.0) as usize - 1
}

/// The lines of a field as drawn: at most `rows` of them, the caret's
/// among them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextAreaView {
    /// The lines shown, the composition in the caret's.
    pub lines: Vec<String>,
    /// Index in `text`'s lines of the first one shown.
    pub first: usize,
    /// The caret: line among those shown and byte offset in it.
    pub caret: (usize, usize),
    /// The composition's byte range in the caret's line.
    pub preedit: Option<(usize, usize)>,
    pub all: bool,
}

impl TextArea {
    fn take_all(&mut self) -> bool {
        if !std::mem::take(&mut self.all) {
            return false;
        }
        self.text.clear();
        self.cursor = 0;
        true
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..].find('\n').map_or(self.text.len(), |i| at + i)
    }

    /// Characters from the start of the line to `at`.
    fn column(&self, at: usize) -> usize {
        self.text[self.line_start(at)..at].graphemes(true).count()
    }

    /// The offset `col` characters into the line starting at `start`, or
    /// its end.
    fn at_column(&self, start: usize, col: usize) -> usize {
        let end = self.line_end(start);
        self.text[start..end].grapheme_indices(true).nth(col).map_or(end, |(i, _)| start + i)
    }

    /// Type `s` at the caret (or in place of everything selected). Line
    /// breaks are kept (`\r\n` becomes `\n`), tabs too; other control
    /// characters are left out.
    pub fn insert(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let s: String = s.chars().filter(|&c| c == '\n' || c == '\t' || !c.is_control()).collect();
        if s.is_empty() {
            return;
        }
        self.take_all();
        let mut end = s.len().min(MAX.saturating_sub(self.text.len()));
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.text.insert_str(self.cursor, &s[..end]);
        self.cursor += end;
        if self.cursor < self.text.len() && !self.text.grapheme_indices(true).any(|(i, _)| i == self.cursor) {
            self.cursor = next_boundary(&self.text, self.cursor).unwrap_or(self.text.len());
        }
    }

    pub fn newline(&mut self) {
        self.insert("\n");
    }

    pub fn backspace(&mut self) {
        if !self.take_all()
            && let Some(prev) = prev_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        if !self.take_all()
            && let Some(next) = next_boundary(&self.text, self.cursor)
        {
            self.text.replace_range(self.cursor..next, "");
        }
    }

    /// ⌥⌫: the word before the caret, on its line.
    pub fn delete_word(&mut self) {
        if self.take_all() {
            return;
        }
        let start = self.line_start(self.cursor);
        let before = &self.text[start..self.cursor];
        let word = |c: char| c.is_alphanumeric();
        let keep = before.trim_end_matches(|c: char| !word(c)).trim_end_matches(word).len();
        let from = if keep == before.len() && self.cursor > 0 { prev_boundary(&self.text, self.cursor).unwrap_or(0) } else { start + keep };
        self.text.replace_range(from..self.cursor, "");
        self.cursor = from;
    }

    /// ⌘⌫: from the start of the line to the caret (the line break before
    /// it at the start of a line).
    pub fn delete_to_line_start(&mut self) {
        if self.take_all() {
            return;
        }
        let start = self.line_start(self.cursor);
        let from = if start == self.cursor { start.saturating_sub(1) } else { start };
        self.text.replace_range(from..self.cursor, "");
        self.cursor = from;
    }

    pub fn left(&mut self) {
        if std::mem::take(&mut self.all) {
            self.cursor = 0;
            return;
        }
        self.cursor = prev_boundary(&self.text, self.cursor).unwrap_or(0);
    }

    pub fn right(&mut self) {
        if std::mem::take(&mut self.all) {
            self.cursor = self.text.len();
            return;
        }
        self.cursor = next_boundary(&self.text, self.cursor).unwrap_or(self.text.len());
    }

    /// The line above, at the same column or its end; the start on the
    /// first line.
    pub fn up(&mut self) {
        self.all = false;
        let start = self.line_start(self.cursor);
        if start == 0 {
            self.cursor = 0;
            return;
        }
        let col = self.column(self.cursor);
        let above = self.line_start(start - 1);
        self.cursor = self.at_column(above, col);
    }

    /// The line below, at the same column or its end; the end on the last.
    pub fn down(&mut self) {
        self.all = false;
        let end = self.line_end(self.cursor);
        if end == self.text.len() {
            self.cursor = end;
            return;
        }
        let col = self.column(self.cursor);
        self.cursor = self.at_column(end + 1, col);
    }

    /// The rows the text shows wrapped at `cols`: each one's byte range
    /// and whether it ends its line.
    fn visual_rows(&self, w: Wrap) -> Vec<(usize, usize, bool)> {
        let mut rows = Vec::new();
        let mut base = 0;
        for line in self.text.split('\n') {
            let points = wrap_points(line, w);
            let n = points.len();
            for (j, (a, b)) in points.into_iter().enumerate() {
                rows.push((base + a, base + b, j + 1 == n));
            }
            base += line.len() + 1;
        }
        rows
    }

    /// ↑ (`dir` -1) or ↓ (1) by the rows shown wrapped at `cols`: the row
    /// above or below at the same column, or its end; the start or the
    /// end of the text past the first or the last.
    pub fn step_wrapped(&mut self, w: impl Into<Wrap>, dir: isize) {
        self.all = false;
        let rows = self.visual_rows(w.into());
        let r = rows.iter().position(|&(a, b, last)| self.cursor >= a && (self.cursor < b || (last && self.cursor == b))).unwrap_or(0);
        let col = self.text[rows[r].0..self.cursor].graphemes(true).count();
        let t = r as isize + dir;
        if t < 0 {
            self.cursor = 0;
            return;
        }
        let Some(&(a, b, last)) = rows.get(t as usize) else {
            self.cursor = self.text.len();
            return;
        };
        let mut at = self.text[a..b].grapheme_indices(true).nth(col).map_or(b, |(i, _)| a + i);
        // A row cut by the wrap: its end is the next row's start, so the
        // caret stays before its last character.
        if at == b && !last && b > a {
            at = prev_boundary(&self.text, b).unwrap_or(a).max(a);
        }
        self.cursor = at;
    }

    pub fn home(&mut self) {
        self.all = false;
        self.cursor = self.line_start(self.cursor);
    }

    pub fn end(&mut self) {
        self.all = false;
        self.cursor = self.line_end(self.cursor);
    }

    pub fn select_all(&mut self) {
        self.all = !self.text.is_empty();
    }

    /// Nothing but white space.
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// The lines to draw, at most `rows`, with the caret's line in them.
    pub fn view(&self, rows: usize) -> TextAreaView {
        let rows = rows.max(1);
        let mut lines: Vec<String> = self.text.split('\n').map(str::to_string).collect();
        let caret_line = self.text[..self.cursor].matches('\n').count();
        let col = self.cursor - self.line_start(self.cursor);
        let mut preedit = None;
        if !self.preedit.is_empty() {
            lines[caret_line].insert_str(col, &self.preedit);
            preedit = Some((col, col + self.preedit.len()));
        }
        // The caret's line as low as it can be while the rows are full.
        let first = (caret_line + 1).saturating_sub(rows).min(lines.len().saturating_sub(rows));
        let caret = (caret_line - first, col + self.preedit.len());
        let shown = lines.into_iter().skip(first).take(rows).collect();
        TextAreaView { lines: shown, first, caret, preedit, all: self.all }
    }

    /// Lines in the text.
    pub fn line_count(&self) -> usize {
        self.text.matches('\n').count() + 1
    }

    /// `view`, with each line wrapped at `cols` characters (at a space
    /// when there is one in the line's last part, else in the word), as a
    /// field of a mono font `cols` characters wide shows it, rather than
    /// cut with "…": at most `rows` of the rows that makes, the caret's
    /// among them.
    pub fn view_wrapped(&self, rows: usize, w: impl Into<Wrap>) -> TextAreaView {
        let w = w.into();
        let rows = rows.max(1);
        let caret_line = self.text[..self.cursor].matches('\n').count();
        let col = self.cursor - self.line_start(self.cursor);
        let mut out: Vec<String> = Vec::new();
        let (mut caret, mut preedit) = (None, None);
        for (k, line) in self.text.split('\n').enumerate() {
            let mut line = line.to_string();
            let mut comp = None;
            if k == caret_line && !self.preedit.is_empty() {
                line.insert_str(col, &self.preedit);
                comp = Some((col, col + self.preedit.len()));
            }
            let at = col + self.preedit.len();
            let points = wrap_points(&line, w);
            let n = points.len();
            for (j, (start, end)) in points.into_iter().enumerate() {
                if k == caret_line && caret.is_none() && at >= start && (at < end || j + 1 == n) {
                    caret = Some((out.len(), at - start));
                    preedit = comp.filter(|&(a, b)| a >= start && b <= end).map(|(a, b)| (a - start, b - start));
                }
                out.push(line[start..end].to_string());
            }
        }
        let caret = caret.unwrap_or_default();
        let first = (caret.0 + 1).saturating_sub(rows).min(out.len().saturating_sub(rows));
        let shown = out.into_iter().skip(first).take(rows).collect();
        TextAreaView { lines: shown, first, caret: (caret.0 - first, caret.1), preedit, all: self.all }
    }

    /// Rows the text takes wrapped as `w` says (`view_wrapped`).
    pub fn rows_wrapped(&self, w: impl Into<Wrap>) -> usize {
        let w = w.into();
        self.text.split('\n').map(|l| wrap_points(l, w).len()).sum::<usize>().max(1)
    }

    /// The editing keys of a multi-line field: Return is a new line, the
    /// arrows and ⌘ / ⌃ keys move and delete as in the commit message.
    /// What the caller acts on (⌘↩, Esc) is never taken here.
    pub fn key(&mut self, key: &super::Key, m: super::Mods) -> Edit {
        use super::Key;
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            match key {
                Key::Left => self.home(),
                Key::Right => self.end(),
                Key::Up => {
                    self.cursor = 0;
                    self.all = false;
                }
                Key::Down => {
                    self.cursor = self.text.len();
                    self.all = false;
                }
                Key::Backspace => self.delete_to_line_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => self.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Edit::Paste,
                // Editing keys stay with the field: they never reach a pane.
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Edit::Ignored,
            }
            return Edit::Handled;
        }
        match key {
            Key::Enter if !m.alt && !m.ctrl => self.newline(),
            Key::Left => self.left(),
            Key::Right => self.right(),
            Key::Up if self.wrap != Wrap::Off => self.step_wrapped(self.wrap, -1),
            Key::Down if self.wrap != Wrap::Off => self.step_wrapped(self.wrap, 1),
            Key::Up => self.up(),
            Key::Down => self.down(),
            Key::Home => self.home(),
            Key::End => self.end(),
            Key::Backspace if m.alt => self.delete_word(),
            Key::Backspace => self.backspace(),
            Key::Delete => self.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => self.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => self.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => self.delete_to_line_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => self.insert(c),
            Key::Escape | Key::Tab | Key::Enter => return Edit::Ignored,
            _ => {}
        }
        Edit::Handled
    }
}

/// What `TextArea::key` did with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Handled,
    /// ⌘V: the clipboard's text comes with `insert`.
    Paste,
    /// Not an editing key.
    Ignored,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(text: &str) -> TextArea {
        let mut a = TextArea::default();
        a.insert(text);
        a
    }

    /// A long line wraps at a space, or in a word that has none; the
    /// caret's row is among those shown.
    #[test]
    fn long_lines_wrap() {
        let mut a = area("Ranks the history by directory and then by recency\nok");
        let v = a.view_wrapped(10, 20);
        assert_eq!(v.lines, ["Ranks the history ", "by directory and ", "then by recency", "ok"]);
        assert_eq!(a.rows_wrapped(20), 4);
        assert_eq!(v.caret, (3, 2));
        let v = a.view_wrapped(2, 20);
        assert_eq!((v.lines.len(), v.first, v.caret), (2, 2, (1, 2)));
        a.cursor = 10;
        let v = a.view_wrapped(1, 20);
        assert_eq!((v.lines.clone(), v.caret), (vec!["Ranks the history ".to_string()], (0, 10)));
        let word = area(&"x".repeat(25));
        assert_eq!(word.view_wrapped(5, 10).lines, ["xxxxxxxxxx", "xxxxxxxxxx", "xxxxx"]);
        assert_eq!(area("").view_wrapped(3, 10).lines, [""]);
    }

    /// The reply field, measured with the app's own fonts and advances (as
    /// `main` measures them): each row is drawn inside the field's text
    /// room, and its next word would truly not fit after it (within 3 pt),
    /// so no short word goes to the next row early.
    #[test]
    fn the_reply_field_wraps_at_its_real_edge() {
        use crate::gitpanel::markdown::set_ui_advances;
        use crate::scene::{Font, Measure};
        let mut m = crate::render::RealMeasure::new();
        set_ui_advances((0x20u8..=0x7E).map(|b| m.text_width(&char::from(b).to_string(), Font::Ui, 100.0) / 100.0).collect());
        let text = [
            "Thanks for the review! I moved the reads off the main thread and added a test for the timeout path, so it is in CI now.",
            "Looks good to me. One nit: the retry loop could use a short backoff, as the API sometimes answers 502 for a few seconds after a deploy.",
            "We should keep it as is for now; to change it we'd need a new flag in the config, and a note in the docs about what it does.",
        ]
        .join(" ");
        for panel in [crate::gitpanel::WIDTH, crate::gitpanel::NARROW_WIDTH] {
            // The body's width; the dock's padding and the field's (as
            // `pr::reply` and `cards::field_box` draw them).
            let body = panel - crate::gitpanel::RAIL_W - 2.0 * crate::gitpanel::PAD;
            let w = ui_wrap(body - 2.0 * 12.0, 12.5);
            let Wrap::Ui { room, size } = w else { unreachable!() };
            assert!((room - (body - 24.0 - 20.0)).abs() < 0.01, "{panel}: the drawn room");
            let rows = wrap_points(&text, w);
            assert!(rows.len() > 3, "{panel}: {rows:?}");
            for pair in rows.windows(2) {
                let (row, next) = (&text[pair[0].0..pair[0].1], &text[pair[1].0..pair[1].1]);
                let drawn = m.text_width(row.trim_end(), Font::Ui, size);
                assert!(drawn <= room + 0.5, "{panel}: {row:?} is {drawn} wide, past {room}");
                let word = next.split(' ').next().unwrap();
                let with = m.text_width(&format!("{row}{word}"), Font::Ui, size);
                assert!(with > room - 3.0, "{panel}: {word:?} fits after {row:?} ({with} of {room})");
            }
        }
        set_ui_advances(Vec::new());
    }

    /// A field in the interface font wraps by its characters' measured
    /// widths: at the panel's two widths each row ends where its next word
    /// would no longer fit, not short of the edge as a count of average
    /// columns did; the caret and ↑ ↓ follow those rows.
    #[test]
    fn ui_fields_wrap_where_the_next_word_would_not_fit() {
        use crate::gitpanel::markdown::{set_ui_advances, ui_width_exact as ui_width};
        // Narrow and wide letters, as a proportional font has them.
        let table: Vec<f32> = (0x20u8..=0x7E)
            .map(|c| match c as char {
                'i' | 'l' | 'j' | 't' | 'f' | 'r' | '.' | ',' | ';' | ' ' => 0.27,
                'm' | 'w' | 'M' | 'W' => 0.86,
                _ => 0.55,
            })
            .collect();
        set_ui_advances(table);
        let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua; mmm www illicit fill till lilt. ".repeat(3);
        for panel in [crate::gitpanel::WIDTH, crate::gitpanel::NARROW_WIDTH] {
            let width = panel - crate::gitpanel::RAIL_W - 2.0 * crate::gitpanel::PAD - 2.0 * 12.0;
            let w = ui_wrap(width, 12.5);
            let Wrap::Ui { room, size } = w else { unreachable!() };
            let rows = wrap_points(text.trim_end(), w);
            assert!(rows.len() > 3, "{panel}: {rows:?}");
            for pair in rows.windows(2) {
                let (row, next) = (&text[pair[0].0..pair[0].1], &text[pair[1].0..pair[1].1]);
                assert!(ui_width(row.trim_end(), size) <= room, "{panel}: {row:?} is too wide");
                let word = next.split(' ').next().unwrap();
                assert!(ui_width(row, size) + ui_width(word, size) > room, "{panel}: {word:?} would fit after {row:?}");
            }
            // The caret at the end is on the last row; ↑ goes a row up.
            let mut a = area(text.trim_end());
            let v = a.view_wrapped(40, w);
            assert_eq!(v.lines.len(), rows.len());
            assert_eq!(v.caret.0, rows.len() - 1);
            a.step_wrapped(w, -1);
            let up = a.view_wrapped(40, w);
            assert_eq!(up.caret.0, rows.len() - 2, "{panel}");
            assert_eq!(a.rows_wrapped(w), rows.len());
        }
        set_ui_advances(Vec::new());
    }

    #[test]
    fn return_makes_lines() {
        let mut a = area("Fix the ranker");
        a.newline();
        a.newline();
        a.insert("Body\r\nmore\x07");
        assert_eq!(a.text, "Fix the ranker\n\nBody\nmore");
        assert_eq!(a.line_count(), 4);
        a.backspace();
        a.backspace();
        a.backspace();
        a.backspace();
        a.backspace();
        assert_eq!(a.text, "Fix the ranker\n\nBody");
    }

    /// Up and down keep the column, or go to a shorter line's end.
    #[test]
    fn up_and_down_by_column() {
        let mut a = area("abcdef\nxy\n1234567");
        assert_eq!(a.cursor, a.text.len());
        a.up();
        assert_eq!(&a.text[a.line_start(a.cursor)..a.cursor], "xy", "the short line's end");
        a.up();
        assert_eq!(a.cursor, 2, "column 2 of the first line");
        a.up();
        assert_eq!(a.cursor, 0);
        a.end();
        a.down();
        a.down();
        // The column is the one of the line left (2 on "xy"), not kept
        // from before.
        assert_eq!(&a.text[a.line_start(a.cursor)..a.cursor], "12");
        a.down();
        assert_eq!(a.cursor, a.text.len());
        a.home();
        assert_eq!(&a.text[a.cursor..], "1234567");
    }

    #[test]
    fn deleting_words_and_lines() {
        let mut a = area("first line\nsecond word");
        a.delete_word();
        assert_eq!(a.text, "first line\nsecond ");
        a.delete_to_line_start();
        assert_eq!(a.text, "first line\n");
        a.delete_to_line_start();
        assert_eq!(a.text, "first line", "at a line's start ⌘⌫ joins it to the one before");
        a.select_all();
        a.insert("new");
        assert_eq!((a.text.as_str(), a.cursor), ("new", 3));
        a.select_all();
        a.backspace();
        assert!(a.is_blank());
    }

    /// ↑ and ↓ in a wrapped field move by the rows shown, keeping the
    /// column, across lines too.
    #[test]
    fn up_and_down_by_wrapped_rows() {
        // "Ranks the history " / "by directory and " / "then by recency" / "ok"
        let mut a = area("Ranks the history by directory and then by recency\nok");
        a.cursor = 3;
        a.step_wrapped(20, 1);
        assert_eq!(&a.text[..a.cursor], "Ranks the history by ", "row 2, column 3");
        a.step_wrapped(20, 1);
        assert_eq!(&a.text[..a.cursor], "Ranks the history by directory and the");
        a.step_wrapped(20, 1);
        assert_eq!(a.cursor, a.text.len(), "the short last line's end");
        a.step_wrapped(20, -1);
        assert_eq!(&a.text[..a.cursor], "Ranks the history by directory and th");
        a.step_wrapped(20, -1);
        a.step_wrapped(20, -1);
        a.step_wrapped(20, -1);
        assert_eq!(a.cursor, 0, "past the first row: the start");
        // Through `key` once the field says it wraps.
        a.wrap = Wrap::Cols(20);
        a.key(&super::super::Key::Down, super::super::Mods::default());
        assert_eq!(&a.text[..a.cursor], "Ranks the history ");
    }

    /// The view shows the caret's line, with the composition in it.
    #[test]
    fn the_view_follows_the_caret() {
        let mut a = area("1\n2\n3\n4\n5\n6");
        let v = a.view(3);
        assert_eq!((v.first, v.lines.clone(), v.caret), (3, vec!["4".to_string(), "5".into(), "6".into()], (2, 1)));
        a.cursor = 0;
        let v = a.view(3);
        assert_eq!((v.first, v.caret), (0, (0, 0)));
        a.preedit = "한".into();
        let v = a.view(3);
        assert_eq!((v.lines[0].as_str(), v.preedit, v.caret), ("한1", Some((0, 3)), (0, 3)));
        let v = TextArea::default().view(4);
        assert_eq!((v.lines, v.caret), (vec![String::new()], (0, 0)));
    }
}
