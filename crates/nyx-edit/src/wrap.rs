//! Soft wrap: where a line's rows start when long lines wrap at the
//! window's edge.
//!
//! A line breaks after a blank (space or tab); a word longer than the row
//! breaks between graphemes. Text fills all but the row's last cell, which
//! is left for the cursor at the end of a row and for one blank hanging
//! past the text. Rows after the first start at the line's indentation
//! when it takes at most half the row.

use std::ops::Range;

use ropey::RopeSlice;
use unicode_segmentation::UnicodeSegmentation;

use crate::text::{self, floor_char, window};

/// The rows of one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Byte offset in the line where each row starts; the first is 0.
    pub starts: Vec<usize>,
    /// Cells before the text on rows after the first.
    pub indent: usize,
}

impl Layout {
    /// The whole line on one row.
    pub fn single() -> Layout {
        Layout { starts: vec![0], indent: 0 }
    }

    pub fn rows(&self) -> usize {
        self.starts.len()
    }

    /// The row byte `byte` is on; a position at a break is on the next row.
    pub fn row_of(&self, byte: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte).max(1) - 1
    }

    /// Bytes of row `row` of a line `len` bytes long.
    pub fn range(&self, row: usize, len: usize) -> Range<usize> {
        self.starts[row]..self.starts.get(row + 1).copied().unwrap_or(len)
    }

    /// Column the text of row `row` starts at.
    pub fn indent_of(&self, row: usize) -> usize {
        if row == 0 { 0 } else { self.indent }
    }

    /// The row of byte `byte` in `line` and its column on that row.
    pub fn x_of(&self, line: &str, byte: usize, tab: usize) -> (usize, usize) {
        self.x_of_slice(RopeSlice::from(line), byte, tab)
    }

    /// `x_of` on a slice of the rope: only the row up to `byte` is read.
    pub fn x_of_slice(&self, line: RopeSlice, byte: usize, tab: usize) -> (usize, usize) {
        let byte = byte.min(line.len_bytes());
        let row = self.row_of(byte);
        let start = self.starts[row].min(byte);
        let mut col = self.indent_of(row);
        // The grapheme that holds `byte` counts whole.
        let end = if text::is_boundary_in(line, byte) { byte } else { text::next_boundary_in(line, byte) };
        for (i, g) in window(line, start..end).grapheme_indices(true) {
            if start + i >= byte {
                break;
            }
            col += text::grapheme_width(g, col, tab);
        }
        (row, col)
    }

    /// The byte on row `row` nearest to column `x` without passing it. Past
    /// the end of a row other than the last, the start of its last
    /// grapheme: its end is the next row's start.
    pub fn byte_at(&self, line: &str, row: usize, x: usize, tab: usize) -> usize {
        self.byte_at_slice(RopeSlice::from(line), row, x, tab)
    }

    /// `byte_at` on a slice of the rope: only row `row` is read.
    pub fn byte_at_slice(&self, line: RopeSlice, row: usize, x: usize, tab: usize) -> usize {
        let r = self.range(row, line.len_bytes());
        let mut col = self.indent_of(row);
        let mut last = r.start;
        for (i, g) in window(line, r.clone()).grapheme_indices(true) {
            let w = text::grapheme_width(g, col, tab);
            if x < col + w {
                return r.start + i;
            }
            col += w;
            last = r.start + i;
        }
        if row + 1 == self.rows() { r.end } else { last }
    }
}

fn blank(g: &str) -> bool {
    g == " " || g == "\t"
}

/// Cells a row leaves for text in a window `width` cells wide.
fn fit_of(width: usize) -> usize {
    width.saturating_sub(1).max(1)
}

/// Indentation of continuation rows: the line's own, when it takes at most
/// half the row. Blanks take a cell or more each, so a few bytes more than
/// the row tell.
fn indent_for(line: RopeSlice, fit: usize, tab: usize) -> usize {
    let head = window(line, 0..floor_char(line, 2 * fit + 2));
    let lead = text::line_width(text::indent_of(&head), tab);
    if lead * 2 <= fit { lead } else { 0 }
}

