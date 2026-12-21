//! A diff shown by a screen, with its scroll and its layout kept: what a
//! screen holds to put a diff in its body (`Body::Diff`). The layout is
//! made once per diff and number of columns, so a 20,000-line diff is not
//! wrapped again on every frame; scrolling only picks other rows of it.
//!
//! ```ignore
//! // A screen with `pane: DiffPane`:
//! fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
//!     ScreenView { body: self.pane.body(ctx.width, ctx.room, ctx.mono), ..ScreenView::default() }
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

use super::{Key, Mods};
use crate::ui::git::diff::{self, DiffLayout, LINE_H};
use crate::ui::git::{Body, DiffView};

#[derive(Debug, Default)]
pub struct DiffPane {
    diff: Arc<Diff>,
    /// The layout of `diff` at the columns it was made for.
    layout: RefCell<Option<Rc<DiffLayout>>>,
    /// Scrolled this far, in points.
    pub top: f32,
    /// `g` was typed: a second `g` goes to the top.
    pending_g: bool,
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
            self.layout.replace(None);
        }
    }

    /// The diff has no file in it, and nothing was cut: nothing changed.
    pub fn is_empty(&self) -> bool {
        self.diff.files.is_empty() && !self.diff.truncated
    }

    /// The layout for a box `width` points wide; made again only when the
    /// columns change.
    pub fn layout(&self, width: f32, mono: f32) -> Rc<DiffLayout> {
        let cols = diff::columns(width, mono);
        let mut slot = self.layout.borrow_mut();
        match slot.as_ref() {
            Some(l) if l.cols == cols => Rc::clone(l),
            _ => {
                let l = Rc::new(diff::layout(&self.diff, cols));
                *slot = Some(Rc::clone(&l));
                l
            }
        }
    }

    /// What to draw in a view `width` × `room` points.
    pub fn view(&self, width: f32, room: f32, mono: f32) -> DiffView {
        self.layout(width, mono).view(&self.diff, self.top, room)
    }

    pub fn body(&self, width: f32, room: f32, mono: f32) -> Body {
        Body::Diff(self.view(width, room, mono))
    }

    /// Scroll by `points` (down when positive), within the diff.
    pub fn scroll(&mut self, points: f32, width: f32, room: f32, mono: f32) {
        let l = self.layout(width, mono);
        self.top = l.clamp(self.top + points, room);
    }

    /// The keys that scroll: `j` / `k` and the arrows a line, PageUp /
    /// PageDown and Space a view, Home / End or `g g` / ⇧G the ends. True
    /// when `key` was one.
    pub fn key(&mut self, key: &Key, m: Mods, width: f32, room: f32, mono: f32) -> bool {
        if m.cmd || m.alt {
            return false;
        }
        let page = (room - 2.0 * LINE_H).max(LINE_H);
        let g = std::mem::take(&mut self.pending_g);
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
            Key::Char(c) if c == "g" && g => f32::NEG_INFINITY,
            Key::Char(c) if c == "g" => {
                self.pending_g = true;
                return true;
            }
            _ => return false,
        };
        let l = self.layout(width, mono);
        let to = if by.is_infinite() { if by > 0.0 { l.most(room) } else { 0.0 } } else { self.top + by };
        self.top = l.clamp(to, room);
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
        k(&mut p, Key::Char("g".into()));
        assert_eq!(p.top, most, "one g waits for the second");
        k(&mut p, Key::Char("g".into()));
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
