//! What of the panel can be pointed at (see `crate::pilot`): the lines of the
//! diff it shows, with where each of them is in the window. It is told from
//! what the panel holds and never from what is drawn, and telling it changes
//! nothing: no row is selected, nothing is read, and git is not run.
//!
//! Three screens show diffs, and each says what its own is of
//! (`Screen::diff`): a file of the Overview, the commit of Commits, and the
//! review of a pull request. A page with a dialog, a menu or a sheet over it
//! has no diff to point at, and the page of a finding (`findings`) says of
//! none: a click there does what it does without Pilot. What that page is
//! about has a mark of its own (`Screen::lit`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use nyx_git::{Diff, FileChange, Group, LineKind};

use super::findings::Lit;
use super::list::Page;
use super::screen::Ctx;
use super::{Panel, Watched, ctx, width};
use crate::scene::Rect;
use crate::ui::Hit;
use crate::ui::git::lines::Piece;
use crate::ui::git::review::Column;
use crate::ui::git::{self, Areas, ScreenView};

/// What a diff is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// The working tree against the index.
    Unstaged,
    /// The index against HEAD.
    Staged,
    /// A file git does not know yet, all of it added.
    Untracked,
    /// A commit against its parent, of a `merge` the first one.
    Commit { sha: String, short: String, merge: bool },
    Pull(u32),
}

impl Of {
    pub fn of_group(group: Group) -> Of {
        match group {
            Group::Unstaged => Of::Unstaged,
            Group::Staged => Of::Staged,
            Group::Untracked => Of::Untracked,
        }
    }

    /// The group of the status it is of, when it is of the working tree.
    fn group(&self) -> Option<Group> {
        match self {
            Of::Unstaged => Some(Group::Unstaged),
            Of::Staged => Some(Group::Staged),
            Of::Untracked => Some(Group::Untracked),
            Of::Commit { .. } | Of::Pull(_) => None,
        }
    }

    /// Whether both are of the same: how short a commit's id is written
    /// changes with the repository.
    pub fn is_same(&self, other: &Of) -> bool {
        match (self, other) {
            (Of::Commit { sha: one, .. }, Of::Commit { sha: other, .. }) => one == other,
            _ => self == other,
        }
    }
}

/// The file a line of a diff is in: as it was, or as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// A line of a diff: the file, the hunk in it, the line in that, and which
/// side of it is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub file: usize,
    pub hunk: usize,
    pub line: usize,
    pub side: Side,
}

/// The diff a screen shows, and where, in pixels of the window.
#[derive(Clone)]
pub struct Shown {
    /// The repository it is in.
    pub root: PathBuf,
    pub of: Of,
    /// The file it is of, when it is of one alone.
    pub only: Option<PathBuf>,
    pub diff: Arc<Diff>,
    /// All of it, with its headers and what is between its lines.
    pub area: Rect,
    /// Where its lines scroll: none is seen outside of it.
    pub rows: Rect,
    /// Those of its lines that are in view.
    pub pieces: Vec<Piece>,
    /// The range of lines that is chosen in it.
    pub range: Vec<At>,
}

impl Shown {
    /// The line at `pos`, and the side a click there means: of a line that is
    /// on both, the new one unless its row has a half for the old one.
    pub fn line_at(&self, (x, y): (f32, f32)) -> Option<At> {
        if !self.rows.contains(x, y) {
            return None;
        }
        let piece = self.pieces.iter().find(|p| p.row.contains(x, y))?;
        let line = self.diff.files.get(piece.file)?.hunks.get(piece.hunk)?.lines.get(piece.line)?;
        let side = match (line.kind, piece.half) {
            (LineKind::Removed, _) | (LineKind::Context, Some(Column::Left)) => Side::Old,
            _ => Side::New,
        };
        Some(At { file: piece.file, hunk: piece.hunk, line: piece.line, side })
    }

    /// The pieces of the line at `at` that are in view: in a split diff those
    /// on its side.
    pub fn pieces_of(&self, at: At) -> impl Iterator<Item = &Piece> {
        let half = if at.side == Side::Old { Column::Left } else { Column::Right };
        self.pieces.iter().filter(move |p| (p.file, p.hunk, p.line) == (at.file, at.hunk, at.line) && p.half.is_none_or(|h| h == half))
    }

    /// Without what `over` lies over.
    fn under(mut self, over: Rect) -> Shown {
        let top = over.y + over.h;
        if over.y <= self.rows.y && top > self.rows.y {
            self.rows = Rect::new(self.rows.x, top, self.rows.w, (self.rows.y + self.rows.h - top).max(0.0));
            self.pieces.retain(|p| p.row.y >= top - 0.5);
        }
        self
    }
}

/// How the panel is drawn, for a screen that says where its diff is.
pub struct Frame<'a> {
    pub view: &'a ScreenView,
    pub areas: &'a Areas,
    /// Pixels to a point.
    pub s: f32,
}

/// The size of a window in pixels, and how many of them are a point.
type Size = ((f32, f32), f32);

