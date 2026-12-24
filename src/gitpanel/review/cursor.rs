use super::*;

impl Review {
    /// The field being written in still shows: the comment's line is in
    /// the diff shown, the thread replied to is on the file shown and
    /// open. Else the field lets the keys go (the draft is kept, and the
    /// field shows again with its line), rather than take them while out
    /// of sight: after the diff was read again, another file shown, the
    /// thread resolved.
    pub(super) fn settle(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        if !self.typing {
            return;
        }
        let shows = match &self.composing {
            None => return,
            Some(Draft::Line { .. }) => self.laid(d, ctx).zip(self.file_diff()).is_some_and(|((c, _, _), f)| self.draft_stop(f, &c.layout).is_some()),
            Some(Draft::Reply { thread }) => {
                d.and_then(|d| d.threads.iter().find(|t| t.id == *thread)).is_some_and(|t| !t.resolved && self.current.as_ref() == Some(&t.path)) && self.file_diff().is_some()
            }
        };
        if !shows {
            self.typing = false;
        }
    }

    pub(super) fn cursor_stop(&self, layout: &Layout) -> Option<usize> {
        let (h, l) = self.cursor?;
        layout.stop_of(h, l)
    }

    /// The side the cursor is on at stop `s` in mode `mode`.
    pub(super) fn cursor_side(&self, s: &Stop, mode: Mode) -> Side {
        match (mode, s.left, s.right) {
            (Mode::Unified, _, _) => Side::Right,
            (_, Some(_), None) => Side::Left,
            (_, None, Some(_)) => Side::Right,
            _ if self.left => Side::Left,
            _ => Side::Right,
        }
    }

    /// Put the cursor on stop `k` of `layout`, keeping its side.
    pub(super) fn set_cursor(&mut self, layout: &Layout, k: usize) {
        let s = layout.stops[k];
        let line = match (s.left, s.right) {
            (Some(l), Some(r)) => {
                if self.left {
                    l
                } else {
                    r
                }
            }
            (Some(l), None) => l,
            (None, Some(r)) => r,
            (None, None) => return,
        };
        self.cursor = Some((s.hunk, line));
    }

    fn clamp(&mut self, total: f32, room: f32) {
        self.top = self.top.clamp(0.0, (total - room).max(0.0));
    }

    /// Scroll so stop `k` shows whole.
    fn reveal(&mut self, c: &Content, k: usize, room: f32) {
        let (y0, y1) = c.stop_span(k);
        if y1 > self.top + room {
            self.top = y1 - room;
        }
        if y0 < self.top {
            self.top = y0;
        }
        self.clamp(c.total, room);
    }

    /// `j` (1) / `k` (-1): the cursor to the next line, the view with it.
    pub(super) fn step_line(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let Some((c, room, _)) = self.laid(d, ctx) else {
            return;
        };
        let n = c.layout.stops.len();
        if n == 0 {
            self.top += STEP * dir as f32;
            self.clamp(c.total, room);
            return;
        }
        let at = self.cursor_stop(&c.layout);
        let next = match at {
            // The first line in view.
            None => (0..n).find(|&k| c.stop_span(k).0 >= self.top - 0.5).unwrap_or(0),
            Some(k) if dir > 0 && k + 1 >= n => {
                // The last line: what is under it comes into view.
                self.top += STEP;
                self.clamp(c.total, room);
                return;
            }
            Some(k) if dir > 0 => k + 1,
            Some(k) => k.saturating_sub(1),
        };
        let layout = Rc::clone(&c.layout);
        self.set_cursor(&layout, next);
        self.reveal(&c, next, room);
    }

    /// ⇧J (1) / ⇧K (-1): a range of lines from where the cursor was; `c`
    /// comments on all of them.
    pub(super) fn extend(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        if self.anchor.is_none() {
            if self.cursor.is_none() {
                self.step_line(dir, d, ctx);
            }
            self.anchor = self.cursor.map(|(h, l)| (h, l, self.left));
        }
        self.step_line(dir, d, ctx);
    }

    /// Esc with a range chosen: the range goes, the review stays.
    pub fn escape(&mut self) -> bool {
        self.anchor.take().is_some()
    }

