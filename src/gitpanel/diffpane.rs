//! A diff shown by a screen, with its scroll and its layout kept: what a
//! screen holds to put a diff in its body (`Body::Diff`). The layout is
//! made once per diff and number of columns, so a 20,000-line diff is not
//! wrapped again on every frame; scrolling only picks other rows of it.
//! Laid out another way (split, or at another width) it goes on showing the
//! lines marked in it where they were on screen.
//!
//! ```ignore
//! // A screen with `pane: DiffPane`:
//! fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
//!     ScreenView { body: Body::Diff(self.pane.view(ctx.width, ctx.room, ctx.mono)), ..ScreenView::default() }
//! }
//! fn key(&mut self, …, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
//!     if self.pane.key(key, m, ctx.width, ctx.room, ctx.mono) { return Reply::Handled; }
//!     …
//! }
//! fn scroll(&mut self, _page: &Page, points: f32, ctx: &Ctx) -> bool {
//!     self.pane.scroll(points, ctx.width, ctx.room, ctx.mono);
//!     true
//! }
//! ```

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use nyx_git::Diff;
use nyx_review::{DiffPlace, Side};

use super::{Key, Mods};
use crate::ui::git::diff::{self, DiffLayout, LINE_H};
use crate::ui::git::split::{self, Mode};
use crate::ui::git::DiffView;
use crate::ui::git::lines::{self, Piece, Scale};
use crate::ui::git::review::Column;
use crate::scene::Rect;

/// A diff laid out: how, and where the lines marked in it are then.
#[derive(Clone, Debug)]
struct Laid {
    split: bool,
    layout: Rc<DiffLayout>,
    marked: Option<(f32, f32)>,
}

#[derive(Debug, Default)]
pub struct DiffPane {
    diff: Arc<Diff>,
    /// The layout of `diff` at the columns it was made for.
    laid: RefCell<Option<Laid>>,
    /// Scrolled this far, in points.
    pub top: f32,
    /// The lines marked in `diff`, and nowhere else.
    mark: Option<DiffPlace>,
    /// Where they started when it was last scrolled.
    at: Option<f32>,
    /// Both sides beside each other, where there is room for it.
    pub split: bool,
}

impl DiffPane {
    pub fn new(diff: Arc<Diff>) -> DiffPane {
        DiffPane { diff, ..DiffPane::default() }
    }

    /// Show `diff` in place of the one shown, at the same scroll (a file
    /// read again after a change stays where it was).
    pub fn set(&mut self, diff: Arc<Diff>) {
        if !Arc::ptr_eq(&self.diff, &diff) && *self.diff != *diff {
            self.diff = diff;
            self.laid.replace(None);
            self.mark = None;
            self.at = None;
        }
    }

    /// Show `diff` with the lines of `mark` marked. With `reveal` it is
    /// scrolled to them, a little of what is above them in view; else they
    /// stay where they were on screen, as the ones marked before.
    pub fn show_marked(&mut self, diff: Arc<Diff>, mark: DiffPlace, reveal: bool, (width, room, mono): (f32, f32, f32)) {
        let was = self.laid(width, mono);
        // How far down the view they are.
        let before = was.marked.filter(|_| !reveal).map(|(from, _)| from - self.top_in(&was));
        self.set(diff);
        // The same diff keeps its layout, with other lines marked in it.
        if let Some(l) = self.laid.get_mut() {
            l.marked = l.layout.span(&self.diff, &mark);
        }
        self.mark = Some(mark);
        let l = self.laid(width, mono);
        if let Some((from, to)) = l.marked {
            let top = match before {
                Some(down) => from - down,
                // Lines that leave no room for a quarter of the view above
                // them have a line there.
                None if to - from > room * 0.75 => from - LINE_H,
                None => from - room / 4.0,
            };
            self.scroll_to(&l, top, room);
        }
    }

    pub fn diff(&self) -> &Arc<Diff> {
        &self.diff
    }