/// What `Watched` keeps of what was told last, and what it was told for.
pub(super) type Kept<T> = RefCell<Option<((u64, Size), Option<Rc<T>>)>>;

/// The panel as one window shows it.
#[derive(Clone, Copy)]
pub struct InWindow<'a> {
    pub panel: &'a Watched,
    /// The window, in pixels, and pixels to a point.
    pub size: (f32, f32),
    pub scale: f32,
}

impl InWindow<'_> {
    /// The diff that shows now. It is worked out once for each change of the
    /// panel.
    pub fn shown(&self) -> Option<Rc<Shown>> {
        self.kept(&self.panel.shown, || self.panel.diff_in(self.size, self.scale))
    }

    /// The place of a finding that shows now, worked out as often.
    pub fn lit(&self) -> Option<Rc<Lit>> {
        self.kept(&self.panel.lit, || self.panel.lit_in(self.size, self.scale))
    }

    fn kept<T>(&self, kept: &Kept<T>, now: impl FnOnce() -> Option<T>) -> Option<Rc<T>> {
        let key = (self.panel.rev, (self.size, self.scale));
        let mut kept = kept.borrow_mut();
        match kept.as_ref() {
            Some((of, told)) if *of == key => told.clone(),
            _ => {
                let told = now().map(Rc::new);
                *kept = Some((key, told.clone()));
                told
            }
        }
    }

    /// Whether a press at `pos`, where the window has `hit`, is on the diff
    /// and on nothing that lies over it.
    pub fn is_on_diff(&self, hit: Hit, pos: (f32, f32)) -> bool {
        use Hit::{Git, GitAction, GitField, GitItem, GitLink, GitRow, GitRowAction};
        let of_page = matches!(hit, Git | GitAction(_) | GitField(_) | GitItem(_) | GitLink(_) | GitRow(_) | GitRowAction(..));
        of_page && self.shown().is_some_and(|shown| shown.area.contains(pos.0, pos.1))
    }

    /// Whether the file at `path` of the repository at `root` has nothing in
    /// the diff `of` any more: the status says so, also while another page
    /// shows, or the diff is still to be read again. One that was kept from
    /// another day says nothing.
    pub fn has_left(&self, root: &Path, of: &Of, path: &Path) -> bool {
        let env = &self.panel.env;
        let status = env.git.status.as_ref().filter(|_| !env.git.kept && env.repo.root.as_deref() == Some(root));
        status.zip(of.group()).is_some_and(|(status, group)| {
            let files: &[FileChange] = match group {
                Group::Staged => &status.staged,
                Group::Unstaged => &status.unstaged,
                Group::Untracked => &status.untracked,
            };
            !files.iter().any(|f| f.path == path)
        })
    }
}

impl Panel {
    /// The diff that shows in a window of `size` pixels at `scale`.
    fn diff_in(&self, size: (f32, f32), scale: f32) -> Option<Shown> {
        if !self.open || self.is_covered() {
            return None;
        }
        self.framed(size, scale, |i, page, frame, ctx| {
            let shown = self.screens[i].diff(page, frame, ctx)?;
            Some(match notice(frame) {
                Some(over) => shown.under(over),
                None => shown,
            })
        })
    }

    /// The place of a finding that shows there. With something over the page
    /// it is the same one, but none of its lines is in view.
    pub(crate) fn lit_in(&self, size: (f32, f32), scale: f32) -> Option<Lit> {
        if !self.open {
            return None;
        }
        self.framed(size, scale, |i, page, frame, ctx| {
            let mut lit = self.screens[i].lit(page, frame, ctx)?;
            if self.is_covered() {
                lit.rows.clear();
            }
            Some(match notice(frame) {
                Some(over) => lit.under(over),
                None => lit,
            })
        })
    }

    /// Whether a dialog, a sheet or a menu lies over the page.
    fn is_covered(&self) -> bool {
        let i = self.section.index();
        self.dialog.is_some() || self.sheet.is_some() || self.bar_more || self.screens[i].menu_open(&self.stacks[i].top().page)
    }

    /// What `told` tells of the page that shows, as it is drawn: with the
    /// number of its screen.
    fn framed<T>(&self, size: (f32, f32), scale: f32, told: impl FnOnce(usize, &Page, &Frame, &Ctx) -> Option<T>) -> Option<T> {
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let page: &Page = &frame.page;
        let view = self.screen_view();
        let panel = git::rect_in(size, scale, self.mode(), (width(self.window.0) * scale).round());
        let areas = git::areas(panel, &view, scale);
        let c: Ctx = ctx(&self.env, self.filter_of(i, page), self.narrow(), &frame.list, self.body_size());
        told(i, page, &Frame { view: &view, areas: &areas, s: scale }, &c)
    }
}

/// Where the notice of the page lies over it, while there is one.
fn notice(frame: &Frame) -> Option<Rect> {
    frame.view.notice.as_ref().map(|_| git::notice_rect(frame.areas, frame.view, frame.s))
}

#[cfg(test)]
pub(crate) mod tests;
