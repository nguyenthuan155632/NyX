//! Lines, graphemes and columns.
//!
//! Positions in the buffer are char indexes into the rope. On screen a
//! grapheme takes the cells NyX's terminal gives it (`nyx_vt::unicode`):
//! its code points' widths, except that emoji sequences (skin tones, ZWJ
//! sequences, flags, U+FE0F, keycaps) take one two-cell cluster; a tab
//! runs to the next tab stop; a control character shows as `^X`.

use std::borrow::Cow;
use std::ops::Range;

use ropey::{Rope, RopeSlice};
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete, UnicodeSegmentation};

/// Line `line` without its line break, as a slice of the rope: nothing is
/// copied, however long the line.
pub fn line_slice(rope: &Rope, line: usize) -> RopeSlice<'_> {
    let s = rope.line(line);
    let n = s.len_bytes();
    if n > 0 && s.byte(n - 1) == b'\n' { s.byte_slice(..n - 1) } else { s }
}

/// The char boundary at or before byte `byte` of `s`.
pub fn floor_char(s: RopeSlice, byte: usize) -> usize {
    let byte = byte.min(s.len_bytes());
    s.char_to_byte(s.byte_to_char(byte))
}

/// Bytes `range` of `s` (ends on char boundaries), borrowed when they sit
/// in one chunk of the rope.
pub fn window<'a>(s: RopeSlice<'a>, range: Range<usize>) -> Cow<'a, str> {
    s.byte_slice(range).into()
}

/// The grapheme boundary before byte `byte` of `s` (0 at the start).
pub fn prev_boundary_in(s: RopeSlice, byte: usize) -> usize {
    if byte == 0 {
        return 0;
    }
    let (mut chunk, mut start, _, _) = s.chunk_at_byte(byte);
    let mut cursor = GraphemeCursor::new(byte, s.len_bytes(), true);
    loop {
        match cursor.prev_boundary(chunk, start) {
            Ok(b) => return b.unwrap_or(0),
            Err(GraphemeIncomplete::PrevChunk) => {
                (chunk, start, _, _) = s.chunk_at_byte(start - 1);
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (c, cs, _, _) = s.chunk_at_byte(n - 1);
                cursor.provide_context(&c[..n - cs], cs);
            }
            Err(_) => return 0,
        }
    }
}

/// The grapheme boundary after byte `byte` of `s` (its length at the end).
pub fn next_boundary_in(s: RopeSlice, byte: usize) -> usize {
    let len = s.len_bytes();
    if byte >= len {
        return len;
    }
    let (mut chunk, mut start, _, _) = s.chunk_at_byte(byte);
    let mut cursor = GraphemeCursor::new(byte, len, true);
    loop {
        match cursor.next_boundary(chunk, start) {
            Ok(b) => return b.unwrap_or(len),
            Err(GraphemeIncomplete::NextChunk) => {
                start += chunk.len();
                (chunk, start, _, _) = s.chunk_at_byte(start);
            }
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (c, cs, _, _) = s.chunk_at_byte(n - 1);
                cursor.provide_context(&c[..n - cs], cs);
            }
            Err(_) => return len,
        }
    }
}

/// Whether byte `byte` of `s` is between two graphemes (or at an end).
pub fn is_boundary_in(s: RopeSlice, byte: usize) -> bool {
    let len = s.len_bytes();
    if byte == 0 || byte >= len {
        return true;
    }
    let (chunk, start, _, _) = s.chunk_at_byte(byte);
    let mut cursor = GraphemeCursor::new(byte, len, true);
    loop {
        match cursor.is_boundary(chunk, start) {
            Ok(b) => return b,
            Err(GraphemeIncomplete::PreContext(n)) => {
                let (c, cs, _, _) = s.chunk_at_byte(n - 1);
                cursor.provide_context(&c[..n - cs], cs);
            }
            Err(_) => return true,
        }
    }
}

