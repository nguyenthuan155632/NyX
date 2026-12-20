//! Word-level changes between a removed line and the added line that
//! replaced it, for highlighting inside diff lines.

use std::ops::Range;

/// Largest token grid compared exactly; past it the differing middle of the
/// two lines is marked as changed as a whole.
const MAX_CELLS: usize = 100_000;

/// Lines longer than this get no word highlights.
const MAX_LINE: usize = 10_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other,
}

fn class(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// Splits a line into words, runs of whitespace and single other characters
/// (punctuation), as byte ranges.
fn tokens(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut last = None;
    for (i, c) in text.char_indices() {
        let k = class(c);
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(prev) if last == Some(k) && k != Class::Other => prev.end = end,
            _ => out.push(i..end),
        }
        last = Some(k);
    }
    out
}

/// The byte ranges that differ between `old` and `new`, on char boundaries,
/// as `(ranges in old, ranges in new)`. Both are empty when the lines share
/// nothing but whitespace, since highlighting all of both lines says no more
/// than the line colours already do.
pub(crate) fn changes(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if old == new || old.len() > MAX_LINE || new.len() > MAX_LINE {
        return (Vec::new(), Vec::new());
    }
    let a = tokens(old);
    let b = tokens(new);
    let tok_a = |i: usize| &old[a[i].clone()];
    let tok_b = |i: usize| &new[b[i].clone()];

    // Common prefix and suffix first, so the grid covers only the middle.
    let mut start = 0;
    while start < a.len() && start < b.len() && tok_a(start) == tok_b(start) {
        start += 1;
    }
    let mut end_a = a.len();
    let mut end_b = b.len();
    while end_a > start && end_b > start && tok_a(end_a - 1) == tok_b(end_b - 1) {
        end_a -= 1;
        end_b -= 1;
    }

    let mut same_a = vec![false; a.len()];
    let mut same_b = vec![false; b.len()];
    for i in (0..start).chain(end_a..a.len()) {
        same_a[i] = true;
    }
    for j in (0..start).chain(end_b..b.len()) {
        same_b[j] = true;
    }
    let (n, m) = (end_a - start, end_b - start);
    if n > 0 && m > 0 && n * m <= MAX_CELLS {
        // Longest common subsequence over the middle tokens.
        let width = m + 1;
        let mut table = vec![0u32; (n + 1) * width];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                table[i * width + j] = if tok_a(start + i) == tok_b(start + j) {
                    table[(i + 1) * width + j + 1] + 1
                } else {
                    table[(i + 1) * width + j].max(table[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if tok_a(start + i) == tok_b(start + j) {
                same_a[start + i] = true;
                same_b[start + j] = true;
                i += 1;
                j += 1;
            } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }

    let shares_text = (0..a.len()).any(|i| same_a[i] && !tok_a(i).trim().is_empty());
    if !shares_text {
        return (Vec::new(), Vec::new());
    }
    (ranges(old, &a, &same_a), ranges(new, &b, &same_b))
}

/// Joins the changed tokens into ranges. Whitespace between two changed
/// tokens is swallowed, so `foo bar` → `baz qux` is one change, not two.
fn ranges(text: &str, tokens: &[Range<usize>], same: &[bool]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, tok) in tokens.iter().enumerate() {
        if same[i] {
            continue;
        }
        if let Some(prev) = out.last_mut() {
            let gap = &text[prev.end..tok.start];
            if gap.chars().all(char::is_whitespace) {
                prev.end = tok.end;
                continue;
            }
        }
        out.push(tok.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str, ranges: &[Range<usize>]) -> String {
        let mut out = String::new();
        let mut at = 0;
        for r in ranges {
            out.push_str(&text[at..r.start]);
            out.push('[');
            out.push_str(&text[r.clone()]);
            out.push(']');
            at = r.end;
        }
        out.push_str(&text[at..]);
        out
    }

    fn check(old: &str, new: &str, want_old: &str, want_new: &str) {
        let (a, b) = changes(old, new);
        assert_eq!(marked(old, &a), want_old, "old side of {old:?} → {new:?}");
        assert_eq!(marked(new, &b), want_new, "new side of {old:?} → {new:?}");
    }

    #[test]
    fn changed_word() {
        check("    recency(entry.last_used)", "    let base = recency(entry.last_used);", "    recency(entry.last_used)", "    [let base = ]recency(entry.last_used)[;]");
        check("let x = foo(1, 2);", "let x = bar(1, 3);", "let x = [foo](1, [2]);", "let x = [bar](1, [3]);");
    }

    #[test]
    fn adjacent_changes_merge_across_spaces() {
        check("a foo bar b", "a baz qux b", "a [foo bar] b", "a [baz qux] b");
    }

    #[test]
    fn nothing_shared_gives_no_spans() {
        assert_eq!(changes("alpha", "beta"), (vec![], vec![]));
        assert_eq!(changes("x y", "z w"), (vec![], vec![]));
        assert_eq!(changes("same", "same"), (vec![], vec![]));
    }

    #[test]
    fn ranges_sit_on_char_boundaries() {
        let (old, new) = ("café = 1", "café = 2 ü");
        let (a, b) = changes(old, new);
        assert!(a.iter().all(|r| old.is_char_boundary(r.start) && old.is_char_boundary(r.end)));
        assert!(b.iter().all(|r| new.is_char_boundary(r.start) && new.is_char_boundary(r.end)));
        check(old, new, "café = [1]", "café = [2 ü]");
        check("Zoë Ångström", "Zoë Angstrom", "Zoë [Ångström]", "Zoë [Angstrom]");
    }

    #[test]
    fn long_lines_are_skipped() {
        let long = "a ".repeat(MAX_LINE);
        assert_eq!(changes(&long, "a b"), (vec![], vec![]));
    }

    #[test]
    fn large_middles_fall_back_to_one_range() {
        // More tokens than the grid allows; prefix and suffix still match.
        let middle_a: String = (0..400).map(|i| format!("a{i} ")).collect();
        let middle_b: String = (0..400).map(|i| format!("b{i} ")).collect();
        let old = format!("start {middle_a}end");
        let new = format!("start {middle_b}end");
        let (a, b) = changes(&old, &new);
        assert_eq!(a, vec![(6..old.len() - 4)]);
        assert_eq!(b, vec![(6..new.len() - 4)]);
    }
}