    /// The lines that show in `area`, drawn from `top` at `s` pixels to a
    /// point.
    pub fn lines(&self, area: Rect, top: f32, s: f32, mono: f32) -> Vec<Piece> {
        lines::whole(&self.diff, &self.layout(area.w / s, mono), area, top, Scale::new(s, mono))
    }

    /// Those of the marked lines that show in `area`, on the side they are of.
    pub fn marked_lines(&self, area: Rect, s: f32, mono: f32) -> Vec<Piece> {
        let Some(mark) = &self.mark else {
            return Vec::new();
        };
        let half = if mark.side == Side::Old { Column::Left } else { Column::Right };
        let line = |p: &Piece| self.diff.files.get(p.file)?.hunks.get(p.hunk)?.lines.get(p.line);
        let of_mark = |p: &Piece| (p.file, p.hunk) == (mark.file, mark.hunk) && p.half.is_none_or(|h| h == half) && line(p).is_some_and(|l| mark.has(l));
        let top = self.top_in(&self.laid(area.w / s, mono));
        self.lines(area, top, s, mono).into_iter().filter(of_mark).collect()
    }

    /// The diff has no file in it, and nothing was cut: nothing changed.
    pub fn is_empty(&self) -> bool {
        self.diff.files.is_empty() && !self.diff.truncated
    }

    /// The layout for a box `width` points wide; made again only when the
    /// columns change.
    pub fn layout(&self, width: f32, mono: f32) -> Rc<DiffLayout> {
        self.laid(width, mono).layout
    }

    /// How far down a view `width` points wide the marked lines start.
    pub fn down(&self, width: f32, mono: f32) -> Option<f32> {
        let l = self.laid(width, mono);
        l.marked.map(|(from, _)| from - self.top_in(&l))
    }

    /// Scroll so that the marked lines start `down` points down the view.
    pub fn put_down(&mut self, down: f32, (width, room, mono): (f32, f32, f32)) {
        let l = self.laid(width, mono);
        if let Some((from, _)) = l.marked {
            self.scroll_to(&l, from - down, room);
        }
    }

    /// Both sides show beside each other in a box `width` points wide.
    pub fn splits(&self, width: f32) -> bool {
        self.split && split::effective(Mode::Split, width) == Mode::Split
    }

    fn laid(&self, width: f32, mono: f32) -> Laid {
        let split = self.splits(width);
        let cols = split::columns(if split { Mode::Split } else { Mode::Unified }, width, mono);
        let mut slot = self.laid.borrow_mut();
        if let Some(l) = slot.as_ref().filter(|l| l.split == split && l.layout.cols == cols) {
            return l.clone();
        }
        let layout = if split { diff::layout_split(&self.diff, cols) } else { diff::layout(&self.diff, cols) };
        let marked = self.mark.as_ref().and_then(|m| layout.span(&self.diff, m));
        slot.insert(Laid { split, layout: Rc::new(layout), marked }).clone()
    }

    /// How far it is scrolled when laid out as `l`.
    fn top_in(&self, l: &Laid) -> f32 {
        match (self.at, l.marked) {
            (Some(was), Some((from, _))) => self.top + from - was,
            _ => self.top,
        }
    }

    fn scroll_to(&mut self, l: &Laid, top: f32, room: f32) {
        self.top = l.layout.clamp(top, room);
        self.at = l.marked.map(|(from, _)| from);
    }

    /// What to draw in a view `width` × `room` points.
    pub fn view(&self, width: f32, room: f32, mono: f32) -> DiffView {
        let l = self.laid(width, mono);
        l.layout.view(&self.diff, self.top_in(&l), room, self.mark.as_ref())
    }

    /// Scroll by `points` (down when positive), within the diff.
    pub fn scroll(&mut self, points: f32, width: f32, room: f32, mono: f32) {
        let l = self.laid(width, mono);
        let top = self.top_in(&l) + points;
        self.scroll_to(&l, top, room);
    }