/// The grapheme that starts at boundary `byte` of `s` (empty at the end).
pub fn grapheme_at(s: RopeSlice<'_>, byte: usize) -> Cow<'_, str> {
    window(s, byte..next_boundary_in(s, byte))
}

/// Bytes between two marks.
const MARK_GAP: usize = 4096;

/// Columns of a long line at grapheme boundaries about `MARK_GAP` bytes
/// apart, so that a column costs a walk from the nearest mark rather than
/// from the line's start. A mark only depends on the text before it.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// (byte, column), in order; the first is (0, 0).
    at: Vec<(usize, usize)>,
}

impl Marks {
    /// Forgets the marks at or after byte `byte`, where the line changed.
    pub fn cut(&mut self, byte: usize) {
        let n = self.at.partition_point(|m| m.0 < byte);
        self.at.truncate(n);
    }

    /// Adds marks until `enough` holds for the last one or the line ends.
    fn extend(&mut self, s: RopeSlice, tab: usize, enough: impl Fn((usize, usize)) -> bool) {
        if self.at.is_empty() {
            self.at.push((0, 0));
        }
        let len = s.len_bytes();
        loop {
            let (b, c) = *self.at.last().unwrap();
            if b >= len || enough((b, c)) {
                return;
            }
            let mut span = MARK_GAP * 2;
            loop {
                let end = floor_char(s, b + span);
                let w = window(s, b..end);
                let mut col = c;
                let mut found = None;
                for (i, g) in w.grapheme_indices(true) {
                    // A boundary inside the window is one in the line.
                    if i >= MARK_GAP {
                        found = Some((b + i, col));
                        break;
                    }
                    col += grapheme_width(g, col, tab);
                }
                if let Some(m) = found {
                    self.at.push(m);
                    break;
                }
                if end >= len {
                    self.at.push((len, col));
                    break;
                }
                span *= 2;
            }
        }
    }

    /// Screen column of byte offset `byte` in line `s`, as `col_of_byte`.
    pub fn col_of_byte(&mut self, s: RopeSlice, byte: usize, tab: usize) -> usize {
        let byte = byte.min(s.len_bytes());
        self.extend(s, tab, |m| m.0 > byte);
        let k = self.at.partition_point(|m| m.0 <= byte) - 1;
        let (b, c) = self.at[k];
        if b == byte {
            return c;
        }
        // The grapheme that holds `byte` counts whole.
        let end = if is_boundary_in(s, byte) { byte } else { next_boundary_in(s, byte) };
        let mut col = c;
        for (i, g) in window(s, b..end).grapheme_indices(true) {
            if b + i >= byte {
                break;
            }
            col += grapheme_width(g, col, tab);
        }
        col
    }

    /// Byte offset in line `s` at column `col`, as `byte_at_col`.
    pub fn byte_at_col(&mut self, s: RopeSlice, col: usize, tab: usize) -> usize {
        self.extend(s, tab, |m| m.1 > col);
        // Every grapheme before a mark at or before `col` ends by `col`.
        let k = self.at.partition_point(|m| m.1 <= col) - 1;
        let (b, c) = self.at[k];
        let Some(&(next, _)) = self.at.get(k + 1) else {
            return b;
        };
        let mut at = c;
        for (i, g) in window(s, b..next).grapheme_indices(true) {
            let w = grapheme_width(g, at, tab);
            if col < at + w {
                return b + i;
            }
            at += w;
        }
        next
    }
}

/// Line `line` without its line break.
pub fn line_text(rope: &Rope, line: usize) -> Cow<'_, str> {
    let slice = rope.line(line);
    let text: Cow<str> = slice.into();
    match text {
        Cow::Borrowed(s) => Cow::Borrowed(s.strip_suffix('\n').unwrap_or(s)),
        Cow::Owned(mut s) => {
            if s.ends_with('\n') {
                s.pop();
            }
            Cow::Owned(s)
        }
    }
}

/// Chars in line `line`, its line break left out.
pub fn line_len(rope: &Rope, line: usize) -> usize {
    let slice = rope.line(line);
    let n = slice.len_chars();
    if n > 0 && slice.char(n - 1) == '\n' { n - 1 } else { n }
}

/// Char index where line `line` ends, before its line break.
pub fn line_end(rope: &Rope, line: usize) -> usize {
    rope.line_to_char(line) + line_len(rope, line)
}

