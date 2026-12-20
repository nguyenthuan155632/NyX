//! One file of a pull request's diff laid out for the review: unified, or
//! split with the old lines on the left and the new ones on the right.
//!
//! Lines wrap and are never cut. In split mode a removed line and the
//! added line paired with it (`nyx_git::split_rows`) share their rows: the
//! pair takes as many rows as its longer side, so the wrapped pieces of
//! both stay side by side. A context line is on both sides.
//!
//! The layout is made once per file, columns and mode (the review keeps
//! it); it says where each row starts, which rows a line of the hunk is
//! on, and the lines the cursor stops on (`Stop`), so moving and placing
//! threads never walk the rows.

use std::ops::Range;

use nyx_git::{FileDiff, LineKind, split_rows};

use super::diff::{self, Note, wrap};

/// Heights of the review's rows, in points.
pub const LINE_H: f32 = 20.0;
pub const HUNK_H: f32 = 26.0;
pub const NOTE_H: f32 = 28.0;
/// The split view's number column, and where a side's text starts (the
/// number, the padding and the sign); room right of the text.
pub const SPLIT_NUMBER_W: f32 = 48.0;
pub const SPLIT_TEXT_X: f32 = SPLIT_NUMBER_W + 6.0 + 14.0;
pub const SPLIT_PAD: f32 = 12.0;
/// Below this width of the diff, split shows unified.
pub const SPLIT_MIN: f32 = 1000.0;

/// How the diff is shown: split side by side unless asked otherwise (and
/// unified anyway where split has no room, see `effective`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    Unified,
    #[default]
    Split,
}

/// The mode a diff `width` points wide shows when `wanted` is asked:
/// split switches itself to unified when there is no room for two sides.
pub fn effective(wanted: Mode, width: f32) -> Mode {
    if wanted == Mode::Split && width < SPLIT_MIN { Mode::Unified } else { wanted }
}

/// Columns of text in a diff `width` points wide, per side in split mode,
/// for a mono font `mono` times its size wide.
pub fn columns(mode: Mode, width: f32, mono: f32) -> usize {
    match mode {
        Mode::Unified => diff::columns(width, mono),
        Mode::Split => {
            let side = (width - 1.0) / 2.0;
            let room = side - SPLIT_TEXT_X - SPLIT_PAD;
            ((room / (mono.max(0.1) * diff::SIZE)).floor().max(0.0) as usize).max(8)
        }
    }
}

/// A piece of a line on one side: the line (index in its hunk), its byte
/// range, the column it starts at, and whether it is the line's first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub line: usize,
    pub range: Range<usize>,
    pub col: usize,
    pub first: bool,
}

/// One row of the layout.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Note(Note),
    Hunk(usize),
    /// Unified: a piece of a line.
    Line { hunk: usize, piece: Piece },
    /// Split: the pieces side by side (an empty side is blank).
    Pair { hunk: usize, left: Option<Piece>, right: Option<Piece> },
    /// "No newline at end of file" after a line, on its side in split.
    NoNewline { left: bool, right: bool },
}

impl Part {
    pub fn height(&self) -> f32 {
        match self {
            Part::Note(_) => NOTE_H,
            Part::Hunk(_) => HUNK_H,
            Part::Line { .. } | Part::Pair { .. } | Part::NoNewline { .. } => LINE_H,
        }
    }
}

/// Where the cursor can stop: a line, or in split mode a pair of lines.
/// `left` is the line on the old side, `right` on the new (a context line
/// is both); `row` the first row it is on, `end` its last (after its "no
/// newline" note).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop {
    pub hunk: usize,
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub row: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub mode: Mode,
    pub cols: usize,
    pub rows: Vec<Part>,
    /// Top of each row, in points from the first.
    pub tops: Vec<f32>,
    pub total: f32,
    pub stops: Vec<Stop>,
    /// The stop of each line of each hunk.
    stop_of: Vec<Vec<usize>>,
}

impl Layout {
    /// The stop line `line` of hunk `hunk` is on.
    pub fn stop_of(&self, hunk: usize, line: usize) -> Option<usize> {
        self.stop_of.get(hunk).and_then(|h| h.get(line)).copied()
    }

    /// The first stop at or after row `row`.
    pub fn stop_at_or_after(&self, row: usize) -> Option<usize> {
        let k = self.stops.partition_point(|s| s.end < row);
        (k < self.stops.len()).then_some(k)
    }

