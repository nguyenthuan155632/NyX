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
use super::shared::{epoch, short_age};
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::{Edit, TextArea};
use super::worker::{Done, Job};
use super::{Key, Mods, PAD as BODY_PAD, RAIL_W};
use crate::ui::git::cards::FieldView;
use crate::ui::git::diff::{Kind, piece};
use crate::ui::git::review::{
    BarView, CARD_BETWEEN, CARD_BOTTOM, CARD_GAP, CARD_PAD, CARD_TEXT_X, CARD_TOP, Card, CardLine, Column, Composer, DiffArea, DiffPart,
    FileHead, Geometry, Half, HeadView, NEXT_H, ReviewView, Row, TREE_PITCH, Totals, TreeKind, TreeRow, TreeView, geometry,
};
use crate::ui::git::split::{self, Layout, Mode, Part, Stop};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, ChipStyle, ChipView, Hint, Icon, NoticeView, ScreenView, Span, Status, Tone};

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

/// Diffs held in memory, besides those on disk.
const DIFFS_HELD: usize = 6;

/// The name a pull request's diff at a head is kept under.
fn diff_id(n: u32, head: &str) -> String {
    format!("{n}-{head}")
}

fn button(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}

fn status_of(f: &nyx_git::github::PrFile) -> Status {
    Status::of(f.status)
}

/// The kind of a diff line as drawn.
fn kind(k: LineKind) -> Kind {
    match k {
        LineKind::Context => Kind::Context,
        LineKind::Added => Kind::Added,
        LineKind::Removed => Kind::Removed,
    }
}

/// Where a comment on stop `stop` goes, on side `side` (the side chosen
/// in split mode; unified passes `Right`): added lines are on the right
/// with their new number, removed ones on the left with their old one,
/// context lines on the side chosen. Or why GitHub cannot take one.
pub fn target(file: &FileDiff, stop: &Stop, side: Side) -> Result<Target, &'static str> {
    if file.binary {
        return Err("GitHub takes no comments on a binary file.");
    }
    let index = match (stop.left, stop.right) {
        (Some(l), Some(r)) if l == r => l,
        (Some(l), Some(r)) => {
            if side == Side::Left {
                l
            } else {
                r
            }
        }
        (Some(l), None) => l,
        (None, Some(r)) => r,
        (None, None) => return Err("This row has no line to comment on."),
    };
    let line = file.hunks.get(stop.hunk).and_then(|h| h.lines.get(index)).ok_or("This line is not in the diff.")?;
    let (side, number) = match line.kind {
        LineKind::Added => (Side::Right, line.new_line),
        LineKind::Removed => (Side::Left, line.old_line),
        LineKind::Context if side == Side::Left => (Side::Left, line.old_line),
        LineKind::Context => (Side::Right, line.new_line),
    };
    let line = number.ok_or("This line has no number GitHub can take.")?;
    Ok(Target { side, line, hunk: stop.hunk, index })
}

/// Where each thread of `threads` (on this file) goes: under a stop and on
/// a side, or, when its line is not in the diff shown (outdated, or past
/// where the diff is cut), at the top of the file.
pub fn place_threads(file: &FileDiff, layout: &Layout, threads: &[&ReviewThread]) -> (Vec<(usize, usize, Side)>, Vec<usize>) {
    let (mut under, mut top) = (Vec::new(), Vec::new());
    for (k, t) in threads.iter().enumerate() {
        let found = t.line.and_then(|n| {
            file.hunks.iter().enumerate().find_map(|(hi, h)| {
                h.lines
                    .iter()
                    .position(|l| match t.side {
                        Side::Right => l.kind != LineKind::Removed && l.new_line == Some(n),
                        Side::Left => l.kind != LineKind::Added && l.old_line == Some(n),
                    })
                    .map(|li| (hi, li))
            })
        });
        match found.and_then(|(h, l)| layout.stop_of(h, l)) {
            Some(stop) => under.push((stop, k, t.side)),
            None => top.push(k),
        }
    }
    (under, top)
}

/// SHA-256 of `data`, as GitHub names a file's anchor on the Files page
/// (`#diff-` and the hex of its path's hash).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74,
        0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d,
        0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e,
        0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
        0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// The link to `path` on the Files page of the pull request at `url`.
pub fn file_url(url: &str, path: &str) -> String {
    let hex: String = sha256(path.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("{url}/files#diff-{hex}")
}

/// The keys of the review, for the shortcuts sheet.
pub fn shortcuts() -> Vec<(Vec<String>, String)> {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["n", "p"], "Next / previous file"),
        k(&["]", "["], "Next / previous change"),
        k(&["j", "k", "⌃N", "⌃P"], "Next / previous line"),
        k(&["Space", "⇧Space"], "Page down / up"),
        k(&["PageUp", "PageDown"], "Page up / down"),
        k(&["Home", "End", "⇧G"], "Top / bottom"),
        k(&["←", "→", "h", "l"], "Old or new side (split)"),
        k(&["v"], "Mark file viewed"),
        k(&["c"], "Comment on line, or on the range chosen"),
        k(&["⇧J", "⇧K"], "Choose a range of lines (⇧-click too)"),
        k(&["r"], "Reply to the line's thread  (read again after an error)"),
        k(&["x"], "Resolve the line's thread"),
        k(&["z"], "Show or hide the line's resolved thread (every one of the file elsewhere)"),
        k(&["d"], "Unified / split"),
        k(&["t"], "Filter files"),
        k(&["↩"], "Fold or unfold a directory"),
        k(&["o"], "Open the file on GitHub"),
        k(&["⌘↩"], "Approve"),
        k(&["⇧⌘↩"], "Request changes"),
        k(&["⌥↩"], "Comment"),
        k(&["⌘⌫"], "Discard the pending review"),
        k(&["⌃R"], "Read the review again from GitHub"),
        k(&["Esc"], "Close review"),
    ]
}

/// The viewer's latest review approves and no review has been asked of
/// them since.
fn approval_stands(d: &PullRequestDetail) -> bool {
    d.reviewers.iter().any(|r| !r.team && !r.requested && r.who.login == d.viewer && r.state == nyx_git::github::ReviewState::Approved)
}

impl Review {
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    /// Open the review of pull request `n` at `at` (else at the first file
    /// not viewed). `files` are those its page read, shown until the
    /// review's own read comes.
    pub fn open(&mut self, n: u32, at: Option<String>, detail: Option<&PullRequestDetail>, files: Option<&PrFiles>, ctx: &Ctx) {
        let head = detail.map(|d| d.head_sha.clone());
        if self.number != Some(n) {
            // What is on its way stays known: back on that pull request a
            // send, a resolve or a submit cannot go twice.
            let (drafts, sending, resolving, busy) = (std::mem::take(&mut self.drafts), std::mem::take(&mut self.sending), std::mem::take(&mut self.resolving), std::mem::take(&mut self.busy));
            let (mode, diffs) = (self.mode, std::mem::take(&mut self.diffs));
            *self = Review { drafts, mode, sending, resolving, busy, diffs, ..Review::default() };
            self.number = Some(n);
        }
        self.failed = None;
        self.filtering = false;
        if self.files.is_none() {
            self.files = files.cloned();
        }
        // The files as last read, shown while GitHub is read.
        if self.files.is_none()
            && let Some((gh, dir)) = ctx.github.kept()
        {
            ctx.run(Job::new(CACHE_LANE, "rv-files-kept", move |_| Ok::<_, Error>((n, gh.load_in_group::<PrFiles>(&dir, FILES_GROUP, &n.to_string())))));
        }
        let stale = head.is_some() && self.head.is_some() && head != self.head;
        if self.head.is_none() || stale {
            self.head = head;
        }
        if self.files_for_head_missing() || stale {
            self.load_files(ctx);
        }
        if self.diff.is_none() || stale {
            self.load_diff(false, ctx);
        }
        match at {
            Some(p) => self.show(&p),
            None if self.current.is_none() => self.show_first(),
            None => {}
        }
    }

    fn files_for_head_missing(&self) -> bool {
        self.read_at.is_none()
    }

    fn load_files(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        let head = self.head.clone();
        ctx.run(Job::new(FILES_LANE, "rv-files", move |_| gh.pull_request_files(n).map(|f| (n, head, f))).coalesced());
    }

    /// Read the diff at the head known: from memory or disk when it was
    /// read before at that head (it never changes), else from GitHub, and
    /// kept. `fresh` (⌃R): from GitHub whatever was kept.
    fn load_diff(&mut self, fresh: bool, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        let head = self.head.clone();
        if !fresh
            && let Some(h) = &head
            && let Some(i) = self.diffs.iter().position(|(k, _)| *k == (n, h.clone()))
        {
            let held = self.diffs.remove(i);
            self.set_diff(Arc::clone(&held.1));
            self.diffs.push(held);
            return;
        }
        let kept = ctx.github.kept().filter(|_| head.is_some());
        let Some(gh) = ctx.github.handle().cloned() else {
            // Offline: the copy on disk, if there is one.
            if let (Some((gh, dir)), Some(h)) = (kept, head) {
                ctx.run(Job::new(CACHE_LANE, "rv-diff-kept", move |_| Ok::<_, Error>((n, Some(h.clone()), gh.load_in_group::<Diff>(&dir, DIFF_GROUP, &diff_id(n, &h)).map(|c| Arc::new(c.value))))));
            }
            return;
        };
        ctx.run(
            Job::new(DIFF_LANE, "rv-diff", move |_| {
                let id = head.as_deref().map(|h| diff_id(n, h));
                if !fresh
                    && let (Some((kgh, dir)), Some(id)) = (&kept, &id)
                    && let Some(c) = kgh.load_in_group::<Diff>(dir, DIFF_GROUP, id)
                {
                    return Ok((n, head, Arc::new(c.value)));
                }
                let d = gh.pull_request_diff(n, DiffLimits::default())?;
                if let (Some((kgh, dir)), Some(id)) = (&kept, &id) {
                    // Too big, or a folder that cannot be written: read
                    // from GitHub again next time.
                    let _ = kgh.save_in_group(dir, DIFF_GROUP, id, &Cached { value: &d, fetched_at: epoch(SystemTime::now()) }, DIFF_BOUND);
                }
                Ok((n, head, Arc::new(d)))
            })
            .coalesced(),
        );
    }

    /// Show `diff`: the files' places in it, and the cursor and the layout
    /// made again.
    fn set_diff(&mut self, diff: Arc<Diff>) {
        self.index = diff.files.iter().enumerate().filter_map(|(i, f)| f.path().map(|p| (p.to_string_lossy().into_owned(), i))).collect();
        self.diff = Some(diff);
        self.diff_error = None;
        self.layout.replace(None);
        self.cursor = None;
    }

    /// Hold `diff` of pull request `n` at `head` for the session.
    fn hold(&mut self, n: u32, head: &str, diff: &Arc<Diff>) {
        self.diffs.retain(|(k, _)| *k != (n, head.to_string()));
        self.diffs.push(((n, head.to_string()), Arc::clone(diff)));
        if self.diffs.len() > DIFFS_HELD {
            self.diffs.remove(0);
        }
    }