/// The rows of `line` in a window `width` cells wide.
pub fn layout(line: &str, width: usize, tab: usize) -> Layout {
    layout_slice(RopeSlice::from(line), width, tab)
}

/// `layout` on a slice of the rope.
pub fn layout_slice(line: RopeSlice, width: usize, tab: usize) -> Layout {
    let fit = fit_of(width);
    let len = line.len_bytes();
    // Short and without tabs or control characters: no cell more than a byte.
    if len <= fit && len < width && !line.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Layout::single();
    }
    let indent = indent_for(line, fit, tab);
    let mut starts = vec![0];
    rows_from(line, indent, width, tab, &mut starts, |_| false);
    Layout { starts, indent }
}

/// The rows of a line after an edit in it: bytes `at..at + removed` of the
/// line `old` was laid out for became `inserted` bytes. Rows well before
/// the edit stay; rows are laid out again from there until one starts
/// where an old row did, past the edit; the rest are the old ones moved.
pub fn relayout(old: &Layout, line: RopeSlice, at: usize, removed: usize, inserted: usize, width: usize, tab: usize) -> Layout {
    let fit = fit_of(width);
    let indent = indent_for(line, fit, tab);
    if indent != old.indent || old.rows() == 1 {
        return layout_slice(line, width, tab);
    }
    // A row's start depends on the text up to the start of the row after
    // the next; three rows back is clear of the edit.
    let keep = old.row_of(at).saturating_sub(3);
    let mut starts = old.starts[..=keep].to_vec();
    let edit_end = at + inserted;
    let old_of = |s: usize| (s + removed).checked_sub(inserted);
    let met = rows_from(line, indent, width, tab, &mut starts, |s| {
        s >= edit_end && old_of(s).is_some_and(|o| old.starts.binary_search(&o).is_ok())
    });
    if met {
        let o = old_of(*starts.last().unwrap()).unwrap();
        let j = old.starts.binary_search(&o).unwrap();
        starts.extend(old.starts[j + 1..].iter().map(|&s| s + inserted - removed));
    }
    Layout { starts, indent }
}

/// Lays out the rows of `line` from the last start in `starts` on, adding
/// the starts of the next rows, until the line ends or `stop` accepts a
/// new start (then true). Rows are read through windows of the line, so a
/// long line is never copied whole.
fn rows_from(line: RopeSlice, indent: usize, width: usize, tab: usize, starts: &mut Vec<usize>, mut stop: impl FnMut(usize) -> bool) -> bool {
    let fit = fit_of(width);
    let len = line.len_bytes();
    let mut row_start = *starts.last().unwrap();
    loop {
        let col0 = if row_start == 0 { 0 } else { indent };
        let mut span = 4 * width + 64;
        let (next, col) = loop {
            let end = floor_char(line, row_start + span);
            if let Some(r) = row(&window(line, row_start..end), row_start, col0, fit, tab, end == len) {
                break r;
            }
            span *= 2;
        };
        match next {
            Some(n) => {
                starts.push(n);
                if stop(n) {
                    return true;
                }
                row_start = n;
            }
            None => {
                // A blank hanging past the text (or a grapheme wider than
                // the row, or a row of one cell, which the text fills): the
                // end of the line, where the cursor goes after it, is on a
                // row of its own.
                if (col > fit || col >= width) && row_start < len {
                    starts.push(len);
                }
                return false;
            }
        }
    }
}