    /// `]` (1) / `[` (-1): the next run of changes.
    pub(super) fn step_change(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let (Some((c, room, _)), Some(file)) = (self.laid(d, ctx), self.file_diff()) else {
            return;
        };
        let changes = c.layout.changes(file);
        let at = self.cursor_stop(&c.layout);
        let next = match (at, dir > 0) {
            (None, true) => changes.first().copied(),
            (None, false) => changes.last().copied(),
            (Some(k), true) => changes.iter().copied().find(|&s| s > k),
            (Some(k), false) => changes.iter().rev().copied().find(|&s| s < k),
        };
        if let Some(k) = next {
            let layout = Rc::clone(&c.layout);
            self.set_cursor(&layout, k);
            // The change near the top of the view, with a line above it.
            self.top = c.stop_span(k).0 - 2.0 * split::LINE_H;
            self.clamp(c.total, room);
        }
    }

    /// Scroll by `by` points; a cursor scrolled out of view comes to the
    /// nearest line in it.
    pub(super) fn scroll_by(&mut self, by: f32, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let Some((c, room, _)) = self.laid(d, ctx) else {
            return;
        };
        self.top += by;
        self.clamp(c.total, room);
        if let Some(k) = self.cursor_stop(&c.layout) {
            let (y0, y1) = c.stop_span(k);
            if y1 <= self.top || y0 >= self.top + room {
                let n = c.layout.stops.len();
                let into = if y1 <= self.top { (k..n).find(|&j| c.stop_span(j).0 >= self.top) } else { (0..=k).rev().find(|&j| c.stop_span(j).1 <= self.top + room) };
                let layout = Rc::clone(&c.layout);
                match into {
                    Some(j) => self.set_cursor(&layout, j),
                    None => self.cursor = None,
                }
            }
        }
    }

    /// The field being written in and its lines, to see it open or grow.
    pub(super) fn field_shape(&self) -> Option<(Draft, usize)> {
        let k = self.composing.clone().filter(|_| self.typing)?;
        let rows = self.drafts.get(&k).map_or(1, |d| self.wrapped_rows(d));
        Some((k, rows))
    }

    /// The field opened (`c`, Reply…) or grew since `before`: scrolled
    /// into view, so a field opened under a line near the bottom is not
    /// left out of sight.
    pub(super) fn follow_field(&mut self, before: Option<(Draft, usize)>, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let now = self.field_shape();
        if now.is_some() && now != before {
            self.reveal_field(d, ctx);
        }
    }

    /// Scroll so the field being written in shows whole, with the line it
    /// is on when both fit; for a reply, the thread's card down to its
    /// field.
    fn reveal_field(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let Some((c, room, _)) = self.laid(d, ctx) else {
            return;
        };
        let span = match &self.composing {
            Some(Draft::Line { .. }) => c.insert_span(|i| matches!(i, Item::Composer(_))).map(|(y0, y1)| {
                let line = self.cursor_stop(&c.layout).map_or(y0, |k| c.stop_span(k).0.min(y0));
                (if y1 - line <= room { line } else { y0 }, y1)
            }),
            Some(Draft::Reply { thread }) => {
                let index = d.and_then(|d| d.threads.iter().position(|t| t.id == *thread));
                c.insert_span(|i| matches!(i, Item::Thread { index: x, .. } if Some(*x) == index))
            }
            None => None,
        };
        let Some((y0, y1)) = span else {
            return;
        };
        if y1 > self.top + room {
            self.top = y1 - room;
        }
        if y0 < self.top {
            self.top = y0;
        }
        self.clamp(c.total, room);
    }

    pub fn scroll(&mut self, points: f32, d: Option<&PullRequestDetail>, ctx: &Ctx) -> bool {
        let d = self.own(d);
        // Over the tree, the wheel turns the tree.
        let (g, _) = self.geo(ctx, self.banner(d, ctx).is_some(), self.bar(d, ctx).is_some());
        let body = ctx.width + 2.0 * BODY_PAD;
        if ctx.wheel.is_some_and(|r| body - r < g.tree.x + g.tree.w) {
            let (room, total) = (g.tree_rows.h, self.entries().len() as f32 * TREE_PITCH);
            let top = (self.tree_start(room) + points).clamp(0.0, (total - room).max(0.0));
            self.tree_top = Some((self.sel.clone(), top));
            return true;
        }
        self.scroll_by(points, d, ctx);
        self.settle(d, ctx);
        true
    }
}
