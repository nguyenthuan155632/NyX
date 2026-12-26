//! Where the lines of a diff are on the screen, for what points at them
//! (`gitpanel::pointing`). It is worked out from the same numbers that place
//! them when they are drawn (`diff::draw`, `review::draw`), so it is known
//! before anything is.

use unicode_width::UnicodeWidthStr;

use nyx_git::Diff;

use super::diff::{self, DiffLayout, NUMBER_PAD, NUMBER_W, Part, TEXT_PAD};
use super::review::{Column, column_rect};
use super::split::{self, SPLIT_NUMBER_W, SPLIT_PAD, SPLIT_TEXT_X};
use crate::scene::Rect;

/// A piece of a line in view: all of a line that is not wrapped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// The file, the hunk in it and the line in that.
    pub file: usize,
    pub hunk: usize,
    pub line: usize,
    /// Its text, with the sign when it is the first piece.
    pub text: Rect,
    /// The row it is on, or its half of that.
    pub row: Rect,
    /// The half it is in; `None` where a row is one line.
    pub half: Option<Column>,
}

/// What the text of a diff is measured in: pixels to a point, and to a
/// column of the mono font.
#[derive(Clone, Copy, Debug)]
pub struct Scale {
    pub s: f32,
    pub adv: f32,
}

impl Scale {
    /// `mono` is the advance of the font as a fraction of its size.
    pub fn new(s: f32, mono: f32) -> Scale {
        Scale { s, adv: mono * diff::SIZE * s }
    }

    /// Where text is in `row`: `sign` and `text` say, in points from its
    /// left edge, where the sign is and where the text starts, and `pad`
    /// what is left free at its right edge.
    fn text(self, row: Rect, (sign, text, pad): (f32, f32, f32), first: bool, shown: &str) -> Rect {
        let (from, start) = (row.x + if first { sign } else { text } * self.s, row.x + text * self.s);
        let end = (start + shown.width() as f32 * self.adv).min(row.x + row.w - pad * self.s);
        // A line without text has its place all the same.
        Rect::new(from, row.y, (end - from).max(self.adv), row.h)
    }
}

const UNIFIED: (f32, f32) = (1.0 + 2.0 * NUMBER_W + NUMBER_PAD, TEXT_PAD);
const SPLIT: (f32, f32, f32) = (SPLIT_NUMBER_W + 6.0, SPLIT_TEXT_X, SPLIT_PAD);

/// The lines of `diff`, laid out as `layout`, that show in `area` with it
/// scrolled to `top`: rows that are whole in it, as no others are drawn.
pub fn whole(diff: &Diff, layout: &DiffLayout, area: Rect, top: f32, m: Scale) -> Vec<Piece> {
    let of_row = |i: usize| {
        let row = &layout.rows[i];
        let r = Rect::new(area.x, area.y + (layout.tops[i] - top) * m.s, area.w, row.part.height() * m.s);
        match &row.part {
            Part::Line { hunk, line, range, col, first } => {
                let p = split::Piece { line: *line, range: range.clone(), col: *col, first: *first };
                [piece(diff, (row.file, *hunk), &p, None, r, m), None]
            }
            Part::Pair { hunk, left, right } => {
                let half = |p: &Option<split::Piece>, half| piece(diff, (row.file, *hunk), p.as_ref()?, Some(half), r, m);
                [half(left, Column::Left), half(right, Column::Right)]
            }
            _ => [None, None],
        }
    };
    layout.visible(top, area.h / m.s).flat_map(of_row).flatten().collect()
}

/// The lines that row `part` of the review of file `file` shows, drawn in
/// `row` and cut to `area`.
pub fn of_row(diff: &Diff, file: usize, part: &split::Part, row: Rect, area: Rect, m: Scale) -> Vec<Piece> {
    let piece = |hunk: usize, p: &split::Piece, half: Option<Column>| {
        let p = piece(diff, (file, hunk), p, half, row, m)?;
        Some(Piece { text: cut(p.text, area)?, row: cut(p.row, area)?, ..p })
    };
    match part {
        split::Part::Line { hunk, piece: p } => piece(*hunk, p, None).into_iter().collect(),
        split::Part::Pair { hunk, left, right } => {
            let half = |p: &Option<split::Piece>, half| p.as_ref().and_then(|p| piece(*hunk, p, Some(half)));
            half(left, Column::Left).into_iter().chain(half(right, Column::Right)).collect()
        }
        _ => Vec::new(),
    }
}

/// Piece `p` of a line of `hunk` of `file`, in `row` or its half of that.
fn piece(diff: &Diff, (file, hunk): (usize, usize), p: &split::Piece, half: Option<Column>, row: Rect, m: Scale) -> Option<Piece> {
    let text = &diff.files.get(file)?.hunks.get(hunk)?.lines.get(p.line)?.text;
    let (shown, _) = diff::piece(text, p.range.clone(), p.col, &[]);
    let (row, places) = match half {
        Some(half) => (column_rect(row, half), SPLIT),
        None => (row, (UNIFIED.0, diff::text_x(), UNIFIED.1)),
    };
    Some(Piece { file, hunk, line: p.line, text: m.text(row, places, p.first, &shown), row, half })
}

/// The part of `r` between the top and the bottom of `area`.
fn cut(r: Rect, area: Rect) -> Option<Rect> {
    let (y, end) = (r.y.max(area.y), (r.y + r.h).min(area.y + area.h));
    (end - y > 0.5).then(|| Rect::new(r.x, y, r.w, end - y))
}