/// One row starting at `row_start` (column `col`) whose text begins `w`:
/// where the next row starts (None when the line ends on this one) and the
/// column reached. None when `w` ends before the row does and is not the
/// end of the line (`whole`).
fn row(w: &str, row_start: usize, mut col: usize, fit: usize, tab: usize, whole: bool) -> Option<(Option<usize>, usize)> {
    // Where the row can break: after its last blank.
    let mut brk = None;
    for (i, g) in w.grapheme_indices(true) {
        // The window may cut its last grapheme.
        if !whole && i + g.len() == w.len() {
            return None;
        }
        let at = row_start + i;
        let wd = text::grapheme_width(g, col, tab);
        let is_blank = blank(g);
        if col + wd <= fit || (is_blank && col <= fit) || at == row_start {
            col += wd;
            if is_blank {
                brk = Some(at + g.len());
            }
            continue;
        }
        return Some((Some(brk.unwrap_or(at)), col));
    }
    whole.then_some((None, col))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of `s` as text, continuation rows after their indentation.
    fn rows(s: &str, width: usize) -> Vec<String> {
        let l = layout(s, width, 4);
        (0..l.rows()).map(|r| s[l.range(r, s.len())].to_string()).collect()
    }

    /// Every row fits: its text (trailing blanks aside) takes at most
    /// `width - 1` cells, and rows start on grapheme boundaries.
    fn check(s: &str, width: usize) {
        let l = layout(s, width, 4);
        let bounds: Vec<usize> = s.grapheme_indices(true).map(|(i, _)| i).chain([s.len()]).collect();
        let fit = width.saturating_sub(1).max(1);
        for r in 0..l.rows() {
            let range = l.range(r, s.len());
            assert!(bounds.contains(&range.start), "{s:?} w={width}: row {r} starts inside a grapheme");
            assert!(r == 0 || range.start > l.starts[r - 1], "{s:?} w={width}: rows do not advance");
            let row = &s[range.clone()];
            let shown = row.trim_end_matches([' ', '\t']);
            let mut col = l.indent_of(r);
            let mut graphemes = 0;
            for g in shown.graphemes(true) {
                col += text::grapheme_width(g, col, 4);
                graphemes += 1;
            }
            assert!(col <= fit || graphemes <= 1, "{s:?} w={width}: row {r} {row:?} takes {col} cells");
        }
        // Every byte is on exactly one row, in order.
        assert_eq!(l.starts[0], 0);
    }

    #[test]
    fn breaks_after_blanks() {
        assert_eq!(rows("the quick brown fox", 11), ["the quick ", "brown fox"]);
        assert_eq!(rows("the quick brown fox", 20), ["the quick brown fox"]);
        // A blank right at the edge hangs; the next word starts the row.
        assert_eq!(rows("aaaa bbbb", 5), ["aaaa ", "bbbb"]);
        // A run of blanks goes on the next row past the one that hangs.
        assert_eq!(rows("aaaa   bbbb", 5), ["aaaa ", "  ", "bbbb"]);
    }

    #[test]
    fn long_words_break_between_graphemes() {
        assert_eq!(rows("abcdefghij", 4), ["abc", "def", "ghi", "j"]);
        assert_eq!(rows("ab abcdefghij", 5), ["ab ", "abcd", "efgh", "ij"]);
    }

    #[test]
    fn wide_characters_never_split() {
        // Width 5 leaves 4 cells: two wide characters a row.
        assert_eq!(rows("日本語のテキスト", 5), ["日本", "語の", "テキ", "スト"]);
        // A wide character that would take the last text cell and one more
        // moves down whole.
        assert_eq!(rows("a日本", 4), ["a日", "本"]);
        assert_eq!(rows("ab日", 4), ["ab", "日"]);
    }

    #[test]
    fn clusters_stay_whole() {
        let s = "e\u{301}e\u{301}e\u{301}e\u{301}";
        assert_eq!(rows(s, 3), ["e\u{301}e\u{301}", "e\u{301}e\u{301}"]);
        let family = "👨\u{200d}👩\u{200d}👧";
        let s = format!("{family}{family}{family}");
        assert_eq!(rows(&s, 4), [family, family, family]);
        let flags = "🇻🇳🇫🇷🇻🇳";
        assert_eq!(rows(flags, 5), ["🇻🇳🇫🇷", "🇻🇳"]);
    }

    #[test]
    fn tabs_expand_from_the_row_column() {
        // Unwrapped the tab after `f` takes one cell (column 7); on the
        // second row it runs from column 1 to the stop at 4.
        let s = "abcde f\tg";
        let l = layout(s, 7, 4);
        assert_eq!(l.starts, [0, 6]);
        assert_eq!(l.x_of(s, 8, 4), (1, 4));
        assert_eq!(l.byte_at(s, 1, 2, 4), 7);
    }

    #[test]
    fn continuation_rows_keep_the_indentation() {
        let s = "    one two three four";
        let l = layout(s, 13, 4);
        assert_eq!(l.indent, 4);
        assert_eq!(rows(s, 13), ["    one two ", "three ", "four"]);
        assert_eq!(l.x_of(s, s.len(), 4), (2, 8));
        // Too deep for the row: none.
        assert_eq!(layout("        abcdefgh", 9, 4).indent, 0);
    }

    #[test]
    fn a_hanging_blank_at_the_end_gets_its_own_row() {
        let l = layout("abcd ", 5, 4);
        assert_eq!(l.starts, [0, 5]);
        assert_eq!(l.x_of("abcd ", 5, 4), (1, 0));
        assert_eq!(l.x_of("abcd ", 4, 4), (0, 4));
    }

    #[test]
    fn mapping_columns_and_bytes() {
        let s = "hello world again";
        let l = layout(s, 8, 4);
        assert_eq!(rows(s, 8), ["hello ", "world ", "again"]);
        assert_eq!(l.x_of(s, 6, 4), (1, 0));
        assert_eq!(l.x_of(s, 8, 4), (1, 2));
        assert_eq!(l.byte_at(s, 1, 2, 4), 8);
        // Past the end of a row that is not the last: before its last
        // grapheme, not at the break (which shows on the next row).
        assert_eq!(l.byte_at(s, 0, 20, 4), 5);
        assert_eq!(l.byte_at(s, 2, 20, 4), s.len());
    }

    /// Laying out again after an edit gives the rows a fresh layout gives.
    #[test]
    fn relayout_equals_a_fresh_layout() {
        let parts = ["word ", "a", "  ", "\t", "日本", "e\u{301}", "👨\u{200d}👩\u{200d}👧", "🇻🇳", "\u{301}", "longerword", " "];
        let mut r = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = |n: usize| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            (r % n as u64) as usize
        };
        for _ in 0..300 {
            let mut line: String = (0..next(200)).map(|_| parts[next(parts.len())]).collect();
            if next(3) == 0 {
                line.insert_str(0, ["    ", "\t", "  "][next(3)]);
            }
            let width = 2 + next(30);
            let mut layout = layout(&line, width, 4);
            for _ in 0..20 {
                let bounds: Vec<usize> = line.char_indices().map(|(i, _)| i).chain([line.len()]).collect();
                let at = bounds[next(bounds.len())];
                let end = bounds[(bounds.partition_point(|&b| b < at) + next(4)).min(bounds.len() - 1)];
                let text = if next(3) == 0 { "" } else { parts[next(parts.len())] };
                line.replace_range(at..end, text);
                layout = relayout(&layout, RopeSlice::from(line.as_str()), at, end - at, text.len(), width, 4);
                assert_eq!(layout, super::layout(&line, width, 4), "{line:?} width {width}");
            }
        }
    }

    #[test]
    fn narrow_windows_still_advance() {
        let texts = ["日本語", "a\tb\tc", "e\u{301}x👍🏽y", "abc def", "\t\t\t", "  \x1b x", "🇻🇳🇻🇳"];
        for s in texts {
            for w in 1..=12 {
                check(s, w);
            }
        }
        // One cell: a grapheme a row, a wide one too; the end of the line,
        // past the window's edge, on a row of its own.
        assert_eq!(rows("ab日", 1), ["a", "b", "日", ""]);
        assert_eq!(rows("ab", 1), ["a", "b", ""]);
        assert_eq!(rows("a", 1), ["a", ""]);
        assert_eq!(layout("ab", 1, 4).x_of("ab", 2, 4), (2, 0));
        assert_eq!(rows("ab日", 2), ["a", "b", "日", ""]);
        assert_eq!(rows("ab日", 3), ["ab", "日"]);
    }
}