    /// The stops that start a run of changed lines, each the first of its
    /// run (for `]` and `[`).
    pub fn changes(&self, file: &FileDiff) -> Vec<usize> {
        let changed = |s: &Stop| {
            let kind = |l: Option<usize>| l.and_then(|l| file.hunks.get(s.hunk).and_then(|h| h.lines.get(l))).map(|l| l.kind);
            kind(s.left).is_some_and(|k| k != LineKind::Context) || kind(s.right).is_some_and(|k| k != LineKind::Context)
        };
        let mut out = Vec::new();
        for (k, s) in self.stops.iter().enumerate() {
            let starts = k == 0 || self.stops[k - 1].hunk != s.hunk || !changed(&self.stops[k - 1]);
            if changed(s) && starts {
                out.push(k);
            }
        }
        out
    }
}

/// Lay `file` out in `mode` at `cols` columns (per side in split).
pub fn layout(file: &FileDiff, mode: Mode, cols: usize) -> Layout {
    let mut rows = Vec::new();
    let mut stops = Vec::new();
    let mut stop_of: Vec<Vec<usize>> = Vec::with_capacity(file.hunks.len());
    for n in diff::notes(file) {
        rows.push(Part::Note(n));
    }
    let pieces = |text: &str, line: usize| -> Vec<Piece> {
        wrap(text, cols).into_iter().enumerate().map(|(k, (range, col))| Piece { line, range, col, first: k == 0 }).collect()
    };
    for (hi, h) in file.hunks.iter().enumerate() {
        rows.push(Part::Hunk(hi));
        let mut of = vec![usize::MAX; h.lines.len()];
        match mode {
            Mode::Unified => {
                for (li, l) in h.lines.iter().enumerate() {
                    let row = rows.len();
                    for p in pieces(&l.text, li) {
                        rows.push(Part::Line { hunk: hi, piece: p });
                    }
                    if l.no_newline {
                        rows.push(Part::NoNewline { left: l.kind != LineKind::Added, right: l.kind != LineKind::Removed });
                    }
                    let (left, right) = match l.kind {
                        LineKind::Context => (Some(li), Some(li)),
                        LineKind::Removed => (Some(li), None),
                        LineKind::Added => (None, Some(li)),
                    };
                    of[li] = stops.len();
                    stops.push(Stop { hunk: hi, left, right, row, end: rows.len() - 1 });
                }
            }
            Mode::Split => {
                for sr in split_rows(h) {
                    let row = rows.len();
                    let left: Vec<Piece> = sr.left.map(|l| pieces(&h.lines[l].text, l)).unwrap_or_default();
                    let right: Vec<Piece> = sr.right.map(|r| pieces(&h.lines[r].text, r)).unwrap_or_default();
                    for k in 0..left.len().max(right.len()) {
                        rows.push(Part::Pair { hunk: hi, left: left.get(k).cloned(), right: right.get(k).cloned() });
                    }
                    let nl = |i: Option<usize>| i.is_some_and(|i| h.lines[i].no_newline);
                    if nl(sr.left) || nl(sr.right) {
                        rows.push(Part::NoNewline { left: nl(sr.left), right: nl(sr.right) });
                    }
                    for i in [sr.left, sr.right].into_iter().flatten() {
                        of[i] = stops.len();
                    }
                    stops.push(Stop { hunk: hi, left: sr.left, right: sr.right, row, end: rows.len() - 1 });
                }
            }
        }
        stop_of.push(of);
    }
    if file.truncated {
        rows.push(Part::Note(Note::Cut));
    }
    let mut tops = Vec::with_capacity(rows.len());
    let mut y = 0.0;
    for r in &rows {
        tops.push(y);
        y += r.height();
    }
    Layout { mode, cols, rows, tops, total: y, stops, stop_of }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_git::{Diff, DiffLimits, parse_diff};

    fn parse(t: &str) -> Diff {
        parse_diff(t.as_bytes(), DiffLimits::default())
    }

    /// Two removed lines replaced by three added ones, between context.
    const PATCH: &str = "diff --git a/g.rs b/g.rs
--- a/g.rs
+++ b/g.rs
@@ -41,5 +41,6 @@ impl Grid {
     fn reflow(&mut self) {
-        let width = row.text.len();
-        if width > cols {
+        let width = row.cells.iter().map(|c| c.text.chars().count()).sum::<usize>();
+        if width > cols as usize {
+            row.wrap_at(cols);
     }
 }
";

    #[test]
    fn unified_rows_and_stops() {
        let d = parse(PATCH);
        let f = &d.files[0];
        let l = layout(f, Mode::Unified, 200);
        assert!(matches!(l.rows[0], Part::Hunk(0)));
        assert_eq!(l.rows.len(), 1 + 8);
        assert_eq!(l.stops.len(), 8, "one stop per line");
        assert_eq!(l.stops[0], Stop { hunk: 0, left: Some(0), right: Some(0), row: 1, end: 1 });
        assert_eq!((l.stops[1].left, l.stops[1].right), (Some(1), None), "removed: old side");
        assert_eq!((l.stops[3].left, l.stops[3].right), (None, Some(3)), "added: new side");
        assert_eq!(l.total, HUNK_H + 8.0 * LINE_H);
        assert_eq!(l.stop_of(0, 4), Some(4));
        assert_eq!(l.changes(f), [1], "one run of changes");
    }

    /// A pair shares its rows: the longer side's pieces set how many, and
    /// the shorter side is blank in the rows past its own.
    #[test]
    fn split_pairs_share_rows_and_wrap_together() {
        let d = parse(PATCH);
        let f = &d.files[0];
        let l = layout(f, Mode::Split, 50);
        let pairs: Vec<(Option<&Piece>, Option<&Piece>)> =
            l.rows.iter().filter_map(|r| if let Part::Pair { left, right, .. } = r { Some((left.as_ref(), right.as_ref())) } else { None }).collect();
        // Context (1 row), pair 1–3 (the added line is 84 characters: 2
        // rows at 50), pair 2–4 (1 row), added 5 alone, context × 2.
        let (ctx, a, a2, b, c) = (pairs[0], pairs[1], pairs[2], pairs[3], pairs[4]);
        assert_eq!((ctx.0.unwrap().line, ctx.1.unwrap().line), (0, 0), "context on both sides");
        assert_eq!((a.0.unwrap().line, a.1.unwrap().line), (1, 3));
        assert!(a.0.unwrap().first && a.1.unwrap().first);
        assert!(a2.0.is_none(), "the short removed line leaves its side blank");
        assert_eq!((a2.1.unwrap().line, a2.1.unwrap().first), (3, false), "the long added line's second piece, beside it");
        assert_eq!((b.0.unwrap().line, b.1.unwrap().line), (2, 4));
        assert_eq!((c.0, c.1.unwrap().line), (None, 5), "an added line without a pair");
        assert_eq!(l.stops.len(), 6, "context, three pairs, two context");
        assert_eq!((l.stops[1].left, l.stops[1].right, l.stops[1].end - l.stops[1].row), (Some(1), Some(3), 1));
        assert_eq!(l.stop_of(0, 3), Some(1), "both lines of a pair stop together");
        assert_eq!(l.stop_of(0, 1), Some(1));
        // Every row of a stop is a row of the same height: wrapped sides
        // stay aligned.
        assert_eq!(l.total, HUNK_H + pairs.len() as f32 * LINE_H);
        assert_eq!(l.changes(f), [1]);
    }

    #[test]
    fn split_falls_back_to_unified_when_narrow() {
        assert_eq!(effective(Mode::Split, 1056.0), Mode::Split);
        assert_eq!(effective(Mode::Split, 999.0), Mode::Unified);
        assert_eq!(effective(Mode::Unified, 2000.0), Mode::Unified);
        // A side of a 1000 point diff holds about half the unified text.
        let (u, s) = (columns(Mode::Unified, 1000.0, 0.6), columns(Mode::Split, 1000.0, 0.6));
        assert!(s < u / 2 + 10 && s > u / 2 - 20, "{u} {s}");
    }

    #[test]
    fn notes_no_newline_and_cut() {
        let d = parse("diff --git a/n b/n\n--- a/n\n+++ b/n\n@@ -1 +1 @@\n-a\n+b\n\\ No newline at end of file\n");
        let l = layout(&d.files[0], Mode::Split, 80);
        assert_eq!(l.rows.last(), Some(&Part::NoNewline { left: false, right: true }));
        assert_eq!(l.stops[0].end, l.rows.len() - 1, "the note is part of its stop");
        let mut cut = parse(PATCH);
        cut.files[0].truncated = true;
        let l = layout(&cut.files[0], Mode::Unified, 80);
        assert_eq!(l.rows.last(), Some(&Part::Note(Note::Cut)));
        let bin = parse("diff --git a/i.png b/i.png\nindex 1..2 100644\nBinary files a/i.png and b/i.png differ\n");
        let l = layout(&bin.files[0], Mode::Unified, 80);
        assert_eq!(l.rows, [Part::Note(Note::Binary)]);
        assert!(l.stops.is_empty());
    }

    /// 20,000 lines lay out once; finding a line's stop is a lookup.
    #[test]
    fn a_long_file_lays_out() {
        let mut t = String::from("diff --git a/big b/big\n--- a/big\n+++ b/big\n@@ -1,20000 +1,20000 @@\n");
        for i in 0..20_000 {
            t.push_str(&format!("{}line {i}\n", if i % 2 == 0 { "-" } else { "+" }));
        }
        let d = parse(&t);
        let l = layout(&d.files[0], Mode::Split, 60);
        assert_eq!(l.stops.len(), 10_000);
        assert_eq!(l.stop_of(0, 19_999), Some(9_999));
        assert_eq!(l.stop_at_or_after(l.rows.len() - 1), Some(9_999));
    }
}