    /// Save the files as they show (the viewed marks GitHub took with
    /// them), if they changed since.
    pub fn flush(&mut self, ctx: &Ctx) {
        if !std::mem::take(&mut self.files_unsaved) {
            return;
        }
        let (Some(n), Some(files), Some((gh, dir))) = (self.number, self.files.clone(), ctx.github.kept()) else {
            return;
        };
        ctx.run(Job::new(CACHE_LANE, "rv-save", move |_| {
            let _ = gh.save_in_group(&dir, FILES_GROUP, &n.to_string(), &Cached { value: files, fetched_at: epoch(SystemTime::now()) }, FILES_BOUND);
            Ok::<_, Error>(())
        }));
    }

    /// The pull request's detail was read: a new head reads the files and
    /// the diff again; the pending review is GitHub's again.
    pub fn on_detail(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) {
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number) else {
            return;
        };
        self.pending = None;
        // A thread replied to may be resolved away now.
        self.settle(Some(d), ctx);
        match &self.head {
            None => self.head = Some(d.head_sha.clone()),
            Some(h) if *h != d.head_sha => {
                self.head = Some(d.head_sha.clone());
                self.load_files(ctx);
                self.load_diff(false, ctx);
            }
            Some(_) => {}
        }
    }

    /// The reviews submitted since the last call.
    pub fn take_submitted(&mut self) -> Vec<(u32, Submitted)> {
        std::mem::take(&mut self.submitted)
    }

    /// Read the files and the diff again (⌃R): the files' viewed marks
    /// and a head pushed since are GitHub's again.
    pub fn read_again(&mut self, ctx: &Ctx) {
        self.files_error = None;
        self.diff_error = None;
        self.load_files(ctx);
        self.load_diff(true, ctx);
    }

    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload)
    }

    pub fn editing(&self) -> bool {
        (self.composing.is_some() && self.typing) || self.filtering
    }

    // The tree --------------------------------------------------------------

    fn file_index(&self, path: &str) -> Option<usize> {
        self.files.as_ref()?.files.iter().position(|f| f.path == path)
    }

    /// The tree's rows: directories in path order, each with its files;
    /// a directory past the one above it shows the rest of its path,
    /// indented. While the filter has text, only the files that match, and
    /// no directory is folded.
    fn entries(&self) -> Vec<Entry> {
        let Some(files) = &self.files else {
            return Vec::new();
        };
        let needle = self.filter.text.trim().to_lowercase();
        let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for (i, f) in files.files.iter().enumerate() {
            if !needle.is_empty() && !f.path.to_lowercase().contains(&needle) {
                continue;
            }
            let dir = split_path(&f.path).0.trim_end_matches('/').to_string();
            match at.get(&dir) {
                Some(&g) => groups[g].1.push(i),
                None => {
                    at.insert(dir.clone(), groups.len());
                    groups.push((dir, vec![i]));
                }
            }
        }
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = Vec::new();
        let mut parent: Option<String> = None;
        for (dir, mut members) in groups {
            members.sort_by(|&a, &b| split_path(&files.files[a].path).1.cmp(split_path(&files.files[b].path).1));
            let nested = parent.as_ref().filter(|p| !p.is_empty() && dir.starts_with(&format!("{p}/")));
            let (name, indent) = match nested {
                Some(p) => (dir[p.len() + 1..].to_string(), 14.0),
                None => (dir.clone(), 0.0),
            };
            if !nested.is_some() {
                parent = Some(dir.clone());
            }
            let folded = needle.is_empty() && self.folded.get(&dir).copied().unwrap_or(members.len() > FOLD_ABOVE);
            let viewed = members.iter().filter(|&&i| files.files[i].viewed == FileViewed::Viewed).count();
            if !dir.is_empty() {
                out.push(Entry::Dir { dir: dir.clone(), name, indent, folded, files: members.len(), viewed });
            }
            if !folded {
                let fi = if dir.is_empty() { 0.0 } else { indent + 20.0 };
                out.extend(members.into_iter().map(|index| Entry::File { index, indent: fi }));
            }
        }
        out
    }

    /// Where `n` and `p` stop: files, and folded directories (↩ unfolds).
    fn stops(entries: &[Entry]) -> Vec<usize> {
        entries.iter().enumerate().filter(|(_, e)| matches!(e, Entry::File { .. } | Entry::Dir { folded: true, .. })).map(|(k, _)| k).collect()
    }

    fn entry_sel(&self, e: &Entry) -> Option<Sel> {
        match e {
            Entry::Dir { dir, .. } => Some(Sel::Dir(dir.clone())),
            Entry::File { index, .. } => self.files.as_ref().map(|f| Sel::File(f.files[*index].path.clone())),
        }
    }

    fn sel_entry(&self, entries: &[Entry]) -> Option<usize> {
        let sel = self.sel.as_ref()?;
        entries.iter().position(|e| self.entry_sel(e).as_ref() == Some(sel))
    }

    /// Show the file at `path`, its directory unfolded.
    fn show(&mut self, path: &str) {
        if self.current.as_deref() != Some(path) {
            self.current = Some(path.to_string());
            self.cursor = None;
            self.top = 0.0;
        }
        self.sel = Some(Sel::File(path.to_string()));
        let dir = split_path(path).0.trim_end_matches('/').to_string();
        if self.entries().iter().any(|e| matches!(e, Entry::Dir { dir: d, folded: true, .. } if *d == dir)) {
            self.folded.insert(dir, false);
        }
    }

    /// The first file not viewed, in the tree's order, else the first.
    fn show_first(&mut self) {
        let Some(files) = &self.files else {
            return;
        };
        let order = self.order();
        let first = order.iter().find(|&&i| files.files[i].viewed != FileViewed::Viewed).or(order.first()).map(|&i| files.files[i].path.clone());
        if let Some(p) = first {
            self.show(&p);
        }
    }

    /// Every file in the tree's order, folded or not.
    fn order(&self) -> Vec<usize> {
        let Some(files) = &self.files else {
            return Vec::new();
        };
        let mut v: Vec<usize> = (0..files.files.len()).collect();
        let key = |i: &usize| {
            let (d, n) = split_path(&files.files[*i].path);
            (d.trim_end_matches('/').to_string(), n.to_string())
        };
        v.sort_by_key(key);
        v
    }

    /// `n` (1) or `p` (-1): the next file or folded directory of the tree.
    fn step_file(&mut self, dir: isize) {
        let entries = self.entries();
        let stops = Self::stops(&entries);
        if stops.is_empty() {
            return;
        }
        let at = self.sel_entry(&entries);
        let next = match at {
            None => Some(if dir > 0 { stops[0] } else { stops[stops.len() - 1] }),
            Some(e) => {
                if dir > 0 {
                    stops.iter().copied().find(|&s| s > e)
                } else {
                    stops.iter().rev().copied().find(|&s| s < e)
                }
            }
        };
        if let Some(k) = next {
            match &entries[k] {
                Entry::File { index, .. } => {
                    let p = self.files.as_ref().map(|f| f.files[*index].path.clone()).unwrap_or_default();
                    self.show(&p);
                }
                Entry::Dir { dir, .. } => self.sel = Some(Sel::Dir(dir.clone())),
            }
        }
    }

    /// Fold or unfold directory `dir`; the selection goes to it when it
    /// held the file selected.
    fn toggle_dir(&mut self, dir: &str) {
        let entries = self.entries();
        let Some(Entry::Dir { folded, .. }) = entries.iter().find(|e| matches!(e, Entry::Dir { dir: d, .. } if d == dir)) else {
            return;
        };
        let now = !folded;
        self.folded.insert(dir.to_string(), now);
        if now && let Some(Sel::File(p)) = &self.sel
            && split_path(p).0.trim_end_matches('/') == dir
        {
            self.sel = Some(Sel::Dir(dir.to_string()));
        }
    }

    // The diff ----------------------------------------------------------------

    fn file_diff(&self) -> Option<&FileDiff> {
        let path = self.current.as_ref()?;
        let i = *self.index.get(path)?;
        self.diff.as_ref()?.files.get(i)
    }

    /// The width of the diff's rows, the mode shown and the geometry.
    fn geo(&self, ctx: &Ctx, banner: bool, bar: bool) -> (Geometry, Mode) {
        let (w, h) = (ctx.width + 2.0 * BODY_PAD, ctx.room + 2.0 * BODY_PAD);
        let g = geometry(w, h, w + RAIL_W, banner, bar);
        (g, split::effective(self.mode, g.diff.w))
    }

    fn layout(&self, file: &FileDiff, mode: Mode, width: f32, mono: f32) -> Rc<Layout> {
        let cols = split::columns(mode, width, mono);
        let key: LayoutKey = (self.current.clone().unwrap_or_default(), self.diff.as_ref().map_or(0, |d| Arc::as_ptr(d) as usize), mode, cols);
        let mut slot = self.layout.borrow_mut();
        if let Some((k, l)) = slot.as_ref()
            && *k == key
        {
            return Rc::clone(l);
        }
        let l = Rc::new(split::layout(file, mode, cols));
        *slot = Some((key, Rc::clone(&l)));
        l
    }

    fn threads<'a>(&self, d: Option<&'a PullRequestDetail>) -> Vec<&'a ReviewThread> {
        let (Some(d), Some(path)) = (d, self.current.as_ref()) else {
            return Vec::new();
        };
        d.threads.iter().filter(|t| t.path == *path).collect()
    }

    /// The pending review: the one the last comment left, else GitHub's.
    fn pending_review<'a>(&'a self, d: Option<&'a PullRequestDetail>) -> Option<&'a PendingReview> {
        match &self.pending {
            Some(p) => p.as_ref(),
            None => d.and_then(|d| d.pending_review.as_ref()),
        }
    }

    /// The card of thread `t` at `width` points of card: its parts, and
    /// its row's height.
    /// With `links`, the card's links and folds are numbered after those
    /// in it, and added to it.
    fn card(&self, t: &ReviewThread, d: &PullRequestDetail, width: f32, top: bool, links: Option<&mut Vec<CardAct>>, ctx: &Ctx) -> Card {
        use crate::ui::git::rich::{Cell, RichLine, Run};
        let mut acts: Vec<CardAct> = Vec::new();
        let mut parts = Vec::new();
        let mut y = 0.0;
        let push = |parts: &mut Vec<(f32, CardLine)>, y: &mut f32, l: CardLine| {
            let h = l.height();
            parts.push((*y, l));
            *y += h;
        };
        // A resolved thread is folded, as GitHub folds it, until opened.
        let folded = t.resolved && !self.open_threads.contains(&t.id);
        if top || t.resolved {
            let line = t.line.or(t.original_line).map(|n| format!("line {n}")).unwrap_or_default();
            let mut chips = Vec::new();
            if t.outdated {
                chips.push(ChipView { text: "Outdated".into(), style: ChipStyle::Plain, tone: Tone::Dim, ..ChipView::default() });
            }
            if t.resolved {
                chips.push(ChipView { text: "Resolved".into(), style: ChipStyle::Plain, icon: Some(Icon::Check), tone: Tone::Mint, ..ChipView::default() });
            }
            let n = t.comments.len();
            let text = if t.resolved && !top { format!("{n} comment{}", if n == 1 { "" } else { "s" }) } else { line };
            push(&mut parts, &mut y, CardLine::Place { text, chips });
            y += CARD_BETWEEN;
        }
        if !folded {
            for c in &t.comments {
                let mut name = if c.author.login == d.viewer { "you".to_string() } else { c.author.display_name().to_string() };
                if c.bot {
                    name.push_str(" (bot)");
                }
                push(&mut parts, &mut y, CardLine::Head { avatar: c.author.display_name().into(), name, pending: c.pending, age: short_age(c.created_at, ctx.now) });
                y += CARD_GAP;
                // Folded when GitHub hides it, with Show; "No text" when
                // nothing of it shows (only markup), so it is still seen.
                let text_w = (width - CARD_TEXT_X).max(60.0);
                if let Some(why) = c.minimized.as_deref() {
                    let open = self.unhidden.contains(&c.id);
                    let note = if why == "hidden" { "Hidden on GitHub. ".to_string() } else { format!("Hidden on GitHub as {why}. ") };
                    let stop = acts.len() as u32;
                    acts.push(CardAct::Unhide(c.id.clone(), open));
                    let runs = vec![
                        Run { text: note, size: 13.0, tone: Tone::Dim, ..Run::default() },
                        Run { text: if open { "Hide".into() } else { "Show".into() }, size: 13.0, tone: Tone::Blue, stop: Some(stop), ..Run::default() },
                    ];
                    let line = RichLine { height: 20.0, frames: Vec::new(), cells: vec![Cell { x: 0.0, w: text_w, runs, ..Cell::default() }] };
                    push(&mut parts, &mut y, CardLine::Rich(line));
                    if !open {
                        y += CARD_BETWEEN;
                        continue;
                    }
                    y += 6.0;
                }
                let blocks = rich::parse(&c.body);
                let open = |n: usize, start: bool| self.folds.get(&(c.id.clone(), n)).copied().unwrap_or(start);
                let f = flow::lay_out(&blocks, &flow::Opts { width: text_w, mono: ctx.mono, open: &open });
                if f.lines.is_empty() {
                    push(&mut parts, &mut y, CardLine::Text(vec![Span::plain("No text").tone(Tone::Dim)]));
                }
                let base = acts.len();
                let mut shown = vec![false; f.stops.len()];
                for mut line in f.lines {
                    for r in line.runs() {
                        if let Some(k) = r.stop
                            && r.text == "▼"
                        {
                            shown[k as usize] = true;
                        }
                    }
                    line.offset(base as u32);
                    push(&mut parts, &mut y, CardLine::Rich(line));
                }
                for (k, a) in f.stops.into_iter().enumerate() {
                    acts.push(match a {
                        Act::Link(l) => CardAct::Link(l),
                        Act::Fold(n) => CardAct::Fold(c.id.clone(), n, shown[k]),
                    });
                }
                y += CARD_BETWEEN;
            }
        }
        let key = Draft::Reply { thread: t.id.clone() };
        if self.composing.as_ref() == Some(&key) {
            self.wrap.set(super::textarea::ui_wrap(width, 12.5));
            let rows = self.rows_of(&key);
            push(&mut parts, &mut y, CardLine::Field(self.field(&key, rows, "Write a reply", "Reply")));
        } else {
            let label = if t.resolved { "Unresolve" } else { "Resolve" };
            let resolve = ActionView { button: ButtonView { icon: Some(Icon::Check), ..button(label, None, ButtonKind::Ghost) }, action: 0 };
            let fold = t.resolved.then(|| {
                let n = t.comments.len();
                let label = if folded { format!("Show {n} comment{}", if n == 1 { "" } else { "s" }) } else { "Hide".to_string() };
                ActionView { button: button(&label, Some("z"), ButtonKind::Ghost), action: 0 }
            });
            push(&mut parts, &mut y, CardLine::Actions { reply: (!t.resolved).then_some(0), resolve: Some(resolve), fold });
        }
        if let Some(links) = links {
            let base = links.len() as u32;
            for (_, part) in &mut parts {
                if let CardLine::Rich(line) = part {
                    line.offset(base);
                }
            }
            links.extend(acts);
        }
        Card { column: Column::Full, height: CARD_TOP + 2.0 * CARD_PAD + y + CARD_BOTTOM, parts, selected: false, resolved: t.resolved }
    }

    /// Rows the field of `key` takes: its text's, wrapped at the field's
    /// width, between `FIELD_MIN` and `FIELD_MAX` (then it scrolls).
    fn rows_of(&self, key: &Draft) -> usize {
        self.drafts.get(key).map_or(1, |d| self.wrapped_rows(d)).clamp(FIELD_MIN, FIELD_MAX)
    }

    fn wrapped_rows(&self, d: &TextArea) -> usize {
        match self.wrap.get() {
            super::textarea::Wrap::Off => d.line_count(),
            w => d.rows_wrapped(w),
        }
    }

    fn field(&self, key: &Draft, rows: usize, placeholder: &str, label: &str) -> FieldView {
        let blank = self.drafts.get(key).is_none_or(TextArea::is_blank);
        let sending = self.sending.contains(key);
        let label = if sending { "Sending…" } else { label };
        let view = |d: &TextArea| match self.wrap.get() {
            super::textarea::Wrap::Off => d.view(rows),
            w => d.view_wrapped(rows, w),
        };
        FieldView {
            area: self.drafts.get(key).map(view).unwrap_or_else(|| view(&TextArea::default())),
            placeholder: placeholder.into(),
            focused: self.typing,
            rows,
            action: FIELD,
            button: Some(ActionView { button: ButtonView { disabled: blank || sending, ..button(label, Some("⌘↩"), ButtonKind::Primary) }, action: SEND }),
            note: None,
            hints: vec![Hint::new(&["Esc"], "keep draft")],
            mono: false,
        }
    }

    /// Everything between the rows of the file shown, and where it goes.
    fn content(&self, file: &FileDiff, layout: Rc<Layout>, d: Option<&PullRequestDetail>, split: bool, width: f32, ctx: &Ctx) -> Content {
        let threads = self.threads(d);
        let (under, top) = place_threads(file, &layout, &threads);
        let mut inserts = Vec::new();
        let card_w = |c: Column| if c == Column::Full { width - 24.0 - 2.0 * CARD_PAD } else { width / 2.0 - 18.0 - 2.0 * CARD_PAD };
        if let Some(d) = d {
            if !top.is_empty() {
                let label = if top.iter().all(|&k| threads[k].outdated) { "Outdated" } else { "Not in the diff shown" };
                inserts.push(Insert { after: None, height: 28.0, item: Item::Label(label.into()) });
                for &k in &top {
                    let h = self.card(threads[k], d, card_w(Column::Full), true, None, ctx).height;
                    let index = d.threads.iter().position(|t| t.id == threads[k].id).unwrap_or(0);
                    inserts.push(Insert { after: None, height: h, item: Item::Thread { index, column: Column::Full, stop: None } });
                }
            }
            for &(stop, k, side) in &under {
                let column = match (split, side) {
                    (false, _) => Column::Full,
                    (true, Side::Left) => Column::Left,
                    (true, Side::Right) => Column::Right,
                };
                let h = self.card(threads[k], d, card_w(column), false, None, ctx).height;
                let index = d.threads.iter().position(|t| t.id == threads[k].id).unwrap_or(0);
                inserts.push(Insert { after: Some(layout.stops[stop].end), height: h, item: Item::Thread { index, column, stop: Some(stop) } });
            }
        }
        // Under the line the draft is for, wherever the cursor went.
        if let Some(Draft::Line { side, .. }) = self.composing.as_ref().filter(|c| matches!(c, Draft::Line { .. }))
            && let Some(k) = self.draft_stop(file, &layout)
        {
            let column = match (split, side) {
                (false, _) => Column::Full,
                (true, Side::Left) => Column::Left,
                (true, Side::Right) => Column::Right,
            };
            // The field wraps at its column's width.
            self.wrap.set(super::textarea::ui_wrap(card_w(column) - 2.0 * CARD_PAD, 12.5));
            let rows = self.composing.as_ref().map_or(FIELD_MIN, |c| self.rows_of(c));
            inserts.push(Insert { after: Some(layout.stops[k].end), height: Composer::height_for(rows), item: Item::Composer(column) });
        }
        // In row order; under one line the old side's threads, the new
        // side's, then the comment being written.
        let rank = |i: &Insert| match i.item {
            Item::Label(_) => 0,
            Item::Thread { column: Column::Left, .. } => 1,
            Item::Thread { .. } => 2,
            Item::Composer(_) => 3,
        };
        inserts.sort_by_key(|i| (i.after.map_or(0, |a| a + 1), if i.after.is_none() { 0 } else { rank(i) }));
        let above: f32 = inserts.iter().filter(|i| i.after.is_none()).map(|i| i.height).sum();
        let mut sum = 0.0;
        let after = inserts
            .iter()
            .filter_map(|i| {
                i.after.map(|a| {
                    sum += i.height;
                    (a, sum)
                })
            })
            .collect();
        let mut c = Content { layout, inserts, above, after, total: 0.0 };
        c.total = c.next_y() + NEXT_H;
        c
    }

    /// The stop of the line the comment being written is for, when that
    /// line is in the file shown.
    fn draft_stop(&self, file: &FileDiff, layout: &Layout) -> Option<usize> {
        let Some(Draft::Line { path, side, line, .. }) = &self.composing else {
            return None;
        };
        if self.current.as_ref() != Some(path) {
            return None;
        }
        file.hunks.iter().enumerate().find_map(|(hi, h)| {
            let li = h.lines.iter().position(|l| match side {
                Side::Right => l.kind != LineKind::Removed && l.new_line == Some(*line),
                Side::Left => l.kind != LineKind::Added && l.old_line == Some(*line),
            })?;
            layout.stop_of(hi, li)
        })
    }

    /// The field being written in still shows: the comment's line is in
    /// the diff shown, the thread replied to is on the file shown and
    /// open. Else the field lets the keys go (the draft is kept, and the
    /// field shows again with its line), rather than take them while out
    /// of sight: after the diff was read again, another file shown, the
    /// thread resolved.
    fn settle(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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

    fn cursor_stop(&self, layout: &Layout) -> Option<usize> {
        let (h, l) = self.cursor?;
        layout.stop_of(h, l)
    }

    /// The side the cursor is on at stop `s` in mode `mode`.
    fn cursor_side(&self, s: &Stop, mode: Mode) -> Side {
        match (mode, s.left, s.right) {
            (Mode::Unified, _, _) => Side::Right,
            (_, Some(_), None) => Side::Left,
            (_, None, Some(_)) => Side::Right,
            _ if self.left => Side::Left,
            _ => Side::Right,
        }
    }

    /// Put the cursor on stop `k` of `layout`, keeping its side.
    fn set_cursor(&mut self, layout: &Layout, k: usize) {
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

    /// The shown file's layout and content in this context, if a file
    /// with a diff shows.
    fn laid(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<(Content, f32, Mode)> {
        let file = self.file_diff()?;
        let (g, mode) = self.geo(ctx, self.has_banner(d, ctx), self.has_bar(d, ctx));
        let layout = self.layout(file, mode, g.diff_rows.w, ctx.mono);
        Some((self.content(file, layout, d, mode == Mode::Split, g.diff_rows.w, ctx), g.diff_rows.h, mode))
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
    fn step_line(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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
    fn extend(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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
    fn step_change(&mut self, dir: isize, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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
    fn scroll_by(&mut self, by: f32, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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

    // Writes ------------------------------------------------------------------

    /// GitHub to write with, or why there is none.
    fn writer(&self, ctx: &Ctx) -> Result<GitHub, String> {
        if let Some(gh) = ctx.github.handle() {
            return Ok(gh.clone());
        }
        Err(match &ctx.github.access {
            Access::Offline(why) => format!("GitHub can't be reached ({why}). This waits until you're back online."),
            Access::NotSignedIn(_) => "Sign in to GitHub first (gh auth login).".into(),
            Access::GhMissing => "The GitHub CLI (gh) is not installed.".into(),
            _ => "GitHub is not reachable from this repository.".into(),
        })
    }

    fn refuse(&mut self, strong: &str, why: impl Into<String>) -> Reply {
        self.failed = Some((strong.into(), why.into()));
        Reply::Handled
    }

    /// `c`: a comment on the cursor's line, in a field under it.
    fn comment(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Can't comment.", why);
        }
        let (Some(n), Some(path)) = (self.number, self.current.clone()) else {
            return Reply::Handled;
        };
        let Some(file) = self.file_diff() else {
            return self.refuse("Can't comment here.", "This file has no diff NyX can show, so no line to comment on. Open it on GitHub (o).");
        };
        let Some((c, _, mode)) = self.laid(d, ctx) else {
            return Reply::Handled;
        };
        if c.layout.stops.is_empty() {
            let why = if file.binary { "GitHub takes no comments on a binary file." } else { "This file has no lines in the diff to comment on." };
            return self.refuse("Can't comment here.", why);
        }
        let Some(k) = self.cursor_stop(&c.layout) else {
            return self.refuse("Pick a line.", "Move to the line with j / k, then c.");
        };
        let s = c.layout.stops[k];
        // A range: from its first line to its last, in one hunk.
        let from = self.anchor.and_then(|(h, l, left)| c.layout.stop_of(h, l).map(|a| (a, left))).filter(|(a, _)| *a != k);
        let start = match from {
            Some((a, left)) => {
                let sa = c.layout.stops[a];
                let side_a = match (mode, sa.left, sa.right) {
                    (Mode::Unified, _, _) => Side::Right,
                    (_, Some(_), None) => Side::Left,
                    (_, None, Some(_)) => Side::Right,
                    _ if left => Side::Left,
                    _ => Side::Right,
                };
                if sa.hunk != s.hunk {
                    return self.refuse("Can't comment on these lines.", "GitHub takes a comment on lines of one hunk: choose lines between two @@ headers.");
                }
                match target(file, &sa, side_a) {
                    Ok(t) => Some((t, a)),
                    Err(why) => return self.refuse("Can't comment here.", why),
                }
            }
            None => None,
        };
        match target(file, &s, self.cursor_side(&s, mode)) {
            Ok(t) => {
                // The last line of the range is where the comment goes.
                let (first, t) = match start {
                    Some((a, ka)) if ka > k => (Some(t), a),
                    Some((a, _)) => (Some(a), t),
                    None => (None, t),
                };
                // The cursor on the very line the comment is for.
                self.cursor = Some((t.hunk, t.index));
                self.left = t.side == Side::Left;
                self.anchor = first.as_ref().map(|f| (f.hunk, f.index, f.side == Side::Left));
                let start = first.map(|f| (f.side, f.line));
                self.composing = Some(Draft::Line { number: n, path, side: t.side, line: t.line, start });
                self.typing = true;
                self.failed = None;
                Reply::Handled
            }
            Err(why) => self.refuse("Can't comment here.", why),
        }
    }

    /// The thread under the cursor's line (the first, when several).
    fn thread_at_cursor<'a>(&self, d: Option<&'a PullRequestDetail>, ctx: &Ctx) -> Option<&'a ReviewThread> {
        let (c, _, _) = self.laid(d, ctx)?;
        let k = self.cursor_stop(&c.layout)?;
        let d = d?;
        c.inserts.iter().find_map(|i| match i.item {
            Item::Thread { index, stop: Some(s), .. } if s == k => d.threads.get(index),
            _ => None,
        })
    }

    /// Open resolved thread `id`, or fold it again.
    fn toggle_thread(&mut self, id: String) {
        if !self.open_threads.remove(&id) {
            self.open_threads.insert(id);
        }
    }

    /// Every resolved thread of the file shown opened, or, when all are
    /// open, folded again.
    fn toggle_file_threads(&mut self, d: Option<&PullRequestDetail>) {
        let Some(path) = self.current.clone() else {
            return;
        };
        let ids: Vec<String> = d.map(|d| d.threads.iter().filter(|t| t.resolved && t.path == path).map(|t| t.id.clone()).collect()).unwrap_or_default();
        let open = ids.iter().any(|id| !self.open_threads.contains(id));
        for id in ids {
            if open {
                self.open_threads.insert(id);
            } else {
                self.open_threads.remove(&id);
            }
        }
    }

    fn reply_to(&mut self, id: String, ctx: &Ctx) -> Reply {
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Can't reply.", why);
        }
        self.composing = Some(Draft::Reply { thread: id });
        self.typing = true;
        self.failed = None;
        Reply::Handled
    }

    /// Resolve thread `t`, or reopen it; once while that is on its way.
    fn resolve(&mut self, t: &ReviewThread, ctx: &Ctx) -> Reply {
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not changed.", why),
        };
        let (id, to, n) = (t.id.clone(), !t.resolved, self.number.unwrap_or_default());
        if !self.resolving.insert(id.clone()) {
            return Reply::Handled;
        }
        self.failed = None;
        ctx.run(Job::new(WRITE_LANE, "rv-resolve", move |_| Ok::<_, Error>((n, id.clone(), gh.resolve_thread(&id, to)))));
        Reply::Handled
    }

    /// ⌘↩ in a field: the comment to the pending review, or the reply.
    fn send(&mut self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(key) = self.composing.clone() else {
            return Reply::Handled;
        };
        let Some(body) = self.drafts.get(&key).map(|a| a.text.trim().to_string()).filter(|t| !t.is_empty()) else {
            return Reply::Handled;
        };
        if self.sending.contains(&key) {
            return Reply::Handled;
        }
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not sent.", format!("{why} The draft is kept.")),
        };
        let n = self.number.unwrap_or_default();
        let job = match &key {
            Draft::Line { path, side, line, start, .. } => {
                let Some(pr_id) = d.map(|d| d.summary.id.clone()) else {
                    return self.refuse("Not sent.", "The pull request is still loading. The draft is kept.");
                };
                let comment = LineComment { path: path.clone(), line: *line, side: *side, start: start.map(|(s, l)| (l, s)), body };
                let k = key.clone();
                Job::new(WRITE_LANE, "rv-comment", move |_| Ok::<_, Error>((n, k, gh.add_review_comment(&pr_id, &comment))))
            }
            Draft::Reply { thread } => {
                let (id, k) = (thread.clone(), key.clone());
                Job::new(WRITE_LANE, "rv-reply", move |_| Ok::<_, Error>((n, k, gh.reply(&id, &body))))
            }
        };
        self.sending.insert(key);
        self.failed = None;
        ctx.run(job);
        Reply::Handled
    }

    /// `v`: the file shown marked viewed or not, at once; marking it
    /// viewed goes on to the next file not viewed.
    fn toggle_viewed(&mut self, path: &str, advance: bool, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not marked.", why),
        };
        let Some(pr_id) = d.map(|d| d.summary.id.clone()) else {
            return self.refuse("Not marked.", "The pull request is still loading.");
        };
        let Some(i) = self.file_index(path) else {
            return Reply::Handled;
        };
        let Some(files) = self.files.as_mut() else {
            return Reply::Handled;
        };
        let before = files.files[i].viewed;
        let viewed = before != FileViewed::Viewed;
        files.files[i].viewed = if viewed { FileViewed::Viewed } else { FileViewed::Unviewed };
        self.viewed_seq += 1;
        let seq = self.viewed_seq;
        // The first mark of a file keeps what it was before any.
        let first = self.inflight.get(path).map_or(before, |&(_, b)| b);
        self.inflight.insert(path.to_string(), (seq, first));
        self.failed = None;
        let (n, p) = (self.number.unwrap_or_default(), path.to_string());
        ctx.run(Job::new(WRITE_LANE, "rv-viewed", move |_| Ok::<_, Error>((n, p.clone(), seq, gh.set_viewed(&pr_id, &p, viewed)))));
        if viewed && advance {
            self.next_unviewed(path);
        }
        Reply::Handled
    }

    /// The next file after `path` (in the tree's order, round to the
    /// first) not viewed; its directory unfolds.
    fn next_unviewed(&mut self, path: &str) {
        let Some(files) = &self.files else {
            return;
        };
        let order = self.order();
        let at = order.iter().position(|&i| files.files[i].path == path).unwrap_or(0);
        let next = (1..order.len()).map(|k| order[(at + k) % order.len()]).find(|&i| files.files[i].viewed != FileViewed::Viewed).map(|i| files.files[i].path.clone());
        if let Some(p) = next {
            self.show(&p);
        }
    }

    /// The bar's submit and discard: refused with why, or asked first.
    fn ask(&mut self, what: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number) else {
            return Reply::Handled;
        };
        if self.busy.contains_key(&d.summary.number) {
            return Reply::Handled;
        }
        if let Err(why) = self.writer(ctx) {
            return self.refuse("Not submitted.", why);
        }
        let pr = &d.summary;
        let number = format!("#{}", pr.number);
        let pending = self.pending_review(Some(d)).cloned();
        let pin = |tag| Asked { tag, number: pr.number, head: d.head_sha.clone(), pending: pending.as_ref().map(|p| p.id.clone()) };
        if what == DISCARD {
            let Some(p) = &pending else {
                return self.refuse("Nothing to discard.", "There is no pending review on this pull request.");
            };
            let title = vec![Span::plain("Discard your pending review on "), Span::mono(&number), Span::plain("?")];
            let text = vec![Span::plain(&format!("{}. They are deleted from GitHub; this cannot be undone.", p.summary().replace("No comments yet", "It has no comments")))];
            self.asked = Some(pin("rv-discard"));
            return Reply::Confirm(Dialog::new("rv-discard", title, text, "Discard", Confirm::CmdBackspace));
        }
        if pr.viewer_is_author && what != SUBMIT_COMMENT {
            return self.refuse("Not on your own pull request.", own_reason(what));
        }
        if what == SUBMIT_APPROVE && pending.is_none() && approval_stands(d) {
            return self.refuse("Already approved.", "Your approval stands on this pull request.");
        }
        let (tag, label, shortcut, verb) = match what {
            SUBMIT_APPROVE => ("rv-approve", "Approve", Confirm::CmdEnter, "Approve "),
            SUBMIT_CHANGES => ("rv-changes", "Request changes", Confirm::ShiftCmdEnter, "Request changes on "),
            _ => ("rv-comment-review", "Comment", Confirm::AltEnter, "Submit your comments on "),
        };
        let title = vec![Span::plain(verb), Span::mono(&number), Span::plain("?")];
        let with = match &pending {
            Some(p) if p.comments > 0 => format!("Your pending review ({}) goes with it", p.summary()),
            _ => "No line comments go with it".into(),
        };
        let text = vec![Span::plain(&format!("“{}”. {with}; everyone on the pull request sees it.", pr.title))];
        self.asked = Some(pin(tag));
        Reply::Confirm(Dialog::new(tag, title, text, label, shortcut).with_field("Summary (optional)").primary())
    }

    /// A submit or discard dialog was confirmed: done for the pull
    /// request, head and pending review it was opened on, or refused with
    /// why when any of them changed under it (a push, a review read again).
    pub fn confirmed(&mut self, tag: &str, text: &str, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let Some(asked) = self.asked.take().filter(|a| a.tag == tag) else {
            return Reply::Handled;
        };
        let Some(d) = d.filter(|d| Some(d.summary.number) == self.number && d.summary.number == asked.number) else {
            return Reply::Handled;
        };
        let gh = match self.writer(ctx) {
            Ok(gh) => gh,
            Err(why) => return self.refuse("Not submitted.", why),
        };
        let n = d.summary.number;
        if self.busy.contains_key(&n) {
            return Reply::Handled;
        }
        let pending = self.pending_review(Some(d)).map(|p| p.id.clone());
        if tag == "rv-discard" {
            let Some(id) = pending.filter(|id| asked.pending.as_ref() == Some(id)) else {
                return self.refuse("Not discarded.", "Your pending review changed since you asked. Look at it again, then discard.");
            };
            self.busy.insert(n, (DISCARD, "Discarding…"));
            self.failed = None;
            ctx.run(Job::new(WRITE_LANE, "rv-discard", move |_| Ok::<_, Error>((n, gh.discard_review(&id)))));
            return Reply::Handled;
        }
        if d.head_sha != asked.head || pending != asked.pending {
            self.reload = true;
            let why = if d.head_sha != asked.head { format!("#{n} has new commits since you asked. Look them over, then submit again.") } else { "Your pending review changed since you asked. Look at it again, then submit.".to_string() };
            return self.refuse("Review not submitted.", why);
        }
        let event = match tag {
            "rv-approve" => ReviewEvent::Approve,
            "rv-changes" => ReviewEvent::RequestChanges,
            "rv-comment-review" => ReviewEvent::Comment,
            _ => return Reply::Ignored,
        };
        if d.summary.viewer_is_author && event != ReviewEvent::Comment {
            return Reply::Handled;
        }
        // On the head and the pending review the dialog was opened on, so
        // GitHub cannot put it on a commit pushed since or on another
        // pending review.
        let (pr_id, body, head, pending) = (d.summary.id.clone(), text.trim().to_string(), asked.head, asked.pending);
        let from = match event {
            ReviewEvent::Approve => SUBMIT_APPROVE,
            ReviewEvent::RequestChanges => SUBMIT_CHANGES,
            _ => SUBMIT_COMMENT,
        };
        self.busy.insert(n, (from, "Submitting…"));
        self.submitting.insert(n, Submitted { event, body: body.clone(), pending: pending.clone() });
        self.failed = None;
        ctx.run(Job::new(WRITE_LANE, "rv-submit", move |_| {
            let shown = ReviewTarget { head: Some(head.as_str()).filter(|h| !h.is_empty()), pending: pending.as_deref() };
            Ok::<_, Error>((n, gh.submit_review_as_shown(&pr_id, &shown, event, Some(&body))))
        }));
        Reply::Handled
    }

    /// `d` if it is this review's pull request's: a comment, a viewed mark
    /// or a resolve never goes to another one's.
    fn own<'a>(&self, d: Option<&'a PullRequestDetail>) -> Option<&'a PullRequestDetail> {
        d.filter(|d| Some(d.summary.number) == self.number)
    }

    /// An answer for the review; `d` is the detail shown.
    pub fn done(&mut self, done: Done, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let reply = self.answer(done, ctx);
        self.settle(d, ctx);
        reply
    }

    fn answer(&mut self, done: Done, _ctx: &Ctx) -> Reply {
        match done.tag {
            "rv-files" => {
                match done.take::<(u32, Option<String>, PrFiles)>() {
                    Ok((n, head, files)) if Some(n) == self.number && (head.is_none() || self.head.is_none() || head == self.head) => {
                        // Marks on their way stay as asked.
                        let mut files = files;
                        for f in &mut files.files {
                            if self.inflight.contains_key(&f.path)
                                && let Some(old) = self.files.as_ref().and_then(|o| o.files.iter().find(|o| o.path == f.path))
                            {
                                f.viewed = old.viewed;
                            }
                        }
                        self.files = Some(files);
                        self.files_error = None;
                        self.files_unsaved = true;
                        self.read_at = Some(SystemTime::now());
                        if self.current.as_ref().is_none_or(|p| self.file_index(p).is_none()) {
                            self.current = None;
                            self.show_first();
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.files_error = Some(e),
                }
            }
            "rv-diff" => {
                match done.take::<(u32, Option<String>, Arc<Diff>)>() {
                    Ok((n, head, diff)) if Some(n) == self.number && (head.is_none() || self.head.is_none() || head == self.head) => {
                        if let Some(h) = &head {
                            self.hold(n, h, &diff);
                        }
                        self.set_diff(diff);
                    }
                    Ok(_) => {}
                    Err(e) => self.diff_error = Some(e),
                }
            }
            // Offline, from disk: only while nothing else shows.
            "rv-diff-kept" => {
                if let Ok((n, Some(head), Some(diff))) = done.take::<(u32, Option<String>, Option<Arc<Diff>>)>()
                    && Some(n) == self.number
                    && self.head.as_ref() == Some(&head)
                    && self.diff.is_none()
                {
                    self.hold(n, &head, &diff);
                    self.set_diff(diff);
                }
            }
            "rv-files-kept" => {
                if let Ok((n, Some(c))) = done.take::<(u32, Option<Cached<PrFiles>>)>()
                    && Some(n) == self.number
                    && self.files.is_none()
                {
                    self.files = Some(c.value);
                    if self.current.is_none() {
                        self.show_first();
                    }
                }
            }
            "rv-save" => {}
            "rv-viewed" => {
                let Ok((n, path, seq, r)) = done.take::<(u32, String, u64, Result<(), Error>)>() else {
                    return Reply::Handled;
                };
                // Only the last mark of a file counts.
                let last = self.inflight.get(&path).is_some_and(|&(s, _)| s == seq);
                if Some(n) != self.number || !last {
                    return Reply::Handled;
                }
                let (_, before) = self.inflight.remove(&path).unwrap_or((seq, FileViewed::Unviewed));
                // GitHub took it: kept on disk as it shows.
                self.files_unsaved |= r.is_ok();
                if let Err(e) = r {
                    if let Some(f) = self.files.as_mut().and_then(|fs| fs.files.iter_mut().find(|f| f.path == path)) {
                        f.viewed = before;
                    }
                    let name = split_path(&path).1.to_string();
                    self.failed = Some(("Viewed mark not saved.".into(), format!("{name}: {e}")));
                }
            }
            "rv-comment" => {
                let Ok((n, key, r)) = done.take::<(u32, Draft, Result<PendingReview, Error>)>() else {
                    // Not run: which one is not said; none is on its way now.
                    self.sending.clear();
                    return Reply::Handled;
                };
                self.sending.remove(&key);
                match r {
                    Ok(p) => {
                        self.sent(&key);
                        if Some(n) == self.number {
                            self.pending = Some(Some(p));
                            self.reload = true;
                        }
                    }
                    Err(e) if Some(n) == self.number => self.failed = Some(("Comment not added.".into(), format!("{e}. The draft is kept."))),
                    Err(_) => {}
                }
            }
            "rv-reply" => {
                let Ok((n, key, r)) = done.take::<(u32, Draft, Result<(), Error>)>() else {
                    self.sending.clear();
                    return Reply::Handled;
                };
                self.sending.remove(&key);
                match r {
                    Ok(()) => {
                        self.sent(&key);
                        self.reload = Some(n) == self.number;
                    }
                    Err(e) if Some(n) == self.number => self.failed = Some(("Reply not sent.".into(), format!("{e}. The draft is kept."))),
                    Err(_) => {}
                }
            }
            "rv-resolve" => {
                let Ok((n, id, r)) = done.take::<(u32, String, Result<(), Error>)>() else {
                    self.resolving.clear();
                    return Reply::Handled;
                };
                self.resolving.remove(&id);
                match r {
                    _ if Some(n) != self.number => {}
                    Ok(()) => self.reload = true,
                    Err(e) => self.failed = Some(("Not changed.".into(), e.to_string())),
                }
            }
            "rv-submit" | "rv-discard" => {
                let tag = done.tag;
                let Ok((n, r)) = done.take::<(u32, Result<(), Error>)>() else {
                    self.busy.clear();
                    self.submitting.clear();
                    return Reply::Handled;
                };
                self.busy.remove(&n);
                let asked = if tag == "rv-submit" { self.submitting.remove(&n) } else { None };
                match r {
                    Ok(()) => {
                        if Some(n) == self.number {
                            self.pending = Some(None);
                            self.reload = true;
                        }
                        if let Some(s) = asked {
                            self.submitted.push((n, s));
                        }
                    }
                    Err(e) if Some(n) == self.number => {
                        let what = if tag == "rv-discard" { "Not discarded." } else { "Review not submitted." };
                        self.failed = Some((what.into(), e.to_string()));
                    }
                    Err(_) => {}
                }
            }
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    /// The draft `key` was sent: it goes, and its field closes if open.
    fn sent(&mut self, key: &Draft) {
        self.drafts.remove(key);
        if self.composing.as_ref() == Some(key) {
            self.composing = None;
            self.typing = false;
        }
    }

    // Keys ----------------------------------------------------------------------

    fn field_key(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if m.cmd && *key == Key::Enter && !m.shift && !m.alt && !m.ctrl {
            return self.send(d, ctx);
        }
        if *key == Key::Escape {
            // The draft stays for the next `c` on this line, or `r`.
            self.typing = false;
            self.composing = None;
            return Reply::Handled;
        }
        let Some(k) = self.composing.clone() else {
            return Reply::Handled;
        };
        let wrap = self.wrap.get();
        let d = self.drafts.entry(k).or_default();
        d.wrap = wrap;
        match d.key(key, m) {
            Edit::Paste => Reply::Paste,
            Edit::Ignored if m.cmd => Reply::Ignored,
            _ => Reply::Handled,
        }
    }

    fn filter_key(&mut self, key: &Key, m: Mods) -> Reply {
        let input = &mut self.filter;
        if m.cmd {
            match key {
                Key::Backspace => input.delete_to_start(),
                Key::Char(c) if c.eq_ignore_ascii_case("a") => input.select_all(),
                Key::Char(c) if c.eq_ignore_ascii_case("v") => return Reply::Paste,
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        match key {
            Key::Escape => {
                self.filtering = false;
                return Reply::Handled;
            }
            Key::Enter => {
                self.filtering = false;
                if !matches!(self.sel, Some(Sel::File(_))) || self.sel_entry(&self.entries()).is_none() {
                    self.sel = None;
                    self.step_file(1);
                }
                return Reply::Handled;
            }
            Key::Down => self.step_file(1),
            Key::Up => self.step_file(-1),
            Key::Left => input.left(),
            Key::Right => input.right(),
            Key::Home => input.home(),
            Key::End => input.end(),
            Key::Backspace if m.alt => input.delete_word(),
            Key::Backspace => input.backspace(),
            Key::Delete => input.delete(),
            Key::Char(c) if !m.ctrl => input.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub fn key(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let before = self.field_shape();
        let reply = self.key_in(key, m, d, ctx);
        self.settle(d, ctx);
        self.follow_field(before, d, ctx);
        reply
    }

    /// The field being written in and its lines, to see it open or grow.
    fn field_shape(&self) -> Option<(Draft, usize)> {
        let k = self.composing.clone().filter(|_| self.typing)?;
        let rows = self.drafts.get(&k).map_or(1, |d| self.wrapped_rows(d));
        Some((k, rows))
    }

    /// The field opened (`c`, Reply…) or grew since `before`: scrolled
    /// into view, so a field opened under a line near the bottom is not
    /// left out of sight.
    fn follow_field(&mut self, before: Option<(Draft, usize)>, d: Option<&PullRequestDetail>, ctx: &Ctx) {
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

    fn key_in(&mut self, key: &Key, m: Mods, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        if self.filtering {
            return self.filter_key(key, m);
        }
        if self.composing.is_some() && self.typing {
            return self.field_key(key, m, d, ctx);
        }
        let only = |cmd: bool, shift: bool, alt: bool| m == Mods { cmd, shift, alt, ctrl: false };
        if *key == Key::Enter {
            return if only(true, false, false) {
                self.ask(SUBMIT_APPROVE, d, ctx)
            } else if only(true, true, false) {
                self.ask(SUBMIT_CHANGES, d, ctx)
            } else if only(false, false, true) {
                self.ask(SUBMIT_COMMENT, d, ctx)
            } else {
                Reply::Ignored
            };
        }
        if m.cmd {
            return if *key == Key::Backspace && only(true, false, false) { self.ask(DISCARD, d, ctx) } else { Reply::Ignored };
        }
        if m.alt {
            return Reply::Ignored;
        }
        let room = || self.laid(d, ctx).map_or(400.0, |c| c.1);
        match key {
            Key::Down if m.shift => self.extend(1, d, ctx),
            Key::Up if m.shift => self.extend(-1, d, ctx),
            Key::Down => {
                self.anchor = None;
                self.step_line(1, d, ctx);
            }
            Key::Up => {
                self.anchor = None;
                self.step_line(-1, d, ctx);
            }
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("n") => self.step_line(1, d, ctx),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("p") => self.step_line(-1, d, ctx),
            Key::Char(_) if m.ctrl => return Reply::Ignored,
            Key::PageDown => {
                let r = room();
                self.scroll_by(r - 2.0 * STEP, d, ctx);
            }
            Key::PageUp => {
                let r = room();
                self.scroll_by(2.0 * STEP - r, d, ctx);
            }
            Key::Home => self.scroll_by(-1e9, d, ctx),
            Key::End => self.scroll_by(1e9, d, ctx),
            Key::Left | Key::Right => {
                self.left = *key == Key::Left;
                if let Some((c, _, Mode::Split)) = self.laid(d, ctx)
                    && let Some(k) = self.cursor_stop(&c.layout)
                {
                    let layout = Rc::clone(&c.layout);
                    self.set_cursor(&layout, k);
                }
            }
            Key::Char(c) => match c.as_str() {
                "j" => {
                    self.anchor = None;
                    self.step_line(1, d, ctx);
                }
                "k" => {
                    self.anchor = None;
                    self.step_line(-1, d, ctx);
                }
                "J" => self.extend(1, d, ctx),
                "K" => self.extend(-1, d, ctx),
                " " => {
                    let r = room() - 2.0 * STEP;
                    self.scroll_by(if m.shift { -r } else { r }, d, ctx);
                }
                "G" => self.scroll_by(1e9, d, ctx),
                "h" | "l" => return self.key_in(&if c == "h" { Key::Left } else { Key::Right }, Mods::default(), d, ctx),
                "n" => self.step_file(1),
                "p" => self.step_file(-1),
                "]" => self.step_change(1, d, ctx),
                "[" => self.step_change(-1, d, ctx),
                "d" => {
                    self.mode = if self.mode == Mode::Split { Mode::Unified } else { Mode::Split };
                }
                "t" => {
                    self.filtering = true;
                    self.failed = None;
                }
                "v" => {
                    if let Some(p) = self.current.clone() {
                        return self.toggle_viewed(&p, true, d, ctx);
                    }
                }
                "c" => return self.comment(d, ctx),
                "r" => {
                    if self.files.is_none() && self.files_error.is_some() || self.diff.is_none() && self.diff_error.is_some() {
                        self.retry(ctx);
                        return Reply::Handled;
                    }
                    return match self.thread_at_cursor(d, ctx).filter(|t| !t.resolved) {
                        Some(t) => {
                            let id = t.id.clone();
                            self.reply_to(id, ctx)
                        }
                        None => self.refuse("No thread here.", "Move to a line with a thread (j / k), or start one with c."),
                    };
                }
                // A resolved thread on the cursor's line opens or folds;
                // elsewhere every resolved thread of the file does.
                "z" => {
                    match self.thread_at_cursor(d, ctx).filter(|t| t.resolved) {
                        Some(t) => self.toggle_thread(t.id.clone()),
                        None => self.toggle_file_threads(d),
                    }
                    return Reply::Handled;
                }
                "x" => {
                    return match self.thread_at_cursor(d, ctx) {
                        Some(t) => self.resolve(t, ctx),
                        None => self.refuse("No thread here.", "Move to a line with a thread (j / k)."),
                    };
                }
                "o" => {
                    return match (d.map(|d| d.summary.url.clone()), self.current.clone()) {
                        (Some(url), Some(p)) => Reply::Command(Command::OpenUrl(file_url(&url, &p))),
                        _ => Reply::Handled,
                    };
                }
                _ => return Reply::Ignored,
            },
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    /// ↩: fold or unfold the directory selected; elsewhere nothing (a
    /// plain Return never submits).
    pub fn enter(&mut self) -> Reply {
        if let Some(Sel::Dir(dir)) = self.sel.clone() {
            self.toggle_dir(&dir);
        }
        Reply::Handled
    }

    fn retry(&mut self, ctx: &Ctx) {
        self.files_error = None;
        self.diff_error = None;
        self.failed = None;
        if self.files.is_none() || self.read_at.is_none() {
            self.load_files(ctx);
        }
        if self.diff.is_none() {
            self.load_diff(false, ctx);
        }
    }

    /// A click on link or fold `index` of a thread's card in view: a fold
    /// folds or unfolds, a hidden comment shows or hides, a link opens as
    /// the panel opens links.
    pub fn link(&mut self, index: u32, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let Some(act) = self.build(d, ctx).links.get(index as usize).cloned() else {
            return Reply::Handled;
        };
        let reply = match act {
            CardAct::Fold(id, n, open) => {
                self.folds.insert((id, n), !open);
                Reply::Handled
            }
            CardAct::Unhide(id, open) => {
                if open {
                    self.unhidden.remove(&id);
                } else {
                    self.unhidden.insert(id);
                }
                Reply::Handled
            }
            CardAct::Link(t) => match d.and_then(|d| super::pull::resolve_link(&t, &d.summary.url, &d.summary.base)) {
                Some(url) => Reply::Command(Command::OpenUrl(url)),
                None => Reply::Handled,
            },
        };
        self.settle(d, ctx);
        reply
    }

    pub fn action(&mut self, index: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        let d = self.own(d);
        let before = self.field_shape();
        let reply = self.action_in(index, d, ctx);
        self.settle(d, ctx);
        self.follow_field(before, d, ctx);
        reply
    }

    fn action_in(&mut self, index: u8, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Reply {
        match index {
            CLOSE => Reply::Command(Command::Back),
            UNIFIED | SPLIT => {
                self.mode = if index == SPLIT { Mode::Split } else { Mode::Unified };
                Reply::Handled
            }
            FILTER => {
                self.filtering = true;
                Reply::Handled
            }
            COMMENT => self.comment(d, ctx),
            VIEWED => match self.current.clone() {
                Some(p) => self.toggle_viewed(&p, true, d, ctx),
                None => Reply::Handled,
            },
            NEXT => {
                self.step_file(1);
                Reply::Handled
            }
            SUBMIT_COMMENT | SUBMIT_CHANGES | SUBMIT_APPROVE | DISCARD => self.ask(index, d, ctx),
            OPEN_FILE => match (d.map(|d| d.summary.url.clone()), self.current.clone()) {
                (Some(url), Some(p)) => Reply::Command(Command::OpenUrl(file_url(&url, &p))),
                _ => Reply::Handled,
            },
            SEND => self.send(d, ctx),
            FIELD => {
                self.typing = self.composing.is_some();
                Reply::Handled
            }
            RETRY | screen::BANNER => {
                self.retry(ctx);
                ctx.github.refresh();
                Reply::Handled
            }
            i if (THREAD..THREAD + 2 * THREADS as u8).contains(&i) => {
                let slot = ((i - THREAD) / 2) as usize;
                let built = self.build(d, ctx);
                let Some(id) = built.threads.get(slot).cloned() else {
                    return Reply::Handled;
                };
                let resolved = d.and_then(|d| d.threads.iter().find(|t| t.id == id)).is_some_and(|t| t.resolved);
                if (i - THREAD).is_multiple_of(2) && resolved {
                    self.toggle_thread(id);
                    Reply::Handled
                } else if (i - THREAD).is_multiple_of(2) {
                    self.reply_to(id, ctx)
                } else {
                    match d.and_then(|d| d.threads.iter().find(|t| t.id == id)) {
                        Some(t) => self.resolve(t, ctx),
                        None => Reply::Handled,
                    }
                }
            }
            i if (TREE..TREE + TREE_SLOTS as u8).contains(&i) || (TREE_BOX..TREE_BOX + TREE_SLOTS as u8).contains(&i) => {
                let boxed = i >= TREE_BOX;
                let slot = (i - if boxed { TREE_BOX } else { TREE }) as usize;
                let built = self.build(d, ctx);
                let entries = self.entries();
                let Some(e) = built.tree.get(slot).and_then(|&k| entries.get(k)).cloned() else {
                    return Reply::Handled;
                };
                match e {
                    Entry::Dir { dir, .. } => {
                        self.sel = Some(Sel::Dir(dir.clone()));
                        self.toggle_dir(&dir);
                        Reply::Handled
                    }
                    Entry::File { index, .. } => {
                        let p = self.files.as_ref().map(|f| f.files[index].path.clone()).unwrap_or_default();
                        if boxed {
                            // A click on the box marks the file, and stays.
                            self.toggle_viewed(&p, false, d, ctx)
                        } else {
                            self.show(&p);
                            Reply::Handled
                        }
                    }
                }
            }
            i if (LINE..LINE + LINE_SLOTS as u8).contains(&i) => {
                let built = self.build(d, ctx);
                // The line clicked gets the cursor; in split mode on the side
                // it had (a click does not say which half; ← → change it).
                if let (Some(&k), Some((c, _, _))) = (built.lines.get((i - LINE) as usize), self.laid(d, ctx)) {
                    let layout = Rc::clone(&c.layout);
                    // ⇧-click: a range from where the cursor was.
                    if !ctx.shift {
                        self.anchor = None;
                    } else if self.anchor.is_none() {
                        self.anchor = self.cursor.map(|(h, l)| (h, l, self.left));
                    }
                    self.set_cursor(&layout, k);
                }
                Reply::Handled
            }
            _ => Reply::Ignored,
        }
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

    pub fn insert(&mut self, text: &str) {
        if self.filtering {
            self.filter.preedit.clear();
            self.filter.insert(crate::tabs::first_line(text));
        } else if self.typing
            && let Some(k) = self.composing.clone()
        {
            let a = self.drafts.entry(k).or_default();
            a.preedit.clear();
            a.insert(text);
        }
    }

    pub fn preedit(&mut self, text: String) {
        if self.filtering {
            self.filter.preedit = text;
        } else if self.typing
            && let Some(k) = self.composing.clone()
        {
            self.drafts.entry(k).or_default().preedit = text;
        }
    }

    pub fn end_composition(&mut self) -> bool {
        let mut had = !self.filter.preedit.is_empty();
        self.filter.preedit.clear();
        if let Some(a) = self.composing.as_ref().and_then(|k| self.drafts.get_mut(k)) {
            had |= !a.preedit.is_empty();
            a.preedit.clear();
        }
        had
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
        self.filtering = false;
        self.end_composition();
    }

    // The view ------------------------------------------------------------------

    fn has_bar(&self, d: Option<&PullRequestDetail>, _ctx: &Ctx) -> bool {
        d.is_some_and(|d| self.pending_review(Some(d)).is_some() || matches!(d.summary.state, PrState::Open | PrState::Draft))
    }

    fn banner(&self, _d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<BannerView> {
        if let Some((strong, why)) = &self.failed {
            return Some(BannerView { strong: strong.clone(), text: why.clone(), action: None });
        }
        if let Access::Offline(_) = ctx.github.access {
            let age = self.read_at.map(|t| super::shared::ago(super::shared::age(t, ctx.now))).unwrap_or_else(|| "earlier".into());
            let age = if age == "just now" { "a moment ago".to_string() } else { age };
            return Some(BannerView {
                strong: "Offline.".into(),
                text: format!("Showing the review as read {age}. Comments, viewed marks and reviews wait until you're back online."),
                // `r` replies to a thread here: Retry is a click.
                action: Some(button("Retry", None, ButtonKind::Default)),
            });
        }
        match (&self.files_error, &self.diff_error) {
            (Some(e), _) if self.files.is_some() => Some(BannerView { strong: "Files not updated.".into(), text: e.to_string(), action: None }),
            (_, Some(e)) if self.diff.is_some() => Some(BannerView { strong: "Diff not updated.".into(), text: e.to_string(), action: None }),
            _ => None,
        }
    }

    fn has_banner(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> bool {
        self.banner(d, ctx).is_some()
    }

    fn bar(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Option<BarView> {
        let d = d.filter(|_| self.has_bar(d, ctx))?;
        let pending = self.pending_review(Some(d));
        let off = self.writer(ctx).is_err();
        let own = d.summary.viewer_is_author;
        let text = match pending {
            Some(p) => format!("{} · only you can see it until you submit", p.summary()),
            None if approval_stands(d) => "You approved this pull request · c comments on a line".into(),
            None => "No pending review · c comments on a line; a review can also go without line comments".into(),
        };
        // An approval that stands is not given twice (a pending review, or
        // being asked again, opens it).
        let approved = pending.is_none() && approval_stands(d);
        let busy = self.number.and_then(|n| self.busy.get(&n).copied());
        // "Submitting…" on the button that was used, not always Approve.
        let said = |action: u8, label: &'static str| busy.filter(|b| b.0 == action).map_or(label, |b| b.1);
        let b = |label: &'static str, keys: &str, kind: ButtonKind, action: u8, disabled: bool| ActionView {
            button: ButtonView { disabled: disabled || off || busy.is_some(), ..button(said(action, label), Some(keys), kind) },
            action,
        };
        let mut buttons = Vec::new();
        if pending.is_some() {
            buttons.push(ActionView { button: ButtonView { disabled: off || busy.is_some(), ..button(said(DISCARD, "Discard…"), None, ButtonKind::Ghost) }, action: DISCARD });
        }
        buttons.push(b("Comment", "⌥↩", ButtonKind::Default, SUBMIT_COMMENT, false));
        buttons.push(ActionView { button: ButtonView { icon: Some(Icon::Pencil), ..b("Request changes", "⇧⌘↩", ButtonKind::Default, SUBMIT_CHANGES, own).button }, action: SUBMIT_CHANGES });
        buttons.push(ActionView { button: ButtonView { icon: Some(Icon::Check), ..b(if approved { "Approved" } else { "Approve" }, "⌘↩", if approved { ButtonKind::Default } else { ButtonKind::Primary }, SUBMIT_APPROVE, own || approved).button }, action: SUBMIT_APPROVE });
        Some(BarView { pending: pending.is_some(), text, buttons })
    }

    fn totals(&self) -> Option<Totals> {
        let f = self.files.as_ref()?;
        Some(Totals { files: f.count(), viewed: f.viewed(), added: f.additions(), removed: f.deletions() })
    }

    /// How far the tree is scrolled: where the wheel left it while the
    /// selection stays, else only as far as keeps the selection in view.
    fn tree_start(&self, room: f32) -> f32 {
        let (kept, from) = match &self.tree_top {
            Some((sel, top)) => (*sel == self.sel, *top),
            None => (false, 0.0),
        };
        if kept {
            return from;
        }
        // The selection moved: no further than brings it into view.
        match self.sel_entry(&self.entries()) {
            Some(k) => from.min(k as f32 * TREE_PITCH).max((k + 1) as f32 * TREE_PITCH - room),
            None => from,
        }
    }

    /// The tree's rows in view: where the wheel left them, or scrolled
    /// only as far as keeps the selection in view.
    fn tree_view(&self, g: &Geometry, reading: bool) -> (TreeView, Vec<usize>) {
        let entries = self.entries();
        let room = g.tree_rows.h;
        let total = entries.len() as f32 * TREE_PITCH;
        let top = self.tree_start(room);
        let (mut v, slots) = self.tree_rows(&entries, room, top.clamp(0.0, (total - room).max(0.0)));
        if v.loading && !reading {
            v.loading = false;
            v.note = Some("The files were not read: GitHub can't be reached.".into());
        }
        (v, slots)
    }

    fn tree_rows(&self, entries: &[Entry], room: f32, tree_top: f32) -> (TreeView, Vec<usize>) {
        let files = self.files.as_ref();
        let sel = self.sel_entry(entries);
        let first = (tree_top / TREE_PITCH).floor() as usize;
        let mut rows = Vec::new();
        let mut slots = Vec::new();
        for (k, e) in entries.iter().enumerate().skip(first) {
            let y = k as f32 * TREE_PITCH - tree_top;
            if y + TREE_PITCH > room + 0.5 {
                break;
            }
            let slot = slots.len();
            let hit = (slot < TREE_SLOTS).then_some(TREE + slot as u8);
            slots.push(k);
            let kind = match e {
                Entry::Dir { name, indent, folded, files: n, viewed, .. } => {
                    TreeKind::Dir { name: name.clone(), indent: *indent, folded: *folded, count: folded.then(|| format!("{n} · {viewed} viewed")) }
                }
                Entry::File { index, indent } => {
                    let Some(f) = files.map(|fs| &fs.files[*index]) else {
                        continue;
                    };
                    TreeKind::File {
                        status: status_of(f),
                        name: split_path(&f.path).1.to_string(),
                        indent: *indent,
                        added: f.additions,
                        removed: f.deletions,
                        viewed: f.viewed == FileViewed::Viewed,
                    }
                }
            };
            let box_hit = matches!(e, Entry::File { .. }).then_some(TREE_BOX + slot as u8).filter(|_| slot < TREE_SLOTS);
            rows.push((y, TreeRow { kind, selected: sel == Some(k), hit, box_hit }));
        }
        let note = (self.files.is_some() && entries.is_empty()).then(|| {
            if self.filter.text.trim().is_empty() { "No files changed.".to_string() } else { format!("No file matches “{}”.", self.filter.text.trim()) }
        });
        let view = TreeView {
            totals: self.totals(),
            filter: self.filter.view(self.filtering, "Filter files"),
            filter_hit: FILTER,
            rows,
            loading: self.files.is_none() && self.files_error.is_none(),
            note: note.or_else(|| self.files_error.as_ref().filter(|_| self.files.is_none()).map(|e| format!("Files not read: {e}"))),
        };
        (view, slots)
    }

    fn file_head(&self) -> FileHead {
        let path = self.current.clone().unwrap_or_default();
        let (dir, name) = split_path(&path);
        let f = self.file_index(&path).and_then(|i| self.files.as_ref().map(|fs| &fs.files[i]));
        let is_viewed = f.is_some_and(|f| f.viewed == FileViewed::Viewed);
        FileHead {
            status: f.map(status_of),
            dir: dir.to_string(),
            name: name.to_string(),
            added: f.map_or(0, |f| f.additions),
            removed: f.map_or(0, |f| f.deletions),
            comment: ActionView { button: ButtonView { icon: Some(Icon::Comment), ..button("Comment", Some("c"), ButtonKind::Ghost) }, action: COMMENT },
            viewed: ActionView { button: button("Viewed", Some("v"), ButtonKind::Default), action: VIEWED },
            is_viewed,
        }
    }

    /// The row after the last of a file: the next file, or the end.
    fn next_row(&self) -> Row {
        let entries = self.entries();
        let stops = Self::stops(&entries);
        let at = self.sel_entry(&entries);
        let files = self.files.as_ref();
        let next = stops.iter().copied().find(|&s| at.is_none_or(|a| s > a)).and_then(|k| match &entries[k] {
            Entry::File { index, .. } => files.map(|f| &f.files[*index]),
            _ => None,
        });
        match next {
            Some(f) => Row::Next { status: status_of(f), path: f.path.clone(), added: f.additions, removed: f.deletions, hit: NEXT },
            None => Row::End("The last file. Submit the review from the bar below.".into()),
        }
    }

    /// The diff in view, with what its slots of clicks stand for: the
    /// lines, the threads, and the links and folds of their cards.
    fn diff_part(&self, d: Option<&PullRequestDetail>, g: &Geometry, mode: Mode, ctx: &Ctx) -> (DiffPart, Vec<usize>, Vec<String>, Vec<CardAct>) {
        let none = (Vec::new(), Vec::new(), Vec::new());
        let Some(path) = self.current.clone() else {
            let part = match (&self.files, &self.files_error) {
                (None, Some(e)) => DiffPart::Notice(error_notice("Could not read the files", e)),
                (Some(f), _) if f.files.is_empty() => DiffPart::Notice(NoticeView { icon: Icon::Commit, tone: Tone::Text2, title: "No files changed".into(), ..NoticeView::default() }),
                (Some(_), _) => DiffPart::Notice(NoticeView {
                    icon: Icon::Commit,
                    tone: Tone::Text2,
                    title: "Pick a file".into(),
                    text: vec![Span::plain("n and p go from file to file; ↩ unfolds a folded directory.")],
                    ..NoticeView::default()
                }),
                _ => DiffPart::Loading("Reading the changed files…".into()),
            };
            return (part, none.0, none.1, none.2);
        };
        let Some(diff) = &self.diff else {
            let part = match &self.diff_error {
                Some(e) => DiffPart::Notice(error_notice("Could not read the diff", e)),
                // Nothing read and nothing on its way: GitHub is out of reach.
                None if ctx.github.handle().is_none() => DiffPart::Notice(NoticeView {
                    icon: Icon::Offline,
                    tone: Tone::Amber,
                    title: "The diff was not read".into(),
                    text: vec![Span::plain("GitHub can't be reached. It is read when you're back online.")],
                    ..NoticeView::default()
                }),
                None => DiffPart::Loading(format!("Reading the changes to {}…", split_path(&path).1)),
            };
            return (part, none.0, none.1, none.2);
        };
        let mut area = DiffArea { file: self.file_head(), split: mode == Mode::Split, rows: Vec::new() };
        let open = Some(ActionView { button: button("Open on GitHub", Some("o"), ButtonKind::Default), action: OPEN_FILE });
        let Some(file) = self.file_diff() else {
            let text = if diff.truncated {
                "This file is past where NyX stopped reading the diff (20,000 lines or 8 MB)."
            } else {
                "GitHub sent no diff for this file (it may be too large to show)."
            };
            area.rows.push((0.0, Row::Note { text: text.into(), button: open }));
            area.rows.push((split::NOTE_H, self.next_row()));
            return (DiffPart::Diff(area), none.0, none.1, none.2);
        };
        let layout = self.layout(file, mode, g.diff_rows.w, ctx.mono);
        let c = self.content(file, layout, d, mode == Mode::Split, g.diff_rows.w, ctx);
        let room = g.diff_rows.h;
        let top = self.top.clamp(0.0, (c.total - room).max(0.0));
        // Anything of a row in view is drawn: the part of a tall card, or
        // of the field under the line, that is out of view is cut off.
        let in_view = |y: f32, h: f32| y + h > top + 0.5 && y < top + room - 0.5;
        let cursor = self.cursor_stop(&c.layout);
        // The lines of a range being chosen, both ends included.
        let range = self.anchor.and_then(|(h, l, _)| c.layout.stop_of(h, l)).zip(cursor).map(|(a, b)| (a.min(b), a.max(b)));
        let mut lines = Vec::new();
        let mut threads = Vec::new();
        let links: RefCell<Vec<CardAct>> = RefCell::new(Vec::new());
        let mut rows: Vec<(f32, Row)> = Vec::new();
        // What goes above the first row.
        let mut y = 0.0;
        let put_insert = |rows: &mut Vec<(f32, Row)>, threads: &mut Vec<String>, ins: &Insert, y: f32| {
            if !in_view(y, ins.height) {
                return;
            }
            let row = match &ins.item {
                Item::Label(t) => Row::Label(t.clone()),
                Item::Thread { index, column, stop } => {
                    let Some(d) = d else {
                        return;
                    };
                    let t = &d.threads[*index];
                    let width = if *column == Column::Full { g.diff_rows.w - 24.0 - 2.0 * CARD_PAD } else { g.diff_rows.w / 2.0 - 18.0 - 2.0 * CARD_PAD };
                    let mut card = self.card(t, d, width, stop.is_none(), Some(&mut *links.borrow_mut()), ctx);
                    card.column = *column;
                    card.selected = stop.is_some() && *stop == cursor;
                    let slot = threads.len();
                    threads.push(t.id.clone());
                    for (_, part) in &mut card.parts {
                        if let CardLine::Actions { reply, resolve, fold } = part {
                            let ok = slot < THREADS;
                            *reply = reply.and(ok.then_some(THREAD + 2 * slot as u8));
                            // A resolved thread has no Reply…: its slot is Show / Hide.
                            if let Some(f) = fold.as_mut() {
                                f.action = if ok { THREAD + 2 * slot as u8 } else { u8::MAX - 1 };
                            }
                            if let Some(r) = resolve.as_mut() {
                                r.action = if ok { THREAD + 2 * slot as u8 + 1 } else { u8::MAX - 1 };
                            }
                        }
                    }
                    Row::Thread(card)
                }
                Item::Composer(column) => {
                    let Some(key) = self.composing.clone() else {
                        return;
                    };
                    let rows_n = self.rows_of(&key);
                    let title = match &key {
                        Draft::Line { side, line, start: None, .. } => format!("Comment on line {line} · {}", if *side == Side::Left { "old side" } else { "new side" }),
                        Draft::Line { side, line, start: Some((from_side, from)), .. } => {
                            let where_ = |s: &Side| if *s == Side::Left { "old" } else { "new" };
                            if from_side == side {
                                format!("Comment on lines {from}–{line} · {} side", where_(side))
                            } else {
                                format!("Comment on lines {} {from} – {} {line}", where_(from_side), where_(side))
                            }
                        }
                        Draft::Reply { .. } => "Reply".into(),
                    };
                    Row::Composer(Composer {
                        column: *column,
                        height: ins.height,
                        title,
                        field: self.field(&key, rows_n, "Leave a comment", "Add review comment"),
                    })
                }
            };
            rows.push((y - top, row));
        };
        for ins in c.inserts.iter().filter(|i| i.after.is_none()) {
            put_insert(&mut rows, &mut threads, ins, y);
            y += ins.height;
        }
        // The rows in view, and what goes under them.
        let n = c.layout.rows.len();
        let first = (0..n).collect::<Vec<_>>().partition_point(|&i| c.y_row(i) + c.layout.rows[i].height() <= top + 0.5);
        let first = first.saturating_sub(1);
        let mut i = first;
        let after: Vec<&Insert> = c.inserts.iter().filter(|i| i.after.is_some()).collect();
        let mut next = after.partition_point(|ins| ins.after.unwrap_or(0) < first);
        while i < n {
            let ry = c.y_row(i);
            if ry > top + room {
                break;
            }
            let part = &c.layout.rows[i];
            let h = part.height();
            if in_view(ry, h) {
                let stop = match part {
                    Part::Line { .. } | Part::Pair { .. } => c.layout.stop_at_or_after(i).filter(|&k| c.layout.stops[k].row <= i),
                    _ => None,
                };
                let hit = stop.and_then(|k| {
                    if lines.last() == Some(&k) {
                        return Some(LINE + (lines.len() - 1) as u8);
                    }
                    (lines.len() < LINE_SLOTS).then(|| {
                        lines.push(k);
                        LINE + (lines.len() - 1) as u8
                    })
                });
                let on = stop.is_some() && (stop == cursor || stop.zip(range).is_some_and(|(k, (a, b))| (a..=b).contains(&k)));
                if let Some(row) = self.row(file, part, mode, on, hit) {
                    rows.push((ry - top, row));
                }
            }
            // Inserts after this row.
            let mut iy = ry + h;
            while next < after.len() && after[next].after == Some(i) {
                put_insert(&mut rows, &mut threads, after[next], iy);
                iy += after[next].height;
                next += 1;
            }
            i += 1;
        }
        let ny = c.next_y();
        if in_view(ny, NEXT_H) {
            rows.push((ny - top, self.next_row()));
        }
        area.rows = rows;
        (DiffPart::Diff(area), lines, threads, links.into_inner())
    }

    /// Row `part` of the file as drawn.
    fn row(&self, file: &FileDiff, part: &Part, mode: Mode, cursor: bool, hit: Option<u8>) -> Option<Row> {
        let line = |h: usize, l: usize| file.hunks.get(h).and_then(|hk| hk.lines.get(l));
        Some(match part {
            Part::Note(n) => {
                let button = (*n == crate::ui::git::diff::Note::Cut)
                    .then(|| ActionView { button: button("Open on GitHub", Some("o"), ButtonKind::Default), action: OPEN_FILE });
                let text = if *n == crate::ui::git::diff::Note::Cut { "The diff of this file is cut here: it is longer than NyX reads.".to_string() } else { n.text() };
                Row::Note { text, button }
            }
            Part::Hunk(h) => Row::Hunk(file.hunks.get(*h)?.header.clone()),
            Part::Line { hunk, piece: p } => {
                let l = line(*hunk, p.line)?;
                let (text, marks) = piece(&l.text, p.range.clone(), p.col, &l.changes);
                let (old, new) = if p.first { (l.old_line, l.new_line) } else { (None, None) };
                Row::Line { kind: kind(l.kind), old, new, first: p.first, text, marks, cursor, hit }
            }
            Part::Pair { hunk, left, right } => {
                let half = |p: &Option<split::Piece>, left: bool| {
                    p.as_ref().and_then(|p| {
                        let l = line(*hunk, p.line)?;
                        let (text, marks) = piece(&l.text, p.range.clone(), p.col, &l.changes);
                        let number = if !p.first {
                            None
                        } else if left {
                            l.old_line
                        } else {
                            l.new_line
                        };
                        Some(Half { kind: kind(l.kind), number, first: p.first, text, marks })
                    })
                };
                let cur = cursor.then(|| {
                    let s = Stop { hunk: *hunk, left: left.as_ref().map(|p| p.line), right: right.as_ref().map(|p| p.line), row: 0, end: 0 };
                    match self.cursor_side(&s, mode) {
                        Side::Left => Column::Left,
                        Side::Right => Column::Right,
                    }
                });
                // A context line's cursor shows on the side a comment goes.
                Row::Pair { left: half(left, true), right: half(right, false), cursor: cur, hit }
            }
            Part::NoNewline { left, right } => Row::NoNewline { left: *left, right: *right, split: mode == Mode::Split },
        })
    }

    fn build(&self, d: Option<&PullRequestDetail>, ctx: &Ctx) -> Built {
        let banner = self.banner(d, ctx);
        let bar = self.bar(d, ctx);
        let (g, mode) = self.geo(ctx, banner.is_some(), bar.is_some());
        let (tree, tree_slots) = self.tree_view(&g, ctx.github.handle().is_some());
        let (diff, lines, threads, links) = self.diff_part(d, &g, mode, ctx);
        let pr = d.map(|d| &d.summary);
        let head = HeadView {
            close: ActionView { button: button("← Close review", Some("Esc"), ButtonKind::Ghost), action: CLOSE },
            number: self.number.map(|n| format!("#{n}")).unwrap_or_default(),
            title: pr.map(|p| p.title.clone()).unwrap_or_default(),
            split: mode == Mode::Split,
            split_off: self.mode == Mode::Split && mode == Mode::Unified,
            modes: (UNIFIED, SPLIT),
            totals: self.totals(),
        };
        let stale = matches!(ctx.github.access, Access::Offline(_));
        Built { view: ReviewView { head, banner, tree, diff, bar, stale }, tree: tree_slots, lines, threads, links }
    }

    pub fn view(&self, d: Option<&PullRequestDetail>, summary: Option<&PullRequest>, ctx: &Ctx) -> ScreenView {
        let d = self.own(d);
        if let Some(body) = super::pulls::access_notice(&ctx.github.access) {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let mut built = self.build(d, ctx);
        if built.view.head.title.is_empty()
            && let Some(s) = summary
        {
            built.view.head.title = s.title.clone();
        }
        ScreenView { body: Body::Review(Box::new(built.view)), footer: self.footer(), ..ScreenView::default() }
    }

    fn footer(&self) -> Vec<Hint> {
        if self.filtering {
            return vec![Hint::new(&["↑", "↓"], "move"), Hint::new(&["↩"], "to the file"), Hint::new(&["Esc"], "leave the field")];
        }
        if self.composing.is_some() && self.typing {
            return vec![Hint::new(&["⌘↩"], "add to review"), Hint::new(&["Esc"], "keep draft")];
        }
        vec![
            Hint::new(&["n", "p"], "next/prev file"),
            Hint::new(&["]", "["], "next/prev change"),
            Hint::new(&["v"], "viewed"),
            Hint::new(&["c"], "comment on line"),
            Hint::new(&["d"], "unified/split"),
            Hint::new(&["t"], "filter files"),
            Hint::new(&["Esc"], "close review"),
        ]
    }
}

fn error_notice(title: &str, e: &Error) -> NoticeView {
    NoticeView {
        icon: Icon::Warning,
        tone: Tone::Danger,
        title: title.into(),
        text: vec![Span::plain(&e.to_string())],
        actions: vec![button("Retry", Some("r"), ButtonKind::Default)],
        note: Vec::new(),
    }
}

/// Why GitHub refuses `what` on the viewer's own pull request.
fn own_reason(what: u8) -> &'static str {
    if what == SUBMIT_APPROVE {
        "GitHub does not let the author of a pull request approve it. Comment instead (⌥↩)."
    } else {
        "GitHub does not let the author of a pull request request changes on it. Comment instead (⌥↩)."
    }
}

