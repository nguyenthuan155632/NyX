//! The review of a pull request (from its page: ↩ on a file, or ⇧R): the
//! panel takes the whole window for it. The file tree on the left (by
//! directory, a viewed box per file, large directories folded), the
//! file's diff unified or split with its review threads under their lines,
//! and the pending-review bar at the bottom.
//!
//! Comments go to the viewer's pending review, which only they see until
//! it is submitted (Comment ⌥↩, Request changes ⇧⌘↩, Approve ⌘↩, each
//! confirmed first, never on a plain Return). Marking a file viewed shows
//! at once and is taken back, with a banner, when GitHub refuses it.
//!
//! The files and the diff are read once per head of the pull request (a
//! push reads them again); only the rows in view are made, and each
//! file's layout is kept per width and mode, so a 40-file, 20,000-line
//! pull request scrolls as a small one does.

mod content;
mod cursor;
mod files;
mod keys;
mod load;
mod pointing;
mod view;
mod write;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use nyx_git::github::{Cached, FileViewed, GitHub, LineComment, PendingReview, PrFiles, PrState, PullRequest, PullRequestDetail, ReviewEvent, ReviewTarget, ReviewThread, Side, split_path};
use nyx_git::{Diff, DiffLimits, Error, FileDiff, LineKind};

use super::dialog::{Confirm, Dialog};
use super::github::{Access, CACHE_LANE, DIFF_BOUND, DIFF_GROUP, DIFF_LANE, FILES_BOUND, FILES_GROUP, FILES_LANE, WRITE_LANE};
use super::input::Input;
use super::flow::{self, Act};
use super::rich;
use super::shared::{self, epoch, short_age};
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::{self, Edit, TextArea};
use super::worker::{Done, Job};
use super::{Key, Mods, PAD as BODY_PAD, RAIL_W, pull, pulls};
use crate::ui::git::cards::FieldView;
use crate::ui::git::diff::{Kind, piece};
use crate::ui::git::review::{
    BarView, CARD_BETWEEN, CARD_BOTTOM, CARD_GAP, CARD_PAD, CARD_TEXT_X, CARD_TOP, Card, CardLine, Column, Composer, DiffArea, DiffPart,
    FileHead, Geometry, Half, HeadView, NEXT_H, ReviewView, Row, TREE_PITCH, Totals, TreeKind, TreeRow, TreeView, geometry,
};
use crate::ui::git::split::{self, Layout, Mode, Part, Stop};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, NoticeView, ScreenView, Span, Status, Tone};

#[cfg(test)]
pub use content::place_threads;
pub use content::target;
pub use files::file_url;
#[cfg(test)]
pub use files::sha256;
pub use keys::shortcuts;
use write::approval_stands;

/// `Screen::action` indices of the review's controls.
pub const CLOSE: u8 = 0;
pub const UNIFIED: u8 = 1;
pub const SPLIT: u8 = 2;
pub const FILTER: u8 = 3;
pub const COMMENT: u8 = 4;
pub const VIEWED: u8 = 5;
pub const NEXT: u8 = 6;
pub const SUBMIT_COMMENT: u8 = 7;
pub const SUBMIT_CHANGES: u8 = 8;
pub const SUBMIT_APPROVE: u8 = 9;
pub const DISCARD: u8 = 10;
pub const OPEN_FILE: u8 = 11;
pub const SEND: u8 = 12;
pub const FIELD: u8 = 13;
pub const RETRY: u8 = 14;
/// A thread's "Reply…" (`THREAD + 2k`) and Resolve (`+ 1`), for the
/// threads in view in order.
pub const THREAD: u8 = 20;
const THREADS: usize = 10;
/// The tree's rows in view, their viewed boxes, the diff's rows in view.
pub const TREE: u8 = 40;
pub const TREE_BOX: u8 = 100;
const TREE_SLOTS: usize = 60;
pub const LINE: u8 = 160;
const LINE_SLOTS: usize = 94;

