use super::*;
use crate::gitpanel::pointing::{At, Frame, Of, Shown, Side as Is};
use crate::scene::Rect;
use crate::ui::git::lines::{self, Piece, Scale};

impl Review {
    /// The diff of the file shown, with its header and the threads in it.
    pub fn shown_diff(&self, d: Option<&PullRequestDetail>, frame: &Frame, ctx: &Ctx) -> Option<Shown> {
        let Body::Review(view) = &frame.view.body else {
            return None;
        };
        if !matches!(view.diff, DiffPart::Diff(_)) {
            return None;
        }
        let (d, body, s) = (self.own(d), frame.areas.body, frame.s);
        let (g, mode) = self.geo(ctx, view.banner.is_some(), view.bar.is_some());
        let at = |r: Rect| Rect::new(body.x + r.x * s, body.y + r.y * s, r.w * s, r.h * s);
        let rows = at(g.diff_rows);
        // A file GitHub sent no diff of has no lines.
        let laid = self.laid(d, ctx).zip(self.current.as_ref().and_then(|path| self.index.get(path)));
        let (pieces, range) = laid.map_or_else(Default::default, |((content, room, _), &file)| {
            (self.pieces(file, &content, (rows, room), Scale::new(s, ctx.mono)), self.range(file, &content.layout, mode))
        });
        Some(Shown { root: ctx.repo.root.clone()?, of: Of::Pull(self.number?), only: None, diff: Arc::clone(self.diff.as_ref()?), area: at(g.diff), rows, pieces, range })
    }

    /// The lines of file `file` in view, drawn in `rows`, which has `room`
    /// points for them.
    fn pieces(&self, file: usize, c: &Content, (rows, room): (Rect, f32), m: Scale) -> Vec<Piece> {
        let Some(diff) = &self.diff else {
            return Vec::new();
        };
        let top = self.top.clamp(0.0, (c.total - room).max(0.0));
        let all = &c.layout.rows;
        let mut from = 0;
        let mut to = all.len();
        // The first row that ends under the top of the view.
        while from < to {
            let mid = (from + to) / 2;
            if c.y_row(mid) + all[mid].height() <= top { from = mid + 1 } else { to = mid }
        }
        let place = |i: usize| Rect::new(rows.x, rows.y + (c.y_row(i) - top) * m.s, rows.w, all[i].height() * m.s);
        let shown = (from..all.len()).map(|i| (i, place(i))).take_while(|(_, r)| r.y < rows.y + rows.h);
        shown.flat_map(|(i, r)| lines::of_row(diff, file, &all[i], r, rows, m)).collect()
    }

    /// The lines from where a range was begun (⇧J, a ⇧-click) to the cursor,
    /// each on the side its outline is drawn on.
    fn range(&self, file: usize, layout: &Layout, mode: Mode) -> Vec<At> {
        let begun = self.anchor.and_then(|(hunk, line, _)| layout.stop_of(hunk, line));
        let Some((a, b)) = begun.zip(self.cursor_stop(layout)) else {
            return Vec::new();
        };
        let at = |stop: &Stop| {
            let old = match mode {
                // One line a row: a line that was removed is the old one.
                Mode::Unified => stop.right.is_none(),
                Mode::Split => self.cursor_side(stop, mode) == Side::Left,
            };
            let (line, side) = if old { (stop.left?, Is::Old) } else { (stop.right?, Is::New) };
            Some(At { file, hunk: stop.hunk, line, side })
        };
        layout.stops.get(a.min(b)..=a.max(b)).map_or_else(Vec::new, |stops| stops.iter().filter_map(at).collect())
    }
}