/// How a code point is shown when it is not plain text.
pub fn control_glyph(c: char) -> Option<&'static str> {
    const CARETS: [&str; 32] = [
        "^@", "^A", "^B", "^C", "^D", "^E", "^F", "^G", "^H", "^I", "^J", "^K", "^L", "^M", "^N", "^O", "^P",
        "^Q", "^R", "^S", "^T", "^U", "^V", "^W", "^X", "^Y", "^Z", "^[", "^\\", "^]", "^^", "^_",
    ];
    match c as u32 {
        n @ 0..=0x1f => Some(CARETS[n as usize]),
        0x7f => Some("^?"),
        0x80..=0x9f => Some("\u{FFFD}"),
        _ => None,
    }
}

/// Cells taken by `c`, a code point other than tab.
pub fn char_width(c: char) -> usize {
    match control_glyph(c) {
        Some(g) => g.chars().count(),
        None => usize::from(nyx_vt::unicode::width(c)),
    }
}

/// Cells taken by grapheme `g` starting at column `col`.
pub fn grapheme_width(g: &str, col: usize, tab: usize) -> usize {
    if g == "\t" {
        return tab - col % tab;
    }
    if g.chars().any(|c| control_glyph(c).is_some()) {
        return g.chars().map(char_width).sum();
    }
    nyx_vt::unicode::cluster_width(g)
}

/// Screen column of byte offset `byte` in `line`.
pub fn col_of_byte(line: &str, byte: usize, tab: usize) -> usize {
    let mut col = 0;
    for (i, g) in line.grapheme_indices(true) {
        if i >= byte {
            break;
        }
        col += grapheme_width(g, col, tab);
    }
    col
}

/// Screen width of `line`.
pub fn line_width(line: &str, tab: usize) -> usize {
    col_of_byte(line, line.len(), tab)
}

/// Byte offset of the grapheme boundary in `line` nearest to column `col`
/// without passing it: a click or a move up onto the right half of a wide
/// character lands before it.
pub fn byte_at_col(line: &str, col: usize, tab: usize) -> usize {
    let mut at = 0;
    for (i, g) in line.grapheme_indices(true) {
        let w = grapheme_width(g, at, tab);
        if col < at + w {
            return i;
        }
        at += w;
    }
    line.len()
}

/// The grapheme boundary before byte `byte` in `s` (0 at the start).
pub fn prev_boundary(s: &str, byte: usize) -> usize {
    let mut cursor = GraphemeCursor::new(byte, s.len(), true);
    cursor.prev_boundary(s, 0).ok().flatten().unwrap_or(0)
}

/// The grapheme boundary after byte `byte` in `s` (its length at the end).
pub fn next_boundary(s: &str, byte: usize) -> usize {
    let mut cursor = GraphemeCursor::new(byte, s.len(), true);
    cursor.next_boundary(s, 0).ok().flatten().unwrap_or(s.len())
}

/// Char index of byte offset `byte` in `s`.
pub fn byte_to_char(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

/// Byte offset of char index `ch` in `s`.
pub fn char_to_byte(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |(i, _)| i)
}

/// What a word is made of, for moving and double clicks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    Word,
    Space,
    Other,
}