    /// The keys that scroll: `j` / `k` and the arrows a line, PageUp /
    /// PageDown and Space a view, Home / End or ⇧G the ends (the panel
    /// makes `g g` Home). True when `key` was one.
    pub fn key(&mut self, key: &Key, m: Mods, width: f32, room: f32, mono: f32) -> bool {
        if m.cmd || m.alt {
            return false;
        }
        let page = (room - 2.0 * LINE_H).max(LINE_H);
        let by = match key {
            Key::Char(c) if c == "j" && !m.ctrl => LINE_H,
            Key::Char(c) if c == "k" && !m.ctrl => -LINE_H,
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("n") => LINE_H,
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("p") => -LINE_H,
            Key::Down => LINE_H,
            Key::Up => -LINE_H,
            Key::PageDown => page,
            Key::PageUp => -page,
            Key::Char(c) if c == " " && !m.shift => page,
            Key::Char(c) if c == " " => -page,
            Key::Home => f32::NEG_INFINITY,
            Key::End => f32::INFINITY,
            Key::Char(c) if c == "G" => f32::INFINITY,
            _ => return false,
        };
        let l = self.laid(width, mono);
        let to = if by.is_infinite() { if by > 0.0 { l.layout.most(room) } else { 0.0 } } else { self.top_in(&l) + by };
        self.scroll_to(&l, to, room);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_git::{DiffLimits, parse_diff};

    const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };

    fn long(n: usize) -> Arc<Diff> {
        let mut t = format!("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,{n} +1,{n} @@\n");
        for i in 0..n {
            t.push_str(&format!("+line {i}\n"));
        }
        Arc::new(parse_diff(t.as_bytes(), DiffLimits::default()))
    }

    /// Marked lines come into view with something above them, and stay
    /// where they are on screen when the diff changes over them.
    #[test]
    fn marked_lines_are_revealed_once() {
        let at = |d: &Diff, n: u32| nyx_review::anchor::find(d, "f", nyx_review::Side::New, (n, n + 1)).unwrap().0;
        let (w, room) = (500.0, 400.0);
        let marked = |p: &DiffPane| p.view(w, room, 0.6).rows.iter().filter(|r| r.marked.is_some()).map(|r| r.y).collect::<Vec<_>>();
        let mut p = DiffPane::default();
        let d = long(200);
        let place = at(&d, 100);
        p.show_marked(Arc::clone(&d), place, true, (w, room, 0.6));
        assert_eq!(marked(&p), [100.0, 100.0 + LINE_H]);
        // Scrolled on by hand, then the lines are ten further down.
        p.scroll(40.0, w, room, 0.6);
        p.show_marked(long(210), at(&d, 110), false, (w, room, 0.6));
        assert_eq!(marked(&p), [60.0, 60.0 + LINE_H]);
        // The next finding of the same diff, also when that was read again:
        // no line of it is wrapped once more.
        let laid = p.layout(w, 0.6);
        p.show_marked(long(210), at(&d, 50), true, (w, room, 0.6));
        assert!(Rc::ptr_eq(&laid, &p.layout(w, 0.6)));
        assert_eq!(marked(&p), [100.0, 100.0 + LINE_H]);
        // The first and the last lines: as far as the diff goes.
        p.show_marked(long(200), at(&d, 1), true, (w, room, 0.6));
        assert_eq!((p.top, marked(&p).len()), (0.0, 2));
        p.show_marked(long(200), at(&d, 199), true, (w, room, 0.6));
        assert_eq!((p.top, marked(&p).len()), (p.layout(w, 0.6).most(room), 2));
        // Another diff has none of its own.
        p.set(long(20));
        assert!(marked(&p).is_empty());
    }