/// A directory with more changed files than this starts folded.
pub const FOLD_ABOVE: usize = 12;
/// Lines of a comment field.
const FIELD_MIN: usize = 3;
const FIELD_MAX: usize = 10;
/// How far the wheel and keys scroll where the cursor does not move.
const STEP: f32 = split::LINE_H;

/// What a comment's draft is for: a line of a file, or a reply in a
/// thread. Drafts are kept for the session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Draft {
    /// On `line` of `side`; on a range, `start` is its first line.
    Line { number: u32, path: String, side: Side, line: u32, start: Option<(Side, u32)> },
    Reply { thread: String },
}

/// Where a comment goes: GitHub's path, side and line, and the hunk and
/// line of the diff it is under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub side: Side,
    pub line: u32,
    pub hunk: usize,
    pub index: usize,
}

/// What the tree selection is on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sel {
    File(String),
    Dir(String),
}

/// A row of the tree.
#[derive(Clone, Debug, PartialEq)]
enum Entry {
    Dir { dir: String, name: String, indent: f32, folded: bool, files: usize, viewed: usize },
    File { index: usize, indent: f32 },
}

/// The layout of the file shown, and what it was made for.
type LayoutKey = (String, usize, Mode, usize);

/// Something laid out between the diff's rows.
#[derive(Clone, Debug)]
struct Insert {
    /// After this row; `None` above the first.
    after: Option<usize>,
    height: f32,
    item: Item,
}

#[derive(Clone, Debug)]
enum Item {
    Label(String),
    Thread { index: usize, column: Column, stop: Option<usize> },
    Composer(Column),
}

/// The scrolled content of the diff: rows, what is between them, and the
/// "next file" row after them.
struct Content {
    layout: Rc<Layout>,
    inserts: Vec<Insert>,
    /// Heights of the inserts above the first row, and of all of them.
    above: f32,
    /// For each insert after a row, the sum of the heights of those
    /// before it (`after` order).
    after: Vec<(usize, f32)>,
    total: f32,
}

impl Content {
    /// The sum of the heights of the inserts after rows before `row`.
    fn extra_before(&self, row: usize) -> f32 {
        let k = self.after.partition_point(|(a, _)| *a < row);
        if k == 0 { 0.0 } else { self.after[k - 1].1 }
    }

    fn y_row(&self, row: usize) -> f32 {
        self.above + self.layout.tops[row] + self.extra_before(row)
    }

    /// Top and bottom of stop `k`'s rows.
    fn stop_span(&self, k: usize) -> (f32, f32) {
        let s = &self.layout.stops[k];
        (self.y_row(s.row), self.y_row(s.end) + self.layout.rows[s.end].height())
    }

    fn next_y(&self) -> f32 {
        self.above + self.layout.total + self.after.last().map_or(0.0, |a| a.1)
    }

    /// Top and bottom of the first insert whose item is `is`.
    fn insert_span(&self, is: impl Fn(&Item) -> bool) -> Option<(f32, f32)> {
        let (mut top, mut j) = (0.0, 0);
        for i in &self.inserts {
            match i.after {
                None => {
                    if is(&i.item) {
                        return Some((top, top + i.height));
                    }
                    top += i.height;
                }
                Some(a) => {
                    if is(&i.item) {
                        let end = self.above + self.layout.tops[a] + self.layout.rows[a].height() + self.after[j].1;
                        return Some((end - i.height, end));
                    }
                    j += 1;
                }
            }
        }
        None
    }
}

/// What a submit or discard dialog was opened on: that pull request at
/// that head, with that pending review. The dialog is confirmed for those
/// or for nothing.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    tag: &'static str,
    number: u32,
    head: String,
    pending: Option<String>,
}

/// The view, and what its slots of clicks stand for.
struct Built {
    view: ReviewView,
    tree: Vec<usize>,
    lines: Vec<usize>,
    threads: Vec<String>,
    /// What the links and folds of the cards in view do (`Hit::GitLink`).
    links: Vec<CardAct>,
}