pub fn class(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// The class of a grapheme: that of its base character.
pub fn grapheme_class(g: &str) -> Class {
    g.chars().next().map_or(Class::Space, class)
}

/// Leading spaces and tabs of `line`.
pub fn indent_of(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        assert_eq!(line_width("abc", 4), 3);
        assert_eq!(line_width("a\tb", 4), 5);
        assert_eq!(line_width("\t\t", 4), 8);
        assert_eq!(line_width("日本", 4), 4);
        // A combining mark adds nothing; it stays with its base.
        assert_eq!(line_width("e\u{301}x", 4), 2);
        // An emoji is two cells; the presentation selector makes a
        // text-default one two cells too, as NyX's terminal draws it.
        assert_eq!(line_width("😀", 4), 2);
        assert_eq!(line_width("\u{2764}", 4), 1);
        assert_eq!(line_width("\u{2764}\u{FE0F}", 4), 2);
        assert_eq!(line_width("a\x1bb", 4), 4);
    }

    #[test]
    fn columns_and_bytes() {
        let s = "a日b";
        assert_eq!(col_of_byte(s, 1, 4), 1);
        assert_eq!(col_of_byte(s, 4, 4), 3);
        assert_eq!(byte_at_col(s, 0, 4), 0);
        assert_eq!(byte_at_col(s, 1, 4), 1);
        // The right half of the wide character is before it.
        assert_eq!(byte_at_col(s, 2, 4), 1);
        assert_eq!(byte_at_col(s, 3, 4), 4);
        assert_eq!(byte_at_col(s, 99, 4), s.len());
        let t = "\tx";
        assert_eq!(byte_at_col(t, 2, 4), 0);
        assert_eq!(byte_at_col(t, 4, 4), 1);
    }

    #[test]
    fn graphemes() {
        let s = "e\u{301}👨‍👩‍👧x";
        assert_eq!(next_boundary(s, 0), 3);
        let family_end = s.len() - 1;
        assert_eq!(next_boundary(s, 3), family_end);
        assert_eq!(prev_boundary(s, s.len()), family_end);
        assert_eq!(prev_boundary(s, family_end), 3);
        assert_eq!(prev_boundary(s, 3), 0);
    }

    /// A line of every kind of grapheme, long enough for several marks,
    /// as a rope of many chunks.
    fn long_line(seed: u64) -> String {
        let parts = ["a", "bc ", "\t", "日本", "e\u{301}", "👨\u{200d}👩\u{200d}👧", "🇻🇳", "\x1b", "❤\u{FE0F}", "x\u{301}\u{302}", " "];
        let mut r = seed;
        let mut s = String::new();
        while s.len() < 3 * MARK_GAP + 777 {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            s.push_str(parts[(r % parts.len() as u64) as usize]);
        }
        s
    }

    #[test]
    fn slices_and_marks_agree_with_whole_strings() {
        for seed in 1..=4u64 {
            let line = long_line(seed);
            let rope = Rope::from_str(&format!("first\n{line}\nlast"));
            let s = line_slice(&rope, 1);
            assert_eq!(s.len_bytes(), line.len());
            let bounds: Vec<usize> = line.grapheme_indices(true).map(|(i, _)| i).chain([line.len()]).collect();
            let mut marks = Marks::default();
            for (k, &b) in bounds.iter().enumerate() {
                assert!(is_boundary_in(s, b));
                if k > 0 {
                    assert_eq!(prev_boundary_in(s, b), bounds[k - 1], "seed {seed} at {b}");
                }
                if k + 1 < bounds.len() {
                    assert_eq!(next_boundary_in(s, b), bounds[k + 1], "seed {seed} at {b}");
                }
                if k % 7 == 0 {
                    assert_eq!(marks.col_of_byte(s, b, 4), col_of_byte(&line, b, 4), "seed {seed} at {b}");
                }
            }
            let width = line_width(&line, 4);
            for col in (0..width + 3).step_by(5) {
                assert_eq!(marks.byte_at_col(s, col, 4), byte_at_col(&line, col, 4), "seed {seed} col {col}");
            }
            // Bytes inside a grapheme, and after an edit forgets the marks past it.
            for b in (0..line.len()).filter(|&b| line.is_char_boundary(b)).step_by(97) {
                assert_eq!(marks.col_of_byte(s, b, 4), col_of_byte(&line, b, 4));
            }
            marks.cut(line.len() / 2);
            for col in (0..width).step_by(37) {
                assert_eq!(marks.byte_at_col(s, col, 4), byte_at_col(&line, col, 4));
            }
        }
    }

    #[test]
    fn lines() {
        let rope = Rope::from_str("ab\r\ncd\n");
        // Only LF ends a line.
        assert_eq!(rope.len_lines(), 3);
        assert_eq!(line_text(&rope, 0), "ab\r");
        assert_eq!(line_len(&rope, 1), 2);
        assert_eq!(line_end(&rope, 1), 6);
        assert_eq!(line_text(&rope, 2), "");
        assert_eq!(indent_of("  \tx "), "  \t");
    }
}