    /// Split where there is room for two sides, with the mark on the side it
    /// is of and where it was in the view.
    #[test]
    fn a_split_diff_keeps_the_marked_lines_in_view() {
        use crate::ui::git::diff::DiffRowKind;
        use crate::ui::git::review::Column;
        let mut t = String::from("diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,200 +1,200 @@\n");
        for i in 0..200 {
            t.push_str(&format!("-same text {}\n+same text {}\n", i % 10, i % 10));
        }
        let d = Arc::new(parse_diff(t.as_bytes(), DiffLimits::default()));
        let (narrow, wide, room) = (500.0, 1200.0, 400.0);
        for (side, column) in [(nyx_review::Side::Old, Column::Left), (nyx_review::Side::New, Column::Right)] {
            let place = nyx_review::anchor::find(&d, "f", side, (120, 121)).unwrap().0;
            let mut p = DiffPane { split: true, ..DiffPane::default() };
            p.show_marked(Arc::clone(&d), place, true, (narrow, room, 0.6));
            let marked = |p: &DiffPane, w: f32| p.view(w, room, 0.6).rows.into_iter().filter(|r| r.marked.is_some()).collect::<Vec<_>>();
            let unified = marked(&p, narrow);
            assert!(unified.iter().all(|r| r.marked == Some(Column::Full)), "no room for two sides");
            let split = marked(&p, wide);
            assert_eq!(split.iter().map(|r| r.marked).collect::<Vec<_>>(), [Some(column); 2]);
            assert_eq!(split[0].y, unified[0].y, "where it was, though half as many rows are above it");
            let DiffRowKind::Pair { left: Some(left), right: Some(right) } = &split[0].kind else { panic!("{:?}", split[0]) };
            assert_eq!((left.number, right.number), (Some(120), Some(120)), "the lines asked for, not the same text elsewhere");
            // Scrolled there, and narrow again.
            p.scroll(40.0, wide, room, 0.6);
            assert_eq!(marked(&p, narrow)[0].y, unified[0].y - 40.0);
        }
    }

    /// The layout is made once per width, not on every view.
    #[test]
    fn the_layout_is_kept() {
        let p = DiffPane::new(long(2_000));
        let a = p.layout(500.0, 0.6);
        let _ = p.view(500.0, 400.0, 0.6);
        assert!(Rc::ptr_eq(&a, &p.layout(500.0, 0.6)));
        assert!(!Rc::ptr_eq(&a, &p.layout(300.0, 0.6)), "another width, another layout");
    }

    #[test]
    fn keys_and_the_wheel_scroll_within_the_diff() {
        let mut p = DiffPane::new(long(100));
        let (w, room) = (500.0, 200.0);
        let k = |p: &mut DiffPane, key: Key| p.key(&key, NONE, w, room, 0.6);
        assert!(k(&mut p, Key::Char("j".into())));
        assert_eq!(p.top, LINE_H);
        k(&mut p, Key::Char("k".into()));
        k(&mut p, Key::Char("k".into()));
        assert_eq!(p.top, 0.0, "not above the top");
        k(&mut p, Key::PageDown);
        assert_eq!(p.top, room - 2.0 * LINE_H);
        k(&mut p, Key::End);
        let most = p.layout(w, 0.6).most(room);
        assert_eq!(p.top, most);
        k(&mut p, Key::Home);
        assert_eq!(p.top, 0.0);
        assert!(!k(&mut p, Key::Char("s".into())), "not a scrolling key");
        p.scroll(1e6, w, room, 0.6);
        assert_eq!(p.top, most);
        // The same diff read again keeps the scroll and the layout.
        let l = p.layout(w, 0.6);
        p.set(long(100));
        assert!(Rc::ptr_eq(&l, &p.layout(w, 0.6)));
        p.set(long(10));
        assert!(!Rc::ptr_eq(&l, &p.layout(w, 0.6)));
        assert!(p.view(w, room, 0.6).rows.iter().all(|r| r.y >= 0.0 && r.y + r.h <= room));
    }
}