/// What a link or fold of a thread's comment does.
#[derive(Clone, Debug, PartialEq)]
enum CardAct {
    /// A link, as written.
    Link(String),
    /// Fold `n` of comment `id`, and whether it shows open.
    Fold(String, usize, bool),
    /// Show or hide comment `id`, which GitHub hides.
    Unhide(String, bool),
}

/// A review submitted: how, its text, and the pending review it was (its
/// id), if it was one.
#[derive(Clone, Debug)]
pub struct Submitted {
    pub event: ReviewEvent,
    pub body: String,
    pub pending: Option<String>,
}

#[derive(Default)]
pub struct Review {
    /// Characters a row of the comment field holds, as last laid out
    /// (its column's width): the field wraps there. 0 until laid out.
    wrap: std::cell::Cell<super::textarea::Wrap>,
    number: Option<u32>,
    /// The head the files and the diff are of.
    head: Option<String>,
    files: Option<PrFiles>,
    files_error: Option<Error>,
    diff: Option<Arc<Diff>>,
    /// The file of each path in `diff`.
    index: HashMap<String, usize>,
    diff_error: Option<Error>,
    /// When the files were last read.
    read_at: Option<SystemTime>,
    current: Option<String>,
    sel: Option<Sel>,
    /// Where the wheel left the tree, and the selection it was turned at:
    /// the tree goes back to following the selection once that moves.
    tree_top: Option<(Option<Sel>, f32)>,
    /// Directories folded or unfolded by hand.
    folded: HashMap<String, bool>,
    filter: Input,
    filtering: bool,
    mode: Mode,
    /// The cursor's line (hunk, line) and its side in split mode.
    cursor: Option<(usize, usize)>,
    /// In split mode the cursor is on the old side.
    left: bool,
    /// The other end of a range of lines (⇧J / ⇧K, ⇧-click), as
    /// (hunk, line), and its side in split mode.
    anchor: Option<(usize, usize, bool)>,
    top: f32,
    layout: RefCell<Option<(LayoutKey, Rc<Layout>)>>,
    drafts: HashMap<Draft, TextArea>,
    composing: Option<Draft>,
    typing: bool,
    /// Comments and replies on their way, by draft: each once at a time.
    /// Kept, like the drafts, across reviews of other pull requests.
    sending: HashSet<Draft>,
    /// Threads being resolved or reopened, by id (kept across reviews).
    resolving: HashSet<String>,
    /// The pending review as the last comment left it, until the detail
    /// is read again.
    pending: Option<Option<PendingReview>>,
    viewed_seq: u64,
    /// A viewed mark on its way: its number and the mark before it.
    inflight: HashMap<String, (u64, FileViewed)>,
    failed: Option<(String, String)>,
    /// A review being submitted or discarded, by pull request (kept across
    /// reviews of other pull requests).
    /// The button it went from and what that button says meanwhile.
    busy: HashMap<u32, (u8, &'static str)>,
    /// What the submit or discard dialog open was asked for.
    asked: Option<Asked>,
    /// The reviews on their way, by pull request: how and with what text.
    submitting: HashMap<u32, Submitted>,
    /// Reviews GitHub took, taken by `Pulls` to show them before GitHub's
    /// reads have them.
    submitted: Vec<(u32, Submitted)>,
    /// The pull request's detail (threads, pending review) reads again.
    reload: bool,
    /// Folds of comments opened or closed by hand (comment, fold), and
    /// hidden comments shown.
    folds: HashMap<(String, usize), bool>,
    unhidden: HashSet<String>,
    /// Resolved threads opened to read their comments, by id.
    open_threads: HashSet<String>,
    /// Diffs read this session, by pull request and head, the last used
    /// last (kept across reviews of other pull requests): a diff at one
    /// head never changes.
    diffs: Vec<((u32, String), Arc<Diff>)>,
    /// The files changed since they were saved to disk (`flush`).
    files_unsaved: bool,
}

fn button(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}
