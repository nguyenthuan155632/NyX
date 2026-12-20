//! Lines, graphemes and columns.
//!
//! Positions in the buffer are char indexes into the rope. On screen a
//! grapheme takes the cells NyX's terminal gives it (`nyx_vt::unicode`):
//! its code points' widths, except that emoji sequences (skin tones, ZWJ
//! sequences, flags, U+FE0F, keycaps) take one two-cell cluster; a tab
//! runs to the next tab stop; a control character shows as `^X`.

use std::borrow::Cow;

use ropey::Rope;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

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
