//! The page of one pull request (↩ on a row of Pull requests): its title
//! and state, the tabs Conversation, Commits, Checks and Files, and the
//! merge box pinned at the bottom.
//!
//! The page is laid out here, row by row, so it scrolls by points and `j`
//! / `k` move between what can be acted on (a check, a review thread, a
//! commit, a file). Text is wrapped by an estimate of its width
//! (`markdown::wrap`).
//!
//! Merging is real and cannot be undone: it takes ⌘↩ or a click on the
//! button, then a confirmation; never plain Return, and never while GitHub
//! says it is blocked. Comments and replies are sent with ⌘↩ or a click.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use nyx_git::github::{
    Cached, Check, CheckState, CommentKind, CommentMeta, GitHub, MergeMethod, MergeOptions, Person, PrChange, PrFiles, PrState, PullRequest, PullRequestDetail, ReactionContent, ReviewState,
    ReviewThread, TimelineItem, merge_box,
};
use nyx_git::{Error, LineKind};

use super::dialog::{Confirm, Dialog};
use super::flow::{self, Act};
use super::github::{Access, CACHE_LANE, DETAIL_BOUND, DETAIL_GROUP, FILES_LANE, PULL_LANE, WRITE_LANE};
use super::markdown::{self, wrap, wrap_plain};
use super::list::Page;
use super::pulls::{access_notice, state_icon};
use super::rich;
use super::shared::{epoch, short_age, short_sha};
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::TextArea;
use super::touch::{self, Patch, Touches};
use super::worker::{Done, Job};
use super::{BANNER_H, GAP, Key, Mods};
use crate::ui::git::cards::{CARD_PAD, FieldView};
use crate::ui::git::diff::Kind;
use crate::ui::git::popover::{PopRow, Popover};
use crate::ui::git::pr::{BAR_H, Dock, FieldItem, Fill, ItemControl, MergeView, MethodView, PIN_H, PinnedView, PullKind, PullRow, PullView, RAIL_W, Rail, ReplyView};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Hint, Icon, ScreenView, Span, Status, Tone};

/// `Screen::action` indices of the page's controls.
pub const BACK: u8 = 0;
pub const CHECKOUT: u8 = 1;
pub const GITHUB: u8 = 2;
pub const REVIEW: u8 = 3;
/// The tabs, from this on.
pub const TAB: u8 = 4;
/// The merge methods, from this on.
pub const METHOD: u8 = 8;
pub const MERGE: u8 = 11;
pub const SEND: u8 = 12;
pub const FIELD: u8 = 13;
pub const RETRY: u8 = 14;
/// "Write a comment" at the end of the conversation.
pub const COMPOSE: u8 = 15;
/// The ⋯ of the header: the pull request's other actions.
pub const MORE: u8 = 16;
/// The reply field's Cancel.
pub const CANCEL: u8 = 17;
/// The merge box's Enable / Disable auto-merge.
pub const AUTO: u8 = 18;
/// The folded merge bar: opens the whole merge box (as `m`).
pub const EXPAND: u8 = 19;
/// The header's ↻: read the pull request from GitHub again (⌃⇧R).
pub const REFRESH: u8 = 20;
/// "Show all N checks" under the Conversation's checks.
pub const ALL_CHECKS: u8 = 21;
/// A draft's merge bar: Ready for review (asks first).
pub const READY: u8 = 22;
/// What `j` and `k` stop on, from this on.
pub const ITEM: u8 = 24;

/// `Hit::GitItem` codes. Control `c` of stop `k` is `(k + 1) << 8 | c`;
/// entry `e` of the ⋯ menu is `MENU_CODE + e`.
pub const C_REPLY: u32 = 1;
pub const C_RESOLVE: u32 = 2;
pub const C_EDIT: u32 = 3;
pub const C_DELETE: u32 = 4;
/// The ☺ that opens the reaction picker.
pub const C_PICK: u32 = 5;
/// The picker's Close.
pub const C_UNPICK: u32 = 6;
/// Reaction `ReactionContent::ALL[i]`, from this on.
pub const C_REACT: u32 = 16;
/// A failed GitHub Actions check's log, in the page (`l`).
pub const C_LOG: u32 = 7;
/// Re-run its run's failed jobs (`u`), or all of them (⇧U); both ask.
pub const C_RERUN_FAILED: u32 = 8;
pub const C_RERUN: u32 = 9;
/// Close the log.
pub const C_UNLOG: u32 = 10;
/// Quote reply (`q`): the comment quoted in the composer.
pub const C_QUOTE: u32 = 11;
/// A reviewer's Re-request review (`a`) and Remove request (⌫, asks).
pub const C_REREQUEST: u32 = 12;
pub const C_UNREQUEST: u32 = 13;
/// A resolved or outdated thread's Show / Hide.
pub const C_FOLD: u32 = 14;
/// Request a review (⇧A): the picker of people.
pub const ASK_CODE: u32 = 0xFD00_0000;
/// Person `i` of the picker.
pub const PICK_CODE: u32 = 0xFC00_0000;
/// The lines of a job's log the page shows: its end, where the error is.
const LOG_LINES: usize = 400;
pub const MENU_CODE: u32 = 0xFF00_0000;

/// Checks the Conversation lists all of, with no "Show all".
const FEW_CHECKS: usize = 5;

/// The code of control `c` of stop `k`.
pub fn item_code(k: usize, c: u32) -> u32 {
    ((k as u32 + 1) << 8) | c
}

/// How far `j` and `k` scroll where nothing is to stop on.
const STEP: f32 = 40.0;
/// Lines of the reply field: it grows with its text, wrapped, up to
/// `FIELD_MAX`, then scrolls.
const FIELD_MIN: usize = 3;
const FIELD_MAX: usize = 10;
/// Body text size and line height.
const TEXT: f32 = 13.0;
const LINE: f32 = 20.0;
/// Height of a comment box's head strip.
const BOX_HEAD: f32 = 36.0;
/// Room between the page's sections (cards, the timeline).
const SECTION_GAP: f32 = crate::ui::git::widgets::SPACE_XL;

/// "Kenji Mori author approved": the name first (drawn bold), a dim tag
/// ("bot", or "author" for the pull request's author other than you),
/// then what was done in `tone` (dim for a plain comment).
fn said(d: &PullRequestDetail, p: &nyx_git::github::Person, bot: bool, verb: &str, tone: Tone) -> Vec<Span> {
    let me = p.login == d.viewer;
    let mut spans = vec![Span::plain(if me { "you" } else { p.display_name() })];
    if bot {
        spans.push(Span::plain(" bot").tone(Tone::Dim));
    } else if !me && p.login == d.summary.author.login {
        spans.push(Span::plain(" author").tone(Tone::Dim));
    }
    if !verb.is_empty() {
        let tone = if tone == Tone::Text2 { Tone::Dim } else { tone };
        spans.push(Span::plain(&format!(" {verb}")).tone(tone));
    }
    spans
}

/// A comment's age, "edited · " before it when it was.
fn edited_age(meta: &CommentMeta, age: String) -> String {
    if meta.edited { format!("edited · {age}") } else { age }
}

/// The tabs of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Conversation,
    Commits,
    Checks,
    Files,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Conversation, Tab::Commits, Tab::Checks, Tab::Files];

    fn label(self) -> &'static str {
        match self {
            Tab::Conversation => "Conversation",
            Tab::Commits => "Commits",
            Tab::Checks => "Checks",
            Tab::Files => "Files",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

/// What `j` / `k` stop on and ↩ acts on.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// A check: its name, and its page when it has one.
    Check { name: String, url: Option<String> },
    /// A review thread: its id, whether it is resolved, the first author
    /// and its path, for a reply.
    Thread { id: String, resolved: bool, who: String, path: String },
    Commit(String),
    File(String),
    /// A comment, a review's text, a thread's comment or the description
    /// (`kind` `None`), by its node id (the pull request's for the
    /// description); a thread's comment names its thread.
    Comment { id: String, kind: Option<CommentKind>, thread: Option<String> },
    /// A reviewer, by their login (or a team's `org/slug`).
    Reviewer(String),
    /// "Show all N checks" (↩ shows them, or fewer).
    AllChecks,
    /// A workflow's (or app's) group of checks on the Checks tab, by its
    /// name: ↩ or a click opens or folds it.
    CheckGroup(String),
}

impl Stop {
    /// The same thing on the page, read again: a thread by its id (it may
    /// have been resolved since), a check by its name.
    fn same(&self, other: &Stop) -> bool {
        match (self, other) {
            (Stop::Check { name: a, .. }, Stop::Check { name: b, .. }) => a == b,
            (Stop::Thread { id: a, .. }, Stop::Thread { id: b, .. }) => a == b,
            (Stop::Commit(a), Stop::Commit(b)) | (Stop::File(a), Stop::File(b)) => a == b,
            (Stop::Comment { id: a, .. }, Stop::Comment { id: b, .. }) => a == b,
            (Stop::Reviewer(a), Stop::Reviewer(b)) => a == b,
            (Stop::AllChecks, Stop::AllChecks) => true,
            (Stop::CheckGroup(a), Stop::CheckGroup(b)) => a == b,
            _ => false,
        }
    }
}

/// What a reply goes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A comment on the pull request.
    Comment,
    /// A reply in a review thread.
    Thread { id: String, who: String, path: String },
    /// A new text for a comment, a review's text or a thread's comment,
    /// or (`kind` `None`) the description.
    Edit { id: String, kind: Option<CommentKind> },
    /// A new title.
    Title,
}

impl Target {
    fn key(&self) -> String {
        match self {
            Target::Comment => String::new(),
            Target::Thread { id, .. } => id.clone(),
            Target::Edit { id, kind: None } => format!("edit:body:{id}"),
            Target::Edit { id, .. } => format!("edit:{id}"),
            Target::Title => "title".into(),
        }
    }
}

/// An entry of the ⋯ menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuEntry {
    /// Check the branch out (`c`): here when the header has no room for it.
    Checkout,
    EditTitle,
    Change(PrChange),
    /// Open or shut every resolved and outdated thread (`z`).
    Threads,
}

/// An entry of the ⋯ menu: what it does, its label, its key, why it is
/// off, whether it is destructive.
type MenuRow = (MenuEntry, &'static str, Option<&'static str>, Option<String>, bool);

/// The ⋯ menu of `d`; `folded`, whether a resolved or outdated thread is
/// folded (None: there are none).
fn menu_entries(d: &PullRequestDetail, folded: Option<bool>, checkout: bool) -> Vec<MenuRow> {
    let pr = &d.summary;
    let can_update = d.body_meta.can_update;
    let mut out = vec![(MenuEntry::EditTitle, "Edit title", Some("t"), (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false)];
    match pr.state {
        PrState::Open => {
            out.push((MenuEntry::Change(PrChange::ToDraft), PrChange::ToDraft.label(), None, (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false));
        }
        PrState::Draft => {
            out.push((MenuEntry::Change(PrChange::Ready), PrChange::Ready.label(), None, (!can_update).then(|| "Only its author and the repository's writers can.".to_string()), false));
        }
        _ => {}
    }
    if pr.state.is_open() {
        out.push((MenuEntry::Change(PrChange::Close), PrChange::Close.label(), None, (!d.viewer_can_close).then(|| "This account cannot close it.".to_string()), true));
    } else if pr.state == PrState::Closed {
        out.push((MenuEntry::Change(PrChange::Reopen), PrChange::Reopen.label(), None, (!d.viewer_can_reopen).then(|| "This account cannot reopen it.".to_string()), false));
    }
    if let Some(folded) = folded {
        out.push((MenuEntry::Threads, if folded { "Show resolved threads" } else { "Hide resolved threads" }, Some("z"), None, false));
    }
    // Last: the header's Checkout, where a narrow header left it out.
    if checkout {
        out.push((MenuEntry::Checkout, "Check out branch", Some("c"), None, false));
    }
    out
}

/// Whether the page's header keeps its Checkout button in a body `w`
/// points wide, as `top_fit` lays the header out (its buttons' widths by
/// estimate): keycaps go first, then GitHub's word, then Checkout. Where
/// it goes, the ⋯ menu has Check out branch.
pub fn header_keeps_checkout(w: f32) -> bool {
    let text = |t: &str| markdown::width(t, 13.0, None);
    // Ghost (the back button) 7 points of padding a side, others 10.
    let back = 14.0 + text("← Pull requests");
    let buttons = [20.0 + text("Review"), 20.0 + text("Checkout"), 12.0 + 22.0, 20.0 + text("↻"), 20.0 + text("⋯")];
    back + buttons.iter().map(|b| b + 8.0).sum::<f32>() <= w
}

/// The ⋯ menu's labels (tests).
#[cfg(test)]
pub fn menu_labels_for_tests(d: &PullRequestDetail, folded: Option<bool>) -> Vec<&'static str> {
    menu_entries(d, folded, true).into_iter().map(|e| e.1).collect()
}

fn change_tag(c: PrChange) -> &'static str {
    match c {
        PrChange::Close => "close",
        PrChange::Reopen => "reopen",
        PrChange::ToDraft => "draft",
        PrChange::Ready => "ready",
    }
}

fn change_of(t: &str) -> Option<PrChange> {
    [PrChange::Close, PrChange::Reopen, PrChange::ToDraft, PrChange::Ready].into_iter().find(|&c| change_tag(c) == t)
}

fn kind_tag(kind: CommentKind) -> &'static str {
    match kind {
        CommentKind::Issue => "issue",
        CommentKind::Review => "review",
        CommentKind::ReviewComment => "thread",
    }
}

fn kind_of(tag: &str) -> Option<CommentKind> {
    [CommentKind::Issue, CommentKind::Review, CommentKind::ReviewComment].into_iter().find(|k| kind_tag(*k) == tag)
}

/// The login of the author of comment `id` of `d`.
fn find_login(d: &PullRequestDetail, id: &str) -> Option<String> {
    if d.summary.id == id {
        return Some(d.summary.author.login.clone());
    }
    let timeline = d.timeline.iter().find_map(|i| match i {
        TimelineItem::Comment(c) if c.id == id => Some(c.author.login.clone()),
        TimelineItem::Review(r) if r.id == id => Some(r.author.login.clone()),
        _ => None,
    });
    timeline.or_else(|| d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| c.author.login.clone()))
}

/// The merge as its dialog said: of the head it showed (GitHub refuses
/// it if the branch moved since), the branch deleted after or not, the
/// commit's title (the field's first line) and message (the rest); GitHub's
/// own when the field was emptied, and none for a rebase.
pub(crate) fn merge_options(method: MergeMethod, head: String, check: bool, text: &str, d: &PullRequestDetail) -> MergeOptions {
    let mut opts = MergeOptions::new(method);
    opts.expected_head = Some(head);
    opts.delete_branch = check && d.head_ref_id.is_some() && d.viewer_can_push;
    if method != MergeMethod::Rebase && !text.trim().is_empty() {
        let text = text.trim_start_matches(['\n', ' ']);
        let (subject, body) = text.split_once('\n').unwrap_or((text, ""));
        opts.subject = Some(subject.trim().to_string());
        opts.body = Some(body.trim().to_string());
    }
    opts
}

/// Whom the picker offers: GitHub's suggestions, then the people it found
/// for the text, whose login or name has it; never the author or someone
/// already asked or reviewing. At most ten.
fn candidates(d: &PullRequestDetail, a: &Asking) -> Vec<nyx_git::github::Person> {
    let q = a.query.trim().to_lowercase();
    let mut out: Vec<nyx_git::github::Person> = Vec::new();
    for p in d.suggested_reviewers.iter().chain(a.found.iter()) {
        let fits = q.is_empty() || p.login.to_lowercase().contains(&q) || p.name.as_deref().is_some_and(|n| n.to_lowercase().contains(&q));
        let taken = p.login == d.summary.author.login || d.reviewers.iter().any(|r| r.handle == p.login && (r.requested || r.state == ReviewState::Pending)) || out.iter().any(|o| o.login == p.login);
        if fits && !taken {
            out.push(p.clone());
        }
    }
    out.truncate(10);
    out
}

/// Auto-merge as the merge box offers it.
enum Auto {
    /// On, with this method.
    On(MergeMethod),
    /// Off; the viewer may turn it on.
    Off,
}

/// Auto-merge of `d`, `available` whether the method chosen is allowed: `None` when the repository does not
/// allow it, the viewer may not use it, or it could never merge (a draft,
/// conflicts, a method not allowed).
fn auto_state(d: &PullRequestDetail, available: bool) -> Option<Auto> {
    let a = &d.auto_merge;
    if let Some(m) = a.enabled {
        return Some(Auto::On(m));
    }
    let can = a.allowed && a.can_enable && available && d.summary.state == PrState::Open && d.mergeable != nyx_git::github::Mergeable::Conflicting && !d.head_sha.is_empty();
    can.then_some(Auto::Off)
}

fn method_tag(m: MergeMethod) -> &'static str {
    match m {
        MergeMethod::Squash => "squash",
        MergeMethod::Merge => "merge",
        MergeMethod::Rebase => "rebase",
    }
}

fn method_of(s: &str) -> Option<MergeMethod> {
    [MergeMethod::Squash, MergeMethod::Merge, MergeMethod::Rebase].into_iter().find(|m| method_tag(*m) == s)
}

fn state_tag(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
}

/// A comment of `d` by its node id: its author's name, its text and what
/// the viewer may do with it. The pull request's own id is the
/// description.
/// The comment of `body` in a few words for a dialog: its own first text,
/// not a quote of another comment it starts with (a quote reply), unless
/// it is nothing but quotes; cut at 80 characters.
pub fn excerpt(body: &str) -> String {
    let paras = markdown::reduce(body);
    let text = |p: &markdown::Para| p.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string();
    let own = paras.iter().filter(|p| p.kind != markdown::ParaKind::Quote).map(text).find(|t| !t.is_empty());
    let first = own.or_else(|| paras.iter().map(text).find(|t| !t.is_empty())).unwrap_or_default();
    if first.chars().count() > 80 { format!("{}…", first.chars().take(80).collect::<String>()) } else { first }
}

/// When comment `id` (the description, a comment, a review, a thread's
/// comment) was written.
fn comment_time(d: &PullRequestDetail, id: &str) -> Option<i64> {
    if d.summary.id == id {
        return Some(d.summary.created_at);
    }
    for item in &d.timeline {
        match item {
            TimelineItem::Comment(c) if c.id == id => return Some(c.created_at),
            TimelineItem::Review(r) if r.id == id => return Some(r.submitted_at),
            _ => {}
        }
    }
    d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| c.created_at)
}

fn find_comment<'a>(d: &'a PullRequestDetail, id: &str) -> Option<(String, &'a str, &'a CommentMeta)> {
    if d.summary.id == id {
        return Some((d.summary.author.display_name().to_string(), d.body.as_str(), &d.body_meta));
    }
    for item in &d.timeline {
        match item {
            TimelineItem::Comment(c) if c.id == id => return Some((c.author.display_name().to_string(), c.body.as_str(), &c.meta)),
            TimelineItem::Review(r) if r.id == id => return Some((r.author.display_name().to_string(), r.body.as_str(), &r.meta)),
            _ => {}
        }
    }
    d.threads.iter().flat_map(|t| t.comments.iter()).find(|c| c.id == id).map(|c| (c.author.display_name().to_string(), c.body.as_str(), &c.meta))
}

/// What a merge confirmation is for, carried in the dialog's tag: the pull
/// request, the head and the method shown when it opened. The merge is of
/// that head, that way, or none.
#[derive(Clone, Debug, PartialEq)]
struct MergeAsk {
    number: u32,
    head: String,
    method: MergeMethod,
}

impl MergeAsk {
    fn tag(&self) -> String {
        let m = match self.method {
            MergeMethod::Squash => "squash",
            MergeMethod::Merge => "merge",
            MergeMethod::Rebase => "rebase",
        };
        format!("merge:{}:{m}:{}", self.number, self.head)
    }

    fn parse(tag: &str) -> Option<MergeAsk> {
        let mut it = tag.splitn(4, ':');
        if it.next()? != "merge" {
            return None;
        }
        let number = it.next()?.parse().ok()?;
        let method = match it.next()? {
            "squash" => MergeMethod::Squash,
            "merge" => MergeMethod::Merge,
            "rebase" => MergeMethod::Rebase,
            _ => return None,
        };
        let head = it.next().filter(|h| !h.is_empty())?.to_string();
        Some(MergeAsk { number, head, method })
    }
}

/// What the page was laid out for: the detail, the tab, what else it
/// shows (`Pull::rev`), the width, the mono advance and the minute (the
/// ages in it).
type LaidKey = (usize, Tab, u64, u32, u32, i64);

/// The page laid out: its rows with their tops, and the stops.
struct Laid {
    rows: Vec<(f32, PullRow)>,
    height: f32,
    /// Where the header (the title, the state, the tabs) ends: scrolled
    /// past it, the page pins its compact strip (`PinnedView`).
    head: f32,
    /// Each stop and the row it is on.
    stops: Vec<(Stop, usize)>,
    /// The links and folds of the bodies, in reading order (`Hit::GitLink`
    /// numbers them).
    inner: Vec<InnerStop>,
    /// Where GitHub's anchors of this page are (`discussion_r1`,
    /// `issuecomment-2`, `pullrequestreview-3`): the stop of their comment.
    anchors: Vec<(String, usize)>,
}

/// What a link or a fold of a body does.
#[derive(Clone, Debug, PartialEq)]
enum Inner {
    /// A link, as written (`rich::Inline::link`).
    Link(String),
    /// Fold `n` of the body of comment `key`, and whether it shows open.
    Fold(String, usize, bool),
    /// Show or hide comment `key`, which GitHub hides, and whether it
    /// shows.
    Unhide(String, bool),
}

impl Inner {
    /// The same link or fold, open or not.
    fn same(&self, other: &Inner) -> bool {
        match (self, other) {
            (Inner::Fold(a, n, _), Inner::Fold(b, m, _)) => a == b && n == m,
            (Inner::Unhide(a, _), Inner::Unhide(b, _)) => a == b,
            _ => self == other,
        }
    }
}

/// A link or fold of a body: what it does, its first row, and the stop
/// of the entry it is in.
#[derive(Clone, Debug, PartialEq)]
struct InnerStop {
    act: Inner,
    row: usize,
    owner: Option<usize>,
}

/// A write shown on the page before GitHub answered it: its key (the
/// draft's, or "delete:<id>"), what it laid over pull request `n`, and the
/// detail from before (`before`), put back if the write fails while the
/// detail is still the one it made (`after`, its address).
struct Pending {
    n: u32,
    key: String,
    patch: Patch,
    before: Arc<PullRequestDetail>,
    after: usize,
}

/// A detail as read, and when.
#[derive(Clone)]
struct Loaded {
    detail: Arc<PullRequestDetail>,
    at: SystemTime,
    /// Read from disk, kept from an earlier read: shown until GitHub
    /// answers.
    kept: bool,
}

/// The picker of reviewers: what is typed (it has the keys while
/// `typing`), the selection, and the people GitHub found for the text.
#[derive(Default)]
struct Asking {
    query: String,
    typing: bool,
    selected: usize,
    found: Vec<nyx_git::github::Person>,
}

/// A job's log as shown: its last lines, cleaned; how many came before
/// them; whether gh's output was cut at `LOG_LIMIT`.
type LogLines = (Vec<String>, usize, bool);

/// A check's failed log, as `gh run view --job --log-failed` prints it.
struct CheckLog {
    number: u32,
    job: u64,
    /// Its last lines, cleaned; how many came before them; whether gh's
    /// output was cut at `LOG_LIMIT`. `None` while it is read.
    lines: Option<Result<LogLines, String>>,
}

/// gh's log lines ("job\tstep\t2024-05-02T10:11:12.1234567Z text") as
/// their text: no job, step or time, no escape sequences or control
/// characters, tabs as spaces. The last `LOG_LINES`, and how many came
/// before them.
pub(crate) fn clean_log(raw: &str) -> (Vec<String>, usize) {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line;
        let mut parts = line.splitn(3, '\t');
        if let (Some(_), Some(_), Some(text)) = (parts.next(), parts.next(), parts.next()) {
            rest = text;
        }
        // The runner's timestamp, when there is one.
        if let Some((stamp, text)) = rest.split_once(' ')
            && stamp.len() >= 20
            && stamp.as_bytes().get(4) == Some(&b'-')
            && stamp.ends_with('Z')
        {
            rest = text;
        }
        let mut text = String::with_capacity(rest.len());
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                // CSI (ESC [ ... final byte) and OSC (ESC ] ... BEL or ST).
                '\u{1b}' => match chars.next() {
                    Some('[') => {
                        for c in chars.by_ref() {
                            if ('@'..='~').contains(&c) {
                                break;
                            }
                        }
                    }
                    Some(']') => {
                        while let Some(c) = chars.next() {
                            if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                                break;
                            }
                        }
                    }
                    _ => {}
                },
                '\t' => text.push_str("    "),
                c if c.is_control() || ('\u{80}'..='\u{9f}').contains(&c) => {}
                // Bidirectional overrides would reorder what follows.
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
                c => text.push(c),
            }
        }
        out.push(text.trim_end().to_string());
    }
    let earlier = out.len().saturating_sub(LOG_LINES);
    (out.split_off(earlier), earlier)
}

#[derive(Default)]
pub struct Pull {
    number: Option<u32>,
    /// The list's row, shown while the detail loads.
    summary: Option<PullRequest>,
    /// Details read this session, by number: what shows offline.
    details: HashMap<u32, Loaded>,
    loading: bool,
    /// The last read failed (what was read before still shows).
    error: Option<Error>,
    files: HashMap<u32, PrFiles>,
    /// The files of this pull request are being read.
    files_loading: Option<u32>,
    /// Reading the files of this pull request failed.
    files_error: Option<(u32, Error)>,
    /// The review was asked for (↩ on a file, ⇧R): at this file, or at
    /// the first not viewed. Taken by `Pulls`, which holds the review.
    review: Option<Option<String>>,
    tab: Tab,
    scroll: f32,
    stop: Option<usize>,
    method: Option<MergeMethod>,
    /// `m`: ←/→ change the method.
    merge_focus: bool,
    /// "Show all N checks" on the Conversation: every check listed, not
    /// only the failing, pending and required ones.
    all_checks: bool,
    /// Groups of checks on the Checks tab opened (true) or folded (false)
    /// by hand, by workflow; else a group with a failing or pending check
    /// is open and the others folded.
    check_groups: HashMap<String, bool>,
    /// The ⋯ menu asked for a checkout (`take_checkout`).
    checkout_asked: bool,
    /// The pull requests being merged.
    merging: HashSet<u32>,
    /// A merge, a comment or a resolve on this pull request failed, or a
    /// key or click was refused: why. It shows over the page, until the
    /// next key or click, and a refusal only until `failed_until`.
    failed: Option<(u32, String, String)>,
    failed_until: Option<Instant>,
    /// Drafts of replies, by pull request and target (`Target::key`).
    drafts: HashMap<(u32, String), TextArea>,
    /// The reply being written, and whether its field has the keys.
    reply: Option<Target>,
    typing: bool,
    /// Comments and replies on their way, by pull request and target: one
    /// at a time each.
    sending: HashSet<(u32, String)>,
    /// While GitHub is still working out whether the pull request shown
    /// can be merged: when to read it again, and the wait after that.
    unknown: Option<(Instant, std::time::Duration)>,
    /// What the last `y` copied, said in the footer until the next key.
    copied: Option<String>,
    /// The text as it was sent, and what to, by the same key: the composer
    /// closes at once, and reopens with it if GitHub refuses it.
    sent: HashMap<(u32, String), (String, Target)>,
    /// Writes shown before GitHub answers them (a comment sent, edited or
    /// deleted): what to put back if it refuses.
    pending: Vec<Pending>,
    /// What those failed writes had laid over the page, taken by `Pulls`
    /// so that it lays them no more.
    withdrawn: Vec<(u32, Patch)>,
    /// Threads being resolved or reopened, by id.
    resolving: HashSet<String>,
    /// What each of those is to be: resolved (true) or not.
    resolve_to: HashMap<String, bool>,
    /// Resolved and outdated threads opened (true) or shut (false) by
    /// hand, by id; folded until opened, as GitHub folds them.
    threads_open: HashMap<String, bool>,
    /// The comment (by id) whose reaction picker is open.
    picker: Option<String>,
    /// The ⋯ menu is open, with the keys' selection on this entry.
    menu: Option<usize>,
    /// Reactions on their way, by subject and reaction: whether it is
    /// being added. They show so until the page is read again.
    reacting: HashMap<(String, ReactionContent), bool>,
    /// Comments being deleted, by id.
    deleting: HashSet<String>,
    /// A change of state (close, reopen, draft, ready) runs on this one.
    changing: Option<u32>,
    /// The failed log of a check shown under it, by pull request and job.
    log: Option<CheckLog>,
    /// Workflow runs being re-run, by id.
    rerunning: HashSet<u64>,
    /// Auto-merge is being turned on or off for this one.
    autoing: Option<u32>,
    /// The picker of people to ask for a review.
    asking: Option<Asking>,
    /// Review requests on their way, by login or team.
    requesting: HashSet<String>,
    /// What actions here changed, taken by `Pulls` to show everywhere
    /// before GitHub's reads have it (`touch::Patch`).
    patches: Vec<(u32, Patch)>,
    /// The state a change of state on its way goes to.
    changing_to: Option<PrState>,
    /// When the pull request shown is read again after a write
    /// (`touch::RECHECKS`).
    again: Vec<Instant>,
    /// Pull requests whose files a write changed (a viewed mark): read
    /// again when their Files tab shows.
    files_stale: HashSet<u32>,
    asked: Option<Instant>,
    /// Bumped when what the page shows changes other than its detail: the
    /// files read, or not.
    rev: u64,
    /// The page as last laid out, and for what.
    laid: RefCell<Option<(LaidKey, Rc<Laid>)>>,
    /// Folds opened or closed by hand, by pull request, comment and fold;
    /// hidden comments shown, by pull request and comment. Kept while the
    /// panel runs.
    folds: HashMap<(u32, String, usize), bool>,
    unhidden: HashSet<(u32, String)>,
    /// The link or fold selected in the selected entry (`Laid::inner`).
    inner: Option<usize>,
    /// `#123` was followed: `Pulls` opens it, or GitHub does.
    jump: Option<u32>,
    /// The details kept on disk were asked for, by number (once each).
    kept_asked: HashSet<u32>,
    /// Details changed since they were last saved to disk (`flush`).
    unsaved: HashSet<u32>,
    /// What was last saved of each: the same read again (a merge state
    /// GitHub is still working out is read every few seconds) is not
    /// written again.
    saved: HashMap<u32, Arc<PullRequestDetail>>,
}

#[cfg(test)]
thread_local! {
    static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times a page was laid out on this thread (tests).
#[cfg(test)]
pub fn layouts() -> usize {
    LAYOUTS.with(|n| n.get())
}

/// Check out pull request `number` with gh (in the list and on the page).
pub fn checkout_job(gh: GitHub, number: u32) -> Job {
    Job::new(WRITE_LANE, "pr-checkout", move |_| gh.checkout(number)).changing()
}

fn button(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}

/// "1m 48s", "3m 12s", "40s".
fn duration(secs: i64) -> String {
    match secs {
        ..60 => format!("{}s", secs.max(0)),
        60..3_600 => format!("{}m {}s", secs / 60, secs % 60),
        _ => format!("{}h {}m", secs / 3_600, secs % 3_600 / 60),
    }
}

fn check_icon(state: CheckState) -> (Icon, Tone) {
    match state {
        CheckState::Passed => (Icon::Check, Tone::Mint),
        CheckState::Failed => (Icon::Cross, Tone::Danger),
        CheckState::Pending => (Icon::Clock, Tone::Amber),
        CheckState::Skipped => (Icon::Check, Tone::Dim),
        // Grey, as GitHub shows a cancelled run: not a failure.
        CheckState::Cancelled => (Icon::Cross, Tone::Dim),
    }
}

/// "after 1m 48s · error…", "in 3m 12s · 214 tests".
fn check_note(c: &Check) -> String {
    let time = c.duration.map(|d| match c.state {
        CheckState::Failed => format!("after {}", duration(d)),
        _ => format!("in {}", duration(d)),
    });
    [time, c.summary.clone().map(|s| s.lines().next().unwrap_or_default().to_string())].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn review_icon(state: ReviewState) -> (Icon, Tone) {
    match state {
        ReviewState::Approved => (Icon::Check, Tone::Mint),
        ReviewState::ChangesRequested => (Icon::Pencil, Tone::Orange),
        ReviewState::Commented => (Icon::Comment, Tone::Text2),
        ReviewState::Pending => (Icon::Clock, Tone::Dim),
        ReviewState::Dismissed => (Icon::Cross, Tone::Dim),
    }
}

/// A GitHub label's colour as the nearest tone of the panel.
fn label_tone(hex: &str) -> Tone {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x8D93A3);
    let (r, g, b) = (((v >> 16) & 255) as i32, ((v >> 8) & 255) as i32, (v & 255) as i32);
    let tones = [
        (Tone::Mint, (0x7F, 0xD6, 0xB0)),
        (Tone::Blue, (0x8A, 0xB4, 0xF8)),
        (Tone::Purple, (0xB5, 0x9C, 0xF0)),
        (Tone::Amber, (0xF0, 0xC6, 0x74)),
        (Tone::Orange, (0xE8, 0x95, 0x6B)),
        (Tone::Danger, (0xFF, 0x8A, 0x7A)),
    ];
    // By hue: grey labels stay dim.
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 24 {
        return Tone::Dim;
    }
    tones.iter().min_by_key(|(_, (tr, tg, tb))| (r - tr).pow(2) + (g - tg).pow(2) + (b - tb).pow(2)).map_or(Tone::Dim, |t| t.0)
}

/// Rows of a page, stacked: each added under the last; the links and
/// folds of the bodies in them, and the anchors of their comments.
#[derive(Default)]
struct Stack {
    rows: Vec<(f32, PullRow)>,
    y: f32,
    inner: Vec<InnerStop>,
    anchors: Vec<(String, usize)>,
    /// Folds opened or closed by hand (comment, fold), and the hidden
    /// comments shown.
    folds: HashMap<(String, usize), bool>,
    unhidden: HashSet<String>,
    /// The comment box being stacked: its stop (each row's `group`) and
    /// the hit its rows share, so a click anywhere in it selects it and
    /// the pointer over it lights it whole.
    boxed: Option<(usize, Option<u8>)>,
}

/// The first wait, and the longest, before reading again a pull request
/// GitHub is still checking.
const UNKNOWN_FIRST: std::time::Duration = std::time::Duration::from_secs(2);
const UNKNOWN_MOST: std::time::Duration = std::time::Duration::from_secs(30);

/// The height (points) of a reviewer's or the labels' row of the summary.
const FIELD_ROW: f32 = 26.0;

/// What review `id` said on the code: "3 comments · all resolved (z shows
/// them)", "3 comments · 1 resolved", or nothing when it said nothing there.
pub fn review_threads_line(d: &PullRequestDetail, id: &str) -> Option<String> {
    let mine: Vec<&ReviewThread> = d.threads.iter().filter(|t| t.review_id.as_deref() == Some(id)).collect();
    let n: usize = mine.iter().map(|t| t.comments.len()).sum();
    if n == 0 {
        return None;
    }
    let resolved = mine.iter().filter(|t| t.resolved).count();
    let what = format!("{n} comment{} on the code", if n == 1 { "" } else { "s" });
    Some(match resolved {
        0 => what,
        r if r == mine.len() => format!("{what} · all resolved (z shows them)"),
        r => format!("{what} · {r} of {} threads resolved", mine.len()),
    })
}

/// The anchor of a comment's URL (after "#").
fn anchor(url: &str) -> Option<String> {
    url.split_once('#').map(|(_, a)| a.to_string()).filter(|a| !a.is_empty())
}

impl Stack {
    fn push(&mut self, mut row: PullRow) -> usize {
        if let Some((group, hit)) = self.boxed
            && row.card.is_some()
        {
            row.group = Some(group);
            if row.hit.is_none() {
                row.hit = hit;
            }
            if row.fill == Fill::Card {
                row.fill = Fill::Box;
            }
        }
        let h = row.height;
        self.rows.push((self.y, row));
        self.y += h;
        self.rows.len() - 1
    }

    fn space(&mut self, h: f32, card: Option<CardPart>, rail: Rail) {
        self.push(PullRow { height: h, card, rail, ..PullRow::default() });
    }

    /// Lines of `spans` wrapped to `width`, each a row.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, spans: &[Span], width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail, bold: bool) {
        for line in wrap(spans, TEXT, width.max(40.0), mono) {
            self.push(PullRow { height: LINE, indent, card, rail, kind: PullKind::Text { spans: line, size: TEXT, bold }, ..PullRow::default() });
        }
    }

    /// Body `md` of comment `key` (in entry `owner`) as GitHub renders
    /// it, `width` wide: its lines each a row, its links and folds stops
    /// of the page; a dim "No text" when nothing of it shows (only images
    /// or markup), so the entry is still seen and can be opened on GitHub.
    #[allow(clippy::too_many_arguments)]
    fn rich(&mut self, md: &str, key: &str, owner: Option<usize>, width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail) {
        let blocks = rich::parse(md);
        let f = {
            let folds = &self.folds;
            let open = |n: usize, start: bool| folds.get(&(key.to_string(), n)).copied().unwrap_or(start);
            flow::lay_out(&blocks, &flow::Opts { width: width.max(40.0), mono, open: &open })
        };
        if f.lines.is_empty() {
            self.text(&[Span::plain("No text").tone(Tone::Dim)], width, mono, indent, card, rail, false);
            return;
        }
        let base = self.inner.len();
        let mut first: Vec<Option<usize>> = vec![None; f.stops.len()];
        let mut shown: Vec<bool> = vec![false; f.stops.len()];
        for mut line in f.lines {
            let row = self.rows.len();
            for r in line.runs() {
                if let Some(s) = r.stop {
                    first[s as usize].get_or_insert(row);
                    // A fold's mark says whether it shows open.
                    if r.text == "▼" {
                        shown[s as usize] = true;
                    }
                }
            }
            line.offset(base as u32);
            self.push(PullRow { height: line.height, indent, card, rail, kind: PullKind::Rich { line, focus: None }, ..PullRow::default() });
        }
        let last = self.rows.len() - 1;
        for (k, act) in f.stops.into_iter().enumerate() {
            let act = match act {
                Act::Link(l) => Inner::Link(l),
                Act::Fold(n) => Inner::Fold(key.to_string(), n, shown[k]),
            };
            self.inner.push(InnerStop { act, row: first[k].unwrap_or(last), owner });
        }
    }

    /// Comment `key`'s body (in entry `owner`). One GitHub hides
    /// (`minimized`, why) is a dim line saying so, as GitHub folds it,
    /// with Show (and Hide) to read it anyway.
    #[allow(clippy::too_many_arguments)]
    fn body(&mut self, md: &str, minimized: Option<&str>, key: &str, owner: Option<usize>, width: f32, mono: f32, indent: f32, card: Option<CardPart>, rail: Rail) {
        use crate::ui::git::rich::{Cell, RichLine, Run};
        let Some(why) = minimized else {
            self.rich(md, key, owner, width, mono, indent, card, rail);
            return;
        };
        let open = self.unhidden.contains(key);
        let text = if why == "hidden" { "Hidden on GitHub.".to_string() } else { format!("Hidden on GitHub as {why}.") };
        let stop = self.inner.len() as u32;
        let runs = vec![
            Run { text: format!("{text} "), size: TEXT, tone: Tone::Dim, ..Run::default() },
            Run { text: if open { "Hide".into() } else { "Show".into() }, size: TEXT, tone: Tone::Blue, stop: Some(stop), ..Run::default() },
        ];
        let line = RichLine { height: LINE, frames: Vec::new(), cells: vec![Cell { x: 0.0, w: width.max(40.0), runs, ..Cell::default() }] };
        let row = self.push(PullRow { height: LINE, indent, card, rail, kind: PullKind::Rich { line, focus: None }, ..PullRow::default() });
        self.inner.push(InnerStop { act: Inner::Unhide(key.to_string(), open), row, owner });
        if open {
            self.space(6.0, card, rail);
            self.rich(md, key, owner, width, mono, indent, card, rail);
        }
    }

    /// Stack the rows `f` adds as comment box `group`'s: they share its
    /// selection and its hit.
    fn in_box(&mut self, group: usize, hit: Option<u8>, f: impl FnOnce(&mut Stack)) {
        let (outermost, start) = (self.boxed.is_none(), self.rows.len());
        let was = self.boxed.replace((group, hit));
        f(self);
        self.boxed = was;
        // The stops of the outermost box: the pointer on any lights it.
        if outermost {
            let last = self.rows[start..].iter().filter_map(|(_, r)| r.group).max().unwrap_or(group);
            for (_, r) in &mut self.rows[start..] {
                if r.card.is_some() {
                    r.outer = Some((group, last));
                }
            }
        }
    }
}

impl Pull {
    pub fn number(&self) -> Option<u32> {
        self.number
    }

    fn detail(&self) -> Option<&Arc<PullRequestDetail>> {
        self.number.and_then(|n| self.details.get(&n)).map(|l| &l.detail)
    }

    fn pr(&self) -> Option<&PullRequest> {
        self.detail().map(|d| &d.summary).or(self.summary.as_ref())
    }

    /// Show pull request `number` (`summary` is its row, while it loads).
    pub fn open(&mut self, number: u32, summary: Option<PullRequest>, ctx: &Ctx) {
        if self.number != Some(number) {
            self.tab = Tab::Conversation;
            self.scroll = 0.0;
            self.stop = None;
            self.method = None;
            self.merge_focus = false;
            // The reply, the selection and the method were for the other
            // one; its drafts, sends and merges stay its own (keyed by
            // number), and so does why one of them failed.
            self.reply = None;
            self.typing = false;
            self.review = None;
            self.error = None;
            self.inner = None;
            self.menu = None;
            self.picker = None;
            self.log = None;
            self.asking = None;
        }
        self.number = Some(number);
        self.summary = summary;
        self.load_kept(ctx);
        self.load(ctx);
    }

    /// Show the detail kept on disk at once, while GitHub is read: asked
    /// once per pull request, and only when none was read this session.
    fn load_kept(&mut self, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        if self.details.contains_key(&n) || !self.kept_asked.insert(n) {
            return;
        }
        let Some((gh, dir)) = ctx.github.kept() else {
            return;
        };
        ctx.run(Job::new(CACHE_LANE, "pr-kept", move |_| Ok::<_, Error>((n, gh.load_in_group::<PullRequestDetail>(&dir, DETAIL_GROUP, &n.to_string())))));
    }

    /// Save the details changed since the last call, as they show (what
    /// writes laid over them included), so a copy read from disk is never
    /// older than what was shown.
    pub fn flush(&mut self, ctx: &Ctx) {
        if self.unsaved.is_empty() {
            return;
        }
        let Some((gh, dir)) = ctx.github.kept() else {
            self.unsaved.clear();
            return;
        };
        for n in std::mem::take(&mut self.unsaved) {
            let Some(l) = self.details.get(&n) else {
                continue;
            };
            if self.saved.get(&n).is_some_and(|s| Arc::ptr_eq(s, &l.detail) || **s == *l.detail) {
                continue;
            }
            self.saved.insert(n, Arc::clone(&l.detail));
            let (detail, at, gh, dir) = (Arc::clone(&l.detail), epoch(l.at), gh.clone(), dir.clone());
            ctx.run(Job::new(CACHE_LANE, "pr-save", move |_| {
                // A cache that cannot be written only loses the next quick open.
                let _ = gh.save_in_group(&dir, DETAIL_GROUP, &n.to_string(), &Cached { value: &*detail, fetched_at: at }, DETAIL_BOUND);
                Ok::<_, Error>(())
            }));
        }
    }

    fn load(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        self.loading = true;
        // The ↻ button says it reads.
        self.rev += 1;
        self.asked = Some(Instant::now());
        ctx.run(Job::new(PULL_LANE, "pr-detail", move |_| gh.pull_request(n).map(|d| (n, d))).coalesced());
        if self.tab == Tab::Files {
            self.load_files(ctx);
        }
    }

    /// GitHub is still checking whether the pull request shown can be
    /// merged (it works that out after a push, and says UNKNOWN until it
    /// has): read it again after 2 s, then a wait twice as long each time,
    /// up to 30 s, until it knows. Whether a read was asked, and when the
    /// next is due.
    pub fn due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        let mut asked = false;
        // Read again a moment after a write, as `touched` asked.
        if self.again.first().is_some_and(|&t| t <= now) {
            self.again.retain(|&t| t > now);
            if self.number.is_some() && !self.loading {
                self.load(ctx);
                asked = true;
            }
        }
        let again = self.again.first().copied();
        let (pulled, next) = self.due_unknown(now, ctx);
        let next = [next, again].into_iter().flatten().min();
        (asked || pulled, next)
    }

    /// A refusal said a moment ago goes by itself (`NOTICE_FOR`): whether
    /// it went now, and when it goes. It reads nothing, so it is asked in
    /// unfocused windows too (`Screen::expire`).
    pub fn expire(&mut self, now: Instant) -> (bool, Option<Instant>) {
        if self.failed_until.is_some_and(|t| t <= now) {
            self.failed = None;
            self.failed_until = None;
            return (true, None);
        }
        (false, self.failed_until)
    }

    /// `due` for a merge state GitHub is still working out.
    fn due_unknown(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        let checking = self.detail().is_some_and(|d| d.summary.state.is_open() && d.merge_state == nyx_git::github::MergeState::Unknown);
        if !checking {
            self.unknown = None;
            return (false, None);
        }
        let (at, wait) = *self.unknown.get_or_insert((now + UNKNOWN_FIRST, UNKNOWN_FIRST));
        if at > now {
            return (false, Some(at));
        }
        if self.loading {
            // The answer comes first; the next read is after it.
            self.unknown = Some((now + wait, wait));
            return (false, Some(now + wait));
        }
        let next = (wait * 2).min(UNKNOWN_MOST);
        self.unknown = Some((now + next, next));
        self.load(ctx);
        (true, Some(now + next))
    }

    /// Read again now (the review wrote to GitHub).
    pub fn reload(&mut self, ctx: &Ctx) {
        if self.number.is_some() {
            self.load(ctx);
        }
    }

    /// Read again when not read lately (the store read GitHub again).
    pub fn load_if_old(&mut self, ctx: &Ctx) {
        if self.number.is_some() && !self.loading && self.asked.is_none_or(|t| t.elapsed().as_secs() > 60) {
            self.load(ctx);
        }
    }

    fn load_files(&mut self, ctx: &Ctx) {
        let (Some(n), Some(gh)) = (self.number, ctx.github.handle().cloned()) else {
            return;
        };
        // Being read for this one. A read for another is replaced: its
        // answer, older than this ask, is dropped by the worker.
        if self.files_loading == Some(n) {
            return;
        }
        self.files_loading = Some(n);
        ctx.run(Job::new(FILES_LANE, "pr-files", move |_| gh.pull_request_files(n).map(|f| (n, f))).coalesced());
    }

    /// The viewer, as pull request `n`'s page knows them (else the
    /// account's login).
    fn viewer(&self, n: u32, ctx: &Ctx) -> Option<Person> {
        let d = self.details.get(&n).map(|l| &l.detail);
        let login = d.map(|d| d.viewer.clone()).filter(|v| !v.is_empty()).or_else(|| ctx.github.login.clone())?;
        // Their name, where the page has it.
        let name = d.and_then(|d| {
            let people = d.reviewers.iter().map(|r| &r.who).chain(std::iter::once(&d.summary.author));
            people.into_iter().find(|p| p.login == login).and_then(|p| p.name.clone())
        });
        Some(Person { login, name })
    }

    /// What actions here changed since the last call.
    pub fn take_patches(&mut self) -> Vec<(u32, Patch)> {
        std::mem::take(&mut self.patches)
    }

    /// What failed writes had laid over the page (`withdraw`).
    pub fn take_withdrawn(&mut self) -> Vec<(u32, Patch)> {
        std::mem::take(&mut self.withdrawn)
    }

    /// A write (`key`) shows at once: `p` laid over pull request `n` now,
    /// before GitHub answers, kept to be put back if it fails; and handed
    /// to `Pulls` (`take_patches`), which lays it over the reads that come
    /// before GitHub has it. The selection stays on what it was on.
    fn optimistic(&mut self, n: u32, key: String, p: Patch, ctx: &Ctx) {
        let Some(before) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return;
        };
        let stop = if Some(n) == self.number { self.stop_at(ctx) } else { None };
        self.patch(n, &p);
        let after = self.details.get(&n).map_or(0, |l| Arc::as_ptr(&l.detail) as usize);
        self.pending.push(Pending { n, key, patch: p.clone(), before, after });
        self.patches.push((n, p));
        self.keep_stop(stop, ctx);
    }

    /// The selection back on `stop` (found by what it is), the rows having
    /// changed; none when it is gone.
    fn keep_stop(&mut self, stop: Option<Stop>, ctx: &Ctx) {
        if let Some(s) = stop {
            self.stop = self.laid(ctx).and_then(|laid| laid.stops.iter().position(|(t, _)| t.same(&s)));
            self.inner = None;
        }
    }

    /// The write `key` on pull request `n` failed: what it showed goes. The
    /// detail from before it comes back while nothing has changed it
    /// since; else the comment it added is taken out, and the page is read
    /// again (a delete or an edit put back as GitHub has it).
    fn withdraw(&mut self, n: u32, key: &str, ctx: &Ctx) {
        let Some(i) = self.pending.iter().position(|p| p.n == n && p.key == key) else {
            return;
        };
        let p = self.pending.remove(i);
        // Not handed to `Pulls` yet: it never will be; else taken back.
        let queued = self.patches.len();
        self.patches.retain(|q| !(q.0 == n && q.1 == p.patch));
        if self.patches.len() == queued {
            self.withdrawn.push((n, p.patch.clone()));
        }
        let stop = if Some(n) == self.number { self.stop_at(ctx) } else { None };
        let mut read = false;
        if let Some(l) = self.details.get_mut(&n) {
            if Arc::as_ptr(&l.detail) as usize == p.after {
                l.detail = p.before;
            } else {
                let d = Arc::make_mut(&mut l.detail);
                match &p.patch {
                    Patch::Commented { who, body, .. } => {
                        let before = d.timeline.len();
                        d.timeline.retain(|i| !matches!(i, TimelineItem::Comment(c) if c.id.is_empty() && c.author.login == who.login && c.body == *body));
                        if d.timeline.len() < before {
                            d.summary.comments = d.summary.comments.saturating_sub(1);
                        }
                    }
                    Patch::Replied { thread, who, body, .. } => {
                        let threads = d.timeline.iter_mut().filter_map(|i| if let TimelineItem::Thread(t) = i { Some(t) } else { None }).chain(d.threads.iter_mut());
                        for t in threads.filter(|t| t.id == *thread) {
                            t.comments.retain(|c| !(c.id.is_empty() && c.author.login == who.login && c.body == *body));
                        }
                    }
                    _ => read = true,
                }
            }
            self.unsaved.insert(n);
            self.rev += 1;
        }
        // The writes made after it, laid again over what came back.
        let later: Vec<Patch> = self.pending.iter().filter(|q| q.n == n).map(|q| q.patch.clone()).collect();
        for q in &later {
            self.patch(n, q);
        }
        if read && Some(n) == self.number && !self.loading {
            self.load(ctx);
        }
        // A comment that comes back from a failed delete is selected again,
        // as it was when it was deleted.
        let stop = match (&p.patch, stop) {
            (Patch::Deleted(id), None) if Some(n) == self.number => self.detail().and_then(|d| find_comment(d, id)).map(|_| Stop::Comment { id: id.clone(), kind: None, thread: None }),
            (_, s) => s,
        };
        self.keep_stop(stop, ctx);
    }

    /// The text of a write that failed back in its composer, open again
    /// when its pull request shows and no other composer is open; else
    /// kept as the draft of what it was written to.
    fn reopen(&mut self, key: (u32, String), text: String, target: Target) {
        let cursor = text.len();
        self.drafts.insert(key.clone(), TextArea { text, cursor, ..TextArea::default() });
        if Some(key.0) == self.number && self.reply.is_none() {
            self.reply = Some(target);
            self.typing = true;
            self.merge_focus = false;
            self.rev += 1;
        }
    }

    /// The tag in the head of comment `id` (saying `body`) while a write
    /// of it is on its way: a new one "Sending…", an edit "Saving…".
    fn pending_tag(&self, id: &str, body: &str) -> Option<&'static str> {
        let n = self.number?;
        self.pending.iter().filter(|p| p.n == n).find_map(|p| match &p.patch {
            Patch::Commented { body: b, .. } | Patch::Replied { body: b, .. } if id.is_empty() && b == body => Some("Sending…"),
            Patch::Edited { id: e, .. } if e == id => Some("Saving…"),
            Patch::Body(_) if self.detail().is_some_and(|d| d.summary.id == id) => Some("Saving…"),
            _ => None,
        })
    }

    /// Lay `p` over the detail of `n` held, if it does not say so yet.
    pub fn patch(&mut self, n: u32, p: &Patch) {
        if let Some(l) = self.details.get_mut(&n)
            && !p.reflected(&l.detail)
        {
            p.detail(Arc::make_mut(&mut l.detail));
            self.unsaved.insert(n);
            self.rev += 1;
        }
    }

    /// A write answered (`touch`): the pull request shown is read again
    /// now and twice more shortly (GitHub may answer from before the
    /// write at first); files a viewed mark changed are read again when
    /// they show.
    pub fn touched(&mut self, t: &Touches, now: Instant, ctx: &Ctx) {
        let Some(n) = self.number else {
            return;
        };
        if t.pr {
            if !self.loading {
                self.load(ctx);
            }
            self.again = touch::RECHECKS.iter().map(|d| now + *d).collect();
        }
        if t.files {
            if self.tab == Tab::Files {
                // A read out from before the write: this one replaces it.
                self.files_loading = None;
                self.load_files(ctx);
            } else {
                self.files_stale.insert(n);
            }
        }
    }

    /// The window came back to the front: read again if read a while ago.
    pub fn back(&mut self, ctx: &Ctx) {
        if self.number.is_some() && !self.loading && self.asked.is_none_or(|t| t.elapsed().as_secs() > crate::gitpanel::BACK_AFTER) {
            self.load(ctx);
        }
    }

    pub fn editing(&self) -> bool {
        (self.reply.is_some() && self.typing) || self.asking.as_ref().is_some_and(|a| a.typing)
    }

    /// The draft's key: this pull request and the reply's target.
    fn draft_key(&self) -> Option<(u32, String)> {
        Some((self.number?, self.reply.as_ref()?.key()))
    }

    fn draft(&self) -> Option<&TextArea> {
        self.draft_key().and_then(|k| self.drafts.get(&k))
    }

    fn draft_mut(&mut self) -> Option<&mut TextArea> {
        let key = self.draft_key()?;
        Some(self.drafts.entry(key).or_default())
    }

    /// The reply being written is on its way.
    fn sending_this(&self) -> bool {
        self.draft_key().is_some_and(|k| self.sending.contains(&k))
    }

    fn merging_this(&self) -> bool {
        self.number.is_some_and(|n| self.merging.contains(&n))
    }

    /// Characters a row of the reply field holds: it wraps there (the
    /// interface font, 12.5 points, in the dock's padding).
    fn field_cols(ctx: &Ctx) -> super::textarea::Wrap {
        super::textarea::ui_wrap(ctx.width - 2.0 * 12.0, 12.5)
    }

    /// Rows of the reply field: its text's, wrapped, from 3 up to
    /// `FIELD_MAX`; past that it scrolls.
    fn field_rows(&self, ctx: &Ctx) -> usize {
        self.draft().map_or(1, |d| d.rows_wrapped(Self::field_cols(ctx))).clamp(FIELD_MIN, FIELD_MAX)
    }

    /// The box at the bottom: the reply being written, else the merge box
    /// of an open pull request.
    fn dock(&self, ctx: &Ctx) -> Option<Dock> {
        if let Some(t) = &self.reply {
            let rows = self.field_rows(ctx);
            let cols = Self::field_cols(ctx);
            let blank = self.draft().is_none_or(TextArea::is_blank);
            let n = self.number.unwrap_or_default();
            let title = match t {
                Target::Comment => format!("Comment on #{n}"),
                Target::Thread { who, path, .. } => format!("Reply to {who} on {}", path.rsplit('/').next().unwrap_or(path)),
                Target::Edit { kind: None, .. } => format!("Edit the description of #{n}"),
                Target::Edit { kind: Some(CommentKind::Review), .. } => "Edit your review's text".into(),
                Target::Edit { .. } => "Edit comment".into(),
                Target::Title => format!("Edit the title of #{n}"),
            };
            let editing = matches!(t, Target::Edit { .. } | Target::Title);
            let sending = self.sending_this();
            let label = match (sending, editing) {
                (true, true) => "Saving…",
                (true, false) => "Sending…",
                (false, true) => "Save",
                (false, false) => "Send",
            };
            // A title is never empty; a description may be.
            let blank = blank && !matches!(t, Target::Edit { kind: None, .. });
            let placeholder = match t {
                Target::Title => "The title",
                Target::Edit { .. } => "Edit the text",
                Target::Comment => "Leave a comment",
                Target::Thread { .. } => "Write a reply",
            };
            let field = FieldView {
                area: self.draft().map(|d| d.view_wrapped(rows, cols)).unwrap_or_else(|| TextArea::default().view_wrapped(rows, cols)),
                placeholder: placeholder.into(),
                focused: self.typing,
                rows,
                action: FIELD,
                button: Some(ActionView { button: ButtonView { disabled: blank || sending, ..button(label, Some("⌘↩"), ButtonKind::Primary) }, action: SEND }),
                note: None,
                hints: Vec::new(),
                mono: false,
            };
            let cancel = Some(ActionView { button: button("Cancel", None, ButtonKind::Ghost), action: CANCEL });
            return Some(Dock::Reply(ReplyView { title, field, cancel }));
        }
        let d = self.detail()?;
        // Merged or closed: one bar in its tone, nothing to open.
        let state = match d.summary.state {
            PrState::Merged => Some((Icon::Merge, Tone::Purple, "Merged.", format!("Merged into {}.", d.summary.base))),
            PrState::Closed => Some((Icon::Cross, Tone::Danger, "Closed.", "Closed without merging; reopen it from ⋯.".to_string())),
            _ => None,
        };
        if let Some((icon, tone, word, why)) = state {
            return Some(Dock::Merge(MergeView {
                state: Some((icon, tone, word.into())),
                message: vec![why],
                height: BAR_H,
                ..MergeView::default()
            }));
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let draft = d.summary.state == PrState::Draft;
        // Only the methods the repository allows; their actions keep their
        // place among the three. A draft has none to choose: it cannot be
        // merged.
        let methods: Vec<MethodView> = mb
            .methods
            .iter()
            .enumerate()
            .filter(|(_, m)| d.merge_methods.allows(m.method) && !draft)
            .map(|(k, m)| MethodView {
                label: m.method.label().into(),
                selected: m.method == chosen,
                available: m.available,
                reason: m.reason.as_ref().map(|r| format!("Off: {r}")),
                action: METHOD + k as u8,
            })
            .collect();
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        let merging = self.merging_this();
        let label = if merging { "Merging…".to_string() } else { chosen.label().to_string() };
        // Blocked: the button is there, dim and without its keys, the
        // reason beside it; ⌘↩ does nothing (`ask_merge`).
        let off = mb.blocked || !available || merging;
        let mut b = ButtonView { disabled: off, ..button(&label, (!off).then_some("⌘↩"), ButtonKind::Primary) };
        let mut message = if mb.message.is_empty() { "This branch can be merged.".to_string() } else { mb.message.clone() };
        let mut action = MERGE;
        let auto = auto_state(d, available);
        // The methods can be chosen when it can be merged, or GitHub can
        // merge it later (auto-merge offered or on).
        let live = !mb.blocked || auto.is_some();
        // Blocked by what is still to come (checks, reviews): GitHub can
        // merge it then, when auto-merge is on.
        match auto {
            Some(Auto::On(m)) => {
                message = format!("Auto-merge is on: GitHub merges it ({}) once it can. {message}", m.label().to_lowercase());
                let label = if self.autoing.is_some() { "Working…" } else { "Disable auto-merge" };
                b = ButtonView { disabled: !d.auto_merge.can_disable || self.autoing.is_some(), ..button(label, Some("⌘↩"), ButtonKind::Default) };
                action = AUTO;
            }
            Some(Auto::Off) if mb.blocked => {
                let label = if self.autoing.is_some() { "Working…" } else { "Enable auto-merge" };
                b = ButtonView { disabled: self.autoing.is_some(), ..button(label, Some("⌘↩"), ButtonKind::Primary) };
                action = AUTO;
            }
            _ => {}
        }
        if draft && !d.body_meta.can_update {
            message.push_str(" You can't change this pull request.");
        }
        // The sentence over the box's width (its button is under it),
        // after the word that leads its first line (as `ui::git::pr`
        // draws it).
        let word = if draft {
            "Draft."
        } else if mb.blocked {
            "Blocked."
        } else if mb.ready {
            "Ready."
        } else {
            "Can merge."
        };
        let room = (ctx.width - 2.0 * 12.0 - 25.0).max(120.0);
        let mut lines: Vec<String> = wrap_plain(&format!("{word} {message}"), 12.5, room);
        if let Some(first) = lines.first_mut() {
            *first = first.trim_start_matches(word).trim_start().to_string();
        }
        // A draft cannot be merged: its bar says so, in its own tone, with
        // Ready for review (it asks first) as its one button, the primary
        // one; no merge button and no ⌘↩ merge.
        let state = draft.then(|| (Icon::PullRequest, Tone::Dim, "Draft.".to_string()));
        if draft {
            let off = !d.body_meta.can_update || self.changing.is_some();
            b = ButtonView { disabled: off, ..button("Ready for review", None, ButtonKind::Primary) };
            action = READY;
        }
        // The method is named on its segment above the open box's button:
        // the button says only what it does.
        let open_label = (action == MERGE && !merging).then(|| "Merge".to_string());
        // A draft's message says it cannot be merged: no line above it.
        let note = (!draft && methods.is_empty()).then(|| "No merge method is allowed in this repository.".to_string());
        let open = self.merge_focus;
        Some(Dock::Merge(MergeView {
            height: if open { MergeView::height_for(lines.len(), !methods.is_empty(), note.is_some()) } else { BAR_H },
            methods,
            blocked: mb.blocked,
            ready: mb.ready,
            state,
            live: live && !draft,
            message: lines,
            button: ActionView { button: b, action },
            open_label,
            note,
            open,
            expand: EXPAND,
            focused: self.merge_focus,
        }))
    }

    /// The rows' room: the body less the banner and the dock.
    fn room(&self, ctx: &Ctx, banner: bool) -> f32 {
        let dock = self.dock(ctx).map_or(0.0, |d| d.height() + GAP);
        (ctx.room - dock - if banner { BANNER_H + GAP } else { 0.0 }).max(0.0)
    }

    /// Why the last key, click or write on this pull request did nothing,
    /// over the page for a moment (`ScreenView::notice`).
    fn notice(&self) -> Option<BannerView> {
        self.failed.as_ref().filter(|f| Some(f.0) == self.number).map(|(_, strong, why)| BannerView { strong: strong.clone(), text: why.clone(), action: None })
    }

    /// A key or a click came: the notice goes.
    pub fn dismiss(&mut self) {
        self.clear_failed();
    }

    fn banner(&self, ctx: &Ctx) -> Option<BannerView> {
        let loaded = self.number.and_then(|n| self.details.get(&n))?;
        match &self.error {
            Some(Error::Offline(_) | Error::TimedOut) => {
                let age = super::shared::ago(super::shared::age(loaded.at, ctx.now));
                Some(screen::offline("this pull request", if age == "just now" { "a moment ago" } else { &age }))
            }
            Some(Error::RateLimited(m)) => Some(BannerView { strong: "Rate limited.".into(), text: m.clone(), action: Some(button("Retry", Some("r"), ButtonKind::Default)) }),
            Some(e) => Some(BannerView { strong: "Not updated.".into(), text: e.to_string(), action: None }),
            None => None,
        }
    }

    /// The whole page, laid out for a body `ctx.width` wide.
    fn lay_out(&self, d: &PullRequestDetail, ctx: &Ctx) -> Laid {
        let w = ctx.width;
        let mono = ctx.mono;
        let pr = &d.summary;
        // Folds are kept by the number the page is open at (`act`).
        let n = self.number.unwrap_or(pr.number);
        let folds = self.folds.iter().filter(|((m, _, _), _)| *m == n).map(|((_, k, f), v)| ((k.clone(), *f), *v)).collect();
        let unhidden = self.unhidden.iter().filter(|(m, _)| *m == n).map(|(_, k)| k.clone()).collect();
        let mut st = Stack { folds, unhidden, ..Stack::default() };
        let mut stops: Vec<(Stop, usize)> = Vec::new();
        let top = PullKind::Top {
            back: ActionView { button: ButtonView { icon: None, ..button("← Pull requests", Some("Esc"), ButtonKind::Ghost) }, action: BACK },
            buttons: vec![
                ActionView { button: button("Review", Some("⇧R"), ButtonKind::Default), action: REVIEW },
                ActionView { button: button("Checkout", Some("c"), ButtonKind::Default), action: CHECKOUT },
                ActionView { button: ButtonView { icon: Some(Icon::Repo), ..button("GitHub", Some("o"), ButtonKind::Default) }, action: GITHUB },
                // Read it again from GitHub (⌃R); while it reads, it is dim,
                // as wide as ever: the buttons keep their keycaps and place.
                if self.loading {
                    ActionView { button: ButtonView { disabled: true, ..button("↻", None, ButtonKind::Default) }, action: REFRESH }
                } else {
                    ActionView { button: button("↻", None, ButtonKind::Default), action: REFRESH }
                },
                ActionView { button: button("⋯", None, if self.menu.is_some() { ButtonKind::Primary } else { ButtonKind::Default }), action: MORE },
            ],
        };
        st.push(PullRow { height: 28.0, kind: top, ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        // The title, its number after its last line.
        let number = format!("#{}", pr.number);
        let lines = wrap_plain(&pr.title, 18.0 * 1.04, (w - markdown::width(&number, 15.0, Some(mono)) - 8.0).max(80.0));
        let n = lines.len();
        for (k, line) in lines.into_iter().enumerate() {
            st.push(PullRow { height: 24.0, kind: PullKind::Title { text: line, number: (k + 1 == n).then(|| number.clone()) }, ..PullRow::default() });
        }
        st.space(8.0, None, Rail::None);
        let (icon, tone) = state_icon(pr.state);
        let chip = ChipView {
            text: pr.state.label()[..1].to_uppercase() + &pr.state.label()[1..],
            // In the state's own colour (`state_icon`): a selected chip is
            // mint whatever its tone, which made a closed one green.
            style: if pr.state == PrState::Draft { ChipStyle::Dashed } else { ChipStyle::Word },
            icon: Some(icon),
            tone,
            ..ChipView::default()
        };
        let who = if pr.viewer_is_author { "you".to_string() } else { pr.author.display_name().to_string() };
        let commits = if d.commit_count == 1 { "1 commit".to_string() } else { format!("{} commits", d.commit_count) };
        let verb = match (pr.state, pr.viewer_is_author) {
            (PrState::Merged, _) => "merged",
            (PrState::Closed, _) => "wanted to merge",
            (_, true) => "want to merge",
            _ => "wants to merge",
        };
        let text = vec![
            Span::plain(&format!("{who} {verb} {commits} into ")).tone(Tone::Text2),
            Span::mono(&pr.base).tone(Tone::Blue),
            Span::plain(" from ").tone(Tone::Text2),
            Span::mono(&pr.head).tone(Tone::Blue),
        ];
        st.push(PullRow { height: 22.0, kind: PullKind::State { chip, avatar: pr.author.display_name().into(), text }, ..PullRow::default() });
        st.space(12.0, None, Rail::None);
        let counts = d.tab_counts();
        let tabs = Tab::ALL
            .iter()
            .enumerate()
            .map(|(k, &t)| {
                let count = match t {
                    Tab::Conversation => Some(counts.conversation),
                    Tab::Commits => Some(counts.commits),
                    Tab::Checks => Some(counts.checks),
                    Tab::Files => Some(counts.files),
                };
                (t.label().to_string(), count, t == self.tab, TAB + k as u8)
            })
            .collect();
        st.push(PullRow { height: 32.0, kind: PullKind::Tabs(tabs), ..PullRow::default() });
        let head = st.y;
        st.space(12.0, None, Rail::None);
        let card_w = w - 24.0;
        match self.tab {
            Tab::Conversation => {
                // The description, under who opened it, with its
                // reactions and Edit; an empty one only where it can be
                // written.
                if !d.body.trim().is_empty() || d.body_meta.can_update {
                    let k = stops.len();
                    stops.push((Stop::Comment { id: pr.id.clone(), kind: None, thread: None }, st.rows.len()));
                    let mut text = said(d, &pr.author, false, "opened this", Tone::Dim);
                    // The author is the one opening it: no tag for that.
                    text.retain(|s| s.text != " author");
                    let head = (pr.author.display_name().to_string(), text, edited_age(&d.body_meta, short_age(pr.created_at, ctx.now)));
                    if d.body.trim().is_empty() {
                        // Nothing to render: the box says so, dim.
                        st.in_box(k, item_hit(k), |st| {
                            let (avatar, text, age) = head;
                            let controls = self.head_controls(k, &pr.id, &d.body_meta);
                            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, kind: PullKind::Event { avatar: Some(avatar), text, age, controls }, ..PullRow::default() });
                            st.space(CARD_PAD, Some(CardPart::Middle), Rail::None);
                            st.text(&[Span::plain("No description provided.").tone(Tone::Dim)], card_w, mono, 0.0, Some(CardPart::Middle), Rail::None, false);
                            self.reaction_rows(st, k, &pr.id, &d.body_meta, (0.0, Some(CardPart::Middle), Rail::None));
                            st.space(CARD_PAD, Some(CardPart::Bottom), Rail::None);
                        });
                    } else {
                        self.comment_box(&mut st, k, head, (&d.body, None, &pr.id), &d.body_meta, (w, mono), Rail::None);
                    }
                    st.space(SECTION_GAP, None, Rail::None);
                }
                if !d.checks.is_empty() {
                    self.checks_card(d, &mut st, &mut stops, false);
                    st.space(SECTION_GAP, None, Rail::None);
                }
                let asks = d.viewer_can_triage && d.summary.state.is_open();
                if !d.reviewers.is_empty() || !d.labels.is_empty() || asks {
                    // One compact summary, as GitHub's sidebar: reviewers a
                    // list, a row each, no room between them; a reviewer's
                    // controls are at the right of its row, shown while it is
                    // selected or under the pointer.
                    st.space(8.0, Some(CardPart::Top), Rail::None);
                    for (i, r) in d.reviewers.iter().enumerate() {
                        let (icon, tone) = review_icon(r.state);
                        let item = FieldItem::Person { name: r.who.display_name().into(), icon, tone, word: r.state.label().into() };
                        let label = (i == 0).then(|| "Reviewers".to_string());
                        let hit = if r.handle.is_empty() {
                            None
                        } else {
                            stops.push((Stop::Reviewer(r.handle.clone()), st.rows.len()));
                            item_hit(stops.len() - 1)
                        };
                        let mut controls = Vec::new();
                        if let (true, Some(_)) = (asks, hit) {
                            let k = stops.len() - 1;
                            let busy = self.requesting.contains(&r.handle);
                            if r.requested {
                                controls.push(ItemControl::Button { button: ButtonView { disabled: busy, ..button("Remove request", None, ButtonKind::Ghost) }, hit: item_code(k, C_UNREQUEST) });
                            } else if r.state != ReviewState::Pending {
                                let label = if busy { "Requesting…" } else { "Re-request review" };
                                controls.push(ItemControl::Button { button: ButtonView { disabled: busy, ..button(label, None, ButtonKind::Ghost) }, hit: item_code(k, C_REREQUEST) });
                            }
                        }
                        st.push(PullRow { height: FIELD_ROW, card: Some(CardPart::Middle), hit, kind: PullKind::Field { label, items: vec![item], controls }, ..PullRow::default() });
                    }
                    if asks {
                        if !d.reviewers.is_empty() {
                            st.space(4.0, Some(CardPart::Middle), Rail::None);
                        }
                        self.ask_rows(&mut st);
                    }
                    if !d.labels.is_empty() {
                        if !d.reviewers.is_empty() || asks {
                            st.space(6.0, Some(CardPart::Middle), Rail::None);
                        }
                        let items = d.labels.iter().map(|l| FieldItem::Label { name: l.name.clone(), tone: label_tone(&l.color) }).collect();
                        st.push(PullRow { height: FIELD_ROW, card: Some(CardPart::Middle), kind: PullKind::Field { label: Some("Labels".into()), items, controls: Vec::new() }, ..PullRow::default() });
                    }
                    st.space(8.0, Some(CardPart::Bottom), Rail::None);
                    st.space(16.0, None, Rail::None);
                }
                self.timeline(d, ctx, &mut st, &mut stops);
                // Room for a new comment, as GitHub ends the conversation;
                // not while the composer for one is open under it.
                if !matches!(self.reply, Some(Target::Comment)) {
                    st.space(12.0, None, Rail::None);
                    let b = ActionView { button: button("Write a comment", Some("r"), ButtonKind::Primary), action: COMPOSE };
                    let kind = PullKind::Note { icon: Icon::Comment, tone: Tone::Text2, text: "Add to the conversation".into(), button: Some(b) };
                    st.push(PullRow { height: 32.0, kind, ..PullRow::default() });
                }
            }
            Tab::Commits => {
                // The checks ran on the head commit: its mark.
                let head_ci = if d.checks.iter().any(|c| c.state == CheckState::Failed) {
                    Some(Tone::Danger)
                } else if d.checks.iter().any(|c| c.state == CheckState::Pending) {
                    Some(Tone::Amber)
                } else if d.checks.iter().any(|c| c.state == CheckState::Passed) {
                    Some(Tone::Mint)
                } else {
                    None
                };
                let last = d.commits.len().saturating_sub(1);
                for (i, c) in d.commits.iter().enumerate() {
                    stops.push((Stop::Commit(c.sha.clone()), st.rows.len()));
                    let ci = if i == last && (d.head_sha.is_empty() || d.head_sha == c.sha) { head_ci } else { None };
                    let kind = PullKind::Commit { sha: short_sha(&c.sha).to_string(), subject: c.subject.clone(), age: Some(short_age(c.time, ctx.now)), avatar: Some(c.author.display_name().to_string()), ci };
                    let hit = item_hit(stops.len() - 1);
                    st.push(PullRow { height: 28.0, hit, kind, ..PullRow::default() });
                }
                if d.commits.is_empty() {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Commit, Tone::Dim, "No commits."), ..PullRow::default() });
                }
            }
            Tab::Checks => {
                if d.checks.is_empty() {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Check, Tone::Dim, "No checks ran on the last commit."), ..PullRow::default() });
                } else {
                    self.checks_card(d, &mut st, &mut stops, true);
                }
            }
            Tab::Files => match (self.number.and_then(|n| self.files.get(&n)), self.files_error.as_ref().filter(|e| Some(e.0) == self.number).map(|e| &e.1)) {
                (Some(files), _) => {
                    for f in &files.files {
                        stops.push((Stop::File(f.path.clone()), st.rows.len()));
                        let status = Status::of(f.status);
                        let kind = PullKind::File { letter: status.letter().into(), tone: status.tone(), path: f.path.clone(), added: f.additions, removed: f.deletions };
                        let hit = item_hit(stops.len() - 1);
                        st.push(PullRow { height: 28.0, hit, kind, ..PullRow::default() });
                    }
                }
                (None, Some(e)) => {
                    let retry = ActionView { button: button("Retry", None, ButtonKind::Default), action: RETRY };
                    st.push(PullRow { height: 28.0, kind: PullKind::Note { icon: Icon::Warning, tone: Tone::Danger, text: e.to_string(), button: Some(retry) }, ..PullRow::default() });
                }
                (None, None) => {
                    st.push(PullRow { height: 28.0, kind: note(Icon::Clock, Tone::Dim, "Reading the changed files…"), ..PullRow::default() });
                }
            },
        }
        #[cfg(test)]
        LAYOUTS.with(|n| n.set(n.get() + 1));
        // Room under the last row, so it scrolls clear of the dock.
        let height = st.y + SECTION_GAP;
        Laid { rows: st.rows, height, head, stops, inner: st.inner, anchors: st.anchors }
    }

    /// The checks' card. On the Checks tab (`all`) every check, grouped
    /// failing, pending, passed, skipped; on the Conversation the failing,
    /// pending and required ones (the required failing first), then "Show
    /// all N checks". Log and Re-run show on the selected check only; that
    /// re-running takes write access is said once, in the card's head.
    fn checks_card(&self, d: &PullRequestDetail, st: &mut Stack, stops: &mut Vec<(Stop, usize)>, all: bool) {
        let rank = |c: &Check| match c.state {
            CheckState::Failed => 0,
            CheckState::Pending => 1,
            CheckState::Passed => 2,
            CheckState::Cancelled => 3,
            CheckState::Skipped => 4,
        };
        let mut shown: Vec<&Check> = d.checks.iter().collect();
        // Required ones first within each group; the order GitHub gave
        // otherwise (the sort is stable).
        shown.sort_by_key(|c| (rank(c), !c.required));
        // A few checks are listed, whatever they say: "2 passed" with
        // nothing under it would hide them behind "Show all".
        let every = all || self.all_checks || d.checks.len() <= FEW_CHECKS;
        if !every {
            shown.retain(|c| matches!(c.state, CheckState::Failed | CheckState::Pending) || c.required);
        }
        let writable = d.viewer_can_push;
        let any_run = d.checks.iter().any(|c| c.state == CheckState::Failed && c.run.is_some());
        let mut note = d.checks_line();
        if any_run && !writable {
            note.push_str(" · re-running takes write access");
        }
        st.space(8.0, Some(CardPart::Top), Rail::None);
        st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), kind: PullKind::Heading { title: "Checks".into(), note }, ..PullRow::default() });
        // On the Checks tab, by workflow (or app) when there are several:
        // a head row each, with how many passed, failed and run; the groups
        // with a failing check first, open; those that passed folded.
        let mut groups: Vec<(String, Vec<&Check>)> = Vec::new();
        for c in &shown {
            let g = group_of(c);
            match groups.iter_mut().find(|(n, _)| *n == g) {
                Some((_, v)) => v.push(c),
                None => groups.push((g, vec![c])),
            }
        }
        let grouped = all && groups.len() > 1;
        if grouped {
            groups.sort_by_key(|(_, v)| v.iter().map(|c| rank(c)).min().unwrap_or(9));
        } else {
            groups = vec![(String::new(), shown)];
        }
        for (g, shown) in groups {
            if grouped {
                let count = |s: CheckState| shown.iter().filter(|c| c.state == s).count();
                let open = self.group_open(d, &g);
                let counts: Vec<String> = [(CheckState::Passed, "✓"), (CheckState::Failed, "✗"), (CheckState::Pending, "●")].iter().filter(|&&(s, _)| count(s) > 0).map(|&(s, m)| format!("{m} {}", count(s))).collect();
                stops.push((Stop::CheckGroup(g.clone()), st.rows.len()));
                let title = format!("{} {g}", if open { "▾" } else { "▸" });
                st.push(PullRow { height: 30.0, card: Some(CardPart::Middle), hit: item_hit(stops.len() - 1), kind: PullKind::Heading { title, note: counts.join("  ") }, ..PullRow::default() });
                if !open {
                    continue;
                }
            }
            for c in shown {
                let (icon, tone) = check_icon(c.state);
                stops.push((Stop::Check { name: c.name.clone(), url: c.url.clone() }, st.rows.len()));
                let k = stops.len() - 1;
                let hit = item_hit(k);
                // As GitHub names it: "CI / Build NyX.app".
                let name = match &c.workflow {
                    Some(w) if !w.is_empty() && *w != c.name => format!("{w} / {}", c.name),
                    _ => c.name.clone(),
                };
                // A failed Actions job: its log, and its run again, inline.
                let mut controls = Vec::new();
                let mut shown_log = false;
                if let Some(run) = c.run.filter(|_| c.state == CheckState::Failed) {
                    let working = self.rerunning.contains(&run.run_id);
                    shown_log = self.log.as_ref().is_some_and(|l| l.number == d.summary.number && l.job == run.job_id);
                    let small = |label: &str, key: &str, kind: ButtonKind, off: bool| ButtonView { disabled: off, ..button(label, Some(key), kind) };
                    if run.job_id != 0 {
                        controls.push(ItemControl::Button { button: small(if shown_log { "Hide log" } else { "Log" }, "l", ButtonKind::Default, false), hit: item_code(k, if shown_log { C_UNLOG } else { C_LOG }) });
                    }
                    controls.push(ItemControl::Button { button: small(if working { "Re-running…" } else { "Re-run failed" }, "u", ButtonKind::Default, !writable || working), hit: item_code(k, C_RERUN_FAILED) });
                    controls.push(ItemControl::Button { button: small("Re-run all", "⇧U", ButtonKind::Default, !writable || working), hit: item_code(k, C_RERUN) });
                }
                let kind = PullKind::Check { icon, tone, name, required: c.required, word: c.state.label().into(), note: check_note(c), details: c.url.is_some(), controls };
                st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), hit, kind, ..PullRow::default() });
                if shown_log {
                    self.log_rows(st);
                }
            }
        }
        if !all && d.checks.len() > FEW_CHECKS {
            // As many as the tab says; GitHub gives the first 100 of more.
            let (read, total) = (d.checks.len(), d.tab_counts().checks as usize);
            let label = match () {
                _ if self.all_checks => "Show fewer checks".to_string(),
                _ if total > read => format!("Show all {read} of {total} checks"),
                _ => format!("Show all {read} checks"),
            };
            stops.push((Stop::AllChecks, st.rows.len()));
            let kind = PullKind::Text { spans: vec![Span::plain(&label).tone(Tone::Blue)], size: 12.5, bold: false };
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), hit: item_hit(stops.len() - 1), kind, ..PullRow::default() });
        }
        st.space(8.0, Some(CardPart::Bottom), Rail::None);
    }

    /// The log of the failed job shown, under its check.
    fn log_rows(&self, st: &mut Stack) {
        let log = self.log.as_ref().and_then(|l| l.lines.as_ref());
        let say = |st: &mut Stack, icon, tone, text: String| {
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), kind: note(icon, tone, &text), ..PullRow::default() });
        };
        match log {
            None => say(st, Icon::Clock, Tone::Dim, "Reading the log…".into()),
            Some(Err(e)) => say(st, Icon::Warning, Tone::Danger, format!("{e} The log is on GitHub (↩).")),
            Some(Ok((lines, earlier, cut))) => {
                if *earlier > 0 || *cut {
                    say(st, Icon::Comment, Tone::Dim, format!("The last {} lines; the whole log is on GitHub (↩).", lines.len()));
                }
                if lines.is_empty() {
                    say(st, Icon::Comment, Tone::Dim, "No failed step logged. Its page is on GitHub (↩).".into());
                }
                let last = lines.len().saturating_sub(1);
                for (i, line) in lines.iter().enumerate() {
                    let kind = PullKind::Code { number: String::new(), text: line.clone(), kind: Kind::Context, lit: false, first: i == 0, last: i == last };
                    st.push(PullRow { height: 18.0, card: Some(CardPart::Middle), kind, ..PullRow::default() });
                }
            }
        }
    }

    /// The conversation, a rail down its left: each comment and review
    /// with a text a box (a head strip: avatar, author, its tag, what it
    /// did in its tone, its age; the body padded under it; its reactions),
    /// each review thread a box (its place, the code, its comments, Reply
    /// and Resolve); pushes, reviews with no text and the like single dim
    /// lines on the rail.
    fn timeline(&self, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let name = |p: &nyx_git::github::Person| if p.login == d.viewer { "you".to_string() } else { p.display_name().to_string() };
        let line = |avatar: Option<String>, text: Vec<Span>, age: String, rail: Rail| PullRow {
            height: 28.0,
            rail,
            kind: PullKind::Event { avatar, text, age, controls: Vec::new() },
            ..PullRow::default()
        };
        let n = d.timeline.len();
        for (k, item) in d.timeline.iter().enumerate() {
            let age = short_age(item.time(), ctx.now);
            match item {
                TimelineItem::Commits { author, commits } => {
                    let what = if commits.len() == 1 { "1 commit".to_string() } else { format!("{} commits", commits.len()) };
                    st.push(line(None, vec![Span::plain(&format!("{} pushed {what}", name(author))).tone(Tone::Dim)], age, Rail::Dot(Icon::Commit, Tone::Dim)));
                    for c in commits {
                        let kind = PullKind::Commit { sha: short_sha(&c.sha).to_string(), subject: c.subject.clone(), age: None, avatar: None, ci: None };
                        st.push(PullRow { height: 22.0, rail: Rail::Line, kind, ..PullRow::default() });
                    }
                }
                TimelineItem::Review(r) => {
                    let (icon, tone) = review_icon(r.state);
                    let verb = match r.state {
                        ReviewState::Approved => "approved",
                        ReviewState::ChangesRequested => "requested changes",
                        ReviewState::Dismissed => "reviewed (dismissed)",
                        ReviewState::Pending => "started a review",
                        ReviewState::Commented => "reviewed",
                    };
                    let has_body = !r.body.trim().is_empty() || r.minimized.is_some();
                    let text = said(d, &r.author, r.bot, verb, tone);
                    if has_body {
                        let k = stops.len();
                        if let Some(a) = anchor(&r.url) {
                            st.anchors.push((a, k));
                        }
                        stops.push((Stop::Comment { id: r.id.clone(), kind: Some(CommentKind::Review), thread: None }, st.rows.len()));
                        let head = (r.author.display_name().to_string(), text, edited_age(&r.meta, age));
                        self.comment_box(st, k, head, (&r.body, r.minimized.as_deref(), &r.id), &r.meta, (w, ctx.mono), Rail::Dot(icon, tone));
                    } else {
                        st.push(line(Some(r.author.display_name().into()), text, age, Rail::Dot(icon, tone)));
                    }
                    // Its comments on the code, even when every one is
                    // resolved (and so folded below), so they are seen.
                    if let Some(said) = review_threads_line(d, &r.id) {
                        st.space(4.0, None, Rail::Line);
                        st.push(PullRow { height: 20.0, rail: Rail::Line, kind: PullKind::Text { spans: vec![Span::plain(&said).tone(Tone::Dim)], size: 12.5, bold: false }, ..PullRow::default() });
                    }
                }
                TimelineItem::Comment(c) => {
                    let k = stops.len();
                    if let Some(a) = anchor(&c.url) {
                        st.anchors.push((a, k));
                    }
                    stops.push((Stop::Comment { id: c.id.clone(), kind: Some(CommentKind::Issue), thread: None }, st.rows.len()));
                    let head = (c.author.display_name().to_string(), said(d, &c.author, c.bot, "commented", Tone::Dim), edited_age(&c.meta, age));
                    self.comment_box(st, k, head, (&c.body, c.minimized.as_deref(), &c.id), &c.meta, (w, ctx.mono), Rail::Dot(Icon::Comment, Tone::Text2));
                }
                TimelineItem::Thread(t) => self.thread(t, d, ctx, st, stops),
                // Entries between the first hundred and the last hundred.
                TimelineItem::Gap(gap) => {
                    let text = if *gap == 1 { "1 more entry is on GitHub (o).".to_string() } else { format!("{gap} more entries are on GitHub (o).") };
                    st.push(line(None, vec![Span::plain(&text).tone(Tone::Dim)], String::new(), Rail::Dot(Icon::Clock, Tone::Dim)));
                }
            }
            // Room under the item; the rail goes on to the next.
            st.space(16.0, None, if k + 1 < n { Rail::Line } else { Rail::Blank });
        }
    }

    /// Comment `k`'s box, `width` wide beside the rail (or the page's
    /// width with no rail): its head strip (`head`: avatar's name, what it
    /// says, age) with Quote reply, Edit and Delete at its right while it
    /// is selected or under the pointer; its body padded 12 pt; then its
    /// reactions, with the add-reaction button, from the body's left.
    #[allow(clippy::type_complexity)]
    #[allow(clippy::too_many_arguments)]
    fn comment_box(&self, st: &mut Stack, k: usize, head: (String, Vec<Span>, String), body: (&str, Option<&str>, &str), meta: &CommentMeta, (width, mono): (f32, f32), rail: Rail) {
        let (avatar, text, age) = head;
        let (md, minimized, id) = body;
        let line = if rail == Rail::None { Rail::None } else { Rail::Line };
        let inner = width - 2.0 * CARD_PAD;
        st.in_box(k, item_hit(k), |st| {
            // On its way to GitHub: said in place of its age, no controls.
            let (age, controls) = match self.pending_tag(id, md) {
                Some(tag) => (tag.to_string(), Vec::new()),
                None => (age, self.head_controls(k, id, meta)),
            };
            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, rail, kind: PullKind::Event { avatar: Some(avatar), text, age, controls }, ..PullRow::default() });
            st.space(CARD_PAD, Some(CardPart::Middle), line);
            st.body(md, minimized, id, Some(k), inner, mono, 0.0, Some(CardPart::Middle), line);
            self.reaction_rows(st, k, id, meta, (0.0, Some(CardPart::Middle), line));
            st.space(CARD_PAD, Some(CardPart::Bottom), line);
        });
    }

    fn thread(&self, t: &ReviewThread, d: &PullRequestDetail, ctx: &Ctx, st: &mut Stack, stops: &mut Vec<(Stop, usize)>) {
        let w = ctx.width - RAIL_W;
        let who = t.comments.first().map(|c| c.author.display_name().to_string()).unwrap_or_default();
        let tk = stops.len();
        let folded = self.folded(t);
        // A link to a comment of a folded thread goes to the thread.
        if folded {
            st.anchors.extend(t.comments.iter().filter_map(|c| anchor(&c.url)).map(|a| (a, tk)));
        }
        stops.push((Stop::Thread { id: t.id.clone(), resolved: t.resolved, who, path: t.path.clone() }, st.rows.len()));
        let hit = item_hit(stops.len() - 1);
        // The code shown is the hunk of the thread's own time, ending at its
        // original line: a thread the code moved under says that line, so
        // the label and the numbers of the code shown agree.
        let moved = t.original_line.is_some() && t.line != t.original_line;
        let line = match (t.start_line, t.line.or(t.original_line)) {
            _ if moved => format!(" · originally line {}", t.original_line.unwrap_or_default()),
            (Some(a), Some(b)) if a != b => format!(":{a}–{b}"),
            (_, Some(l)) => format!(":{l}"),
            _ => String::new(),
        };
        let mut chips = Vec::new();
        if t.resolved {
            chips.push(ChipView { text: "Resolved".into(), tone: Tone::Mint, ..ChipView::default() });
        }
        if t.outdated {
            chips.push(ChipView { text: "Outdated".into(), tone: Tone::Dim, ..ChipView::default() });
        }
        let tone = if t.resolved { Tone::Dim } else { Tone::Text2 };
        let resolving = self.resolving.contains(&t.id);
        let can_resolve = d.viewer_can_push || d.summary.viewer_is_author;
        // The thread's buttons, all of one style.
        let resolve_button = |label: &str| {
            let label = if resolving { "Working…" } else { label };
            let b = ButtonView { disabled: resolving || !can_resolve, ..button(label, Some("x"), ButtonKind::Default) };
            ItemControl::Button { button: b, hit: item_code(tk, C_RESOLVE) }
        };
        // Show / Hide of a resolved or outdated thread (also ↩, Space or a
        // click on its place).
        let fold = Self::foldable(t).then(|| {
            let label = if folded { "Show".to_string() } else { "Hide".to_string() };
            ItemControl::Button { button: button(&label, Some("↩"), ButtonKind::Default), hit: item_code(tk, C_FOLD) }
        });
        // Folded, like GitHub folds it: one line, with how many comments it
        // holds and who began it, so it is seen there is something to open;
        // Show and Unresolve at its right while selected or pointed at.
        if folded {
            let n = t.comments.len();
            let first = t.comments.first().map(|c| if c.author.login == d.viewer { "you".to_string() } else { c.author.display_name().to_string() }).unwrap_or_default();
            let note = format!("{n} comment{} · {first}", if n == 1 { "" } else { "s" });
            let mut controls: Vec<ItemControl> = fold.into_iter().collect();
            if t.resolved {
                controls.push(resolve_button("Unresolve"));
            }
            let kind = PullKind::Place { path: t.path.clone(), line, chips, folded: true, note, controls };
            st.push(PullRow { height: 28.0, rail: Rail::Dot(Icon::Comment, tone), hit, kind, ..PullRow::default() });
            return;
        }
        let inner = w - 2.0 * CARD_PAD;
        st.in_box(tk, hit, |st| {
            let kind = PullKind::Place { path: t.path.clone(), line, chips, folded: false, note: String::new(), controls: Vec::new() };
            st.push(PullRow { height: BOX_HEAD, card: Some(CardPart::Top), fill: Fill::Strip, rail: Rail::Dot(Icon::Comment, tone), kind, ..PullRow::default() });
            if !t.context.is_empty() {
                st.space(CARD_PAD, Some(CardPart::Middle), Rail::Line);
                let n = t.context.len();
                // The lines a multi-line thread is on, lit: all of its range.
                let range = match (t.start_line, t.line.or(t.original_line)) {
                    _ if moved => None,
                    (Some(a), Some(b)) if a != b => Some((a.min(b), a.max(b))),
                    _ => None,
                };
                for (k, l) in t.context.iter().enumerate() {
                    let at = l.new_line.or(l.old_line).unwrap_or(0);
                    let kind = match l.kind {
                        LineKind::Added => Kind::Added,
                        LineKind::Removed => Kind::Removed,
                        LineKind::Context => Kind::Context,
                    };
                    let lit = range.is_some_and(|(a, b)| (a..=b).contains(&at));
                    let number = l.new_line.or(l.old_line).map(|n| n.to_string()).unwrap_or_default();
                    let code = PullKind::Code { number, text: l.text.replace('\t', "    "), kind, lit, first: k == 0, last: k + 1 == n };
                    st.push(PullRow { height: 20.0, card: Some(CardPart::Middle), rail: Rail::Line, kind: code, ..PullRow::default() });
                }
            }
            for (i, c) in t.comments.iter().enumerate() {
                st.space(if i == 0 { CARD_PAD } else { 8.0 }, Some(CardPart::Middle), Rail::Line);
                let k = stops.len();
                if let Some(a) = anchor(&c.url) {
                    st.anchors.push((a, k));
                }
                stops.push((Stop::Comment { id: c.id.clone(), kind: Some(CommentKind::ReviewComment), thread: Some(t.id.clone()) }, st.rows.len()));
                // Each comment selects as its own, in the thread's box.
                st.in_box(k, item_hit(k), |st| {
                    let text = said(d, &c.author, c.bot, "", Tone::Dim);
                    let (age, controls) = match self.pending_tag(&c.id, &c.body) {
                        Some(tag) => (tag.to_string(), Vec::new()),
                        None => (edited_age(&c.meta, short_age(c.created_at, ctx.now)), self.head_controls(k, &c.id, &c.meta)),
                    };
                    let kind = PullKind::Event { avatar: Some(c.author.display_name().into()), text, age, controls };
                    st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), rail: Rail::Line, kind, ..PullRow::default() });
                    st.body(&c.body, c.minimized.as_deref(), &c.id, Some(k), inner - 24.0, ctx.mono, 24.0, Some(CardPart::Middle), Rail::Line);
                    self.reaction_rows(st, k, &c.id, &c.meta, (24.0, Some(CardPart::Middle), Rail::Line));
                });
            }
            // Reply and resolve, as GitHub ends a thread.
            st.space(8.0, Some(CardPart::Middle), Rail::Line);
            let reply = ItemControl::Button { button: button("Reply…", Some("r"), ButtonKind::Default), hit: item_code(tk, C_REPLY) };
            let mut right: Vec<ItemControl> = fold.into_iter().collect();
            right.push(reply);
            right.push(resolve_button(if t.resolved { "Unresolve" } else { "Resolve conversation" }));
            st.push(PullRow { height: 28.0, card: Some(CardPart::Middle), rail: Rail::Line, kind: PullKind::Controls { left: Vec::new(), right }, ..PullRow::default() });
            st.space(CARD_PAD, Some(CardPart::Bottom), Rail::Line);
        });
    }
    /// Request a review; its picker opens over the page, under it.
    fn ask_rows(&self, st: &mut Stack) {
        let label = if self.asking.is_some() { "Close" } else { "Request a review" };
        let b = ItemControl::Button { button: button(label, Some("⇧A"), ButtonKind::Default), hit: ASK_CODE };
        st.push(PullRow { height: 30.0, card: Some(CardPart::Middle), kind: PullKind::Controls { left: vec![b], right: Vec::new() }, ..PullRow::default() });
    }

    /// Quote reply, Edit and Delete of comment `id` (stop `k`), where the
    /// viewer may: the head strip shows them while it is selected or under
    /// the pointer.
    fn head_controls(&self, k: usize, id: &str, meta: &CommentMeta) -> Vec<ItemControl> {
        // Anyone's comment can be quoted in a reply.
        let mut right = vec![ItemControl::Button { button: button("Quote reply", None, ButtonKind::Ghost), hit: item_code(k, C_QUOTE) }];
        if meta.can_update {
            right.push(ItemControl::Button { button: button("Edit", None, ButtonKind::Ghost), hit: item_code(k, C_EDIT) });
        }
        if meta.can_delete {
            let deleting = self.deleting.contains(id);
            let b = ButtonView { disabled: deleting, ..button(if deleting { "Deleting…" } else { "Delete" }, None, ButtonKind::Ghost) };
            right.push(ItemControl::Button { button: b, hit: item_code(k, C_DELETE) });
        }
        // With no reaction yet the comment has no row for them: its ☺ is
        // here, last (kept first where the strip is narrow), so selecting
        // the comment changes no height.
        if meta.can_react && !self.has_reactions(id, meta) {
            right.push(ItemControl::React { hit: item_code(k, C_PICK) });
        }
        right
    }

    /// The row under comment `id` (stop `k`): its reactions (with those on
    /// their way) and the add-reaction button when the viewer may react,
    /// from the body's left; then the reaction picker when it is open on
    /// it. `at` is the rows' indent, card part and rail.
    fn reaction_rows(&self, st: &mut Stack, k: usize, id: &str, meta: &CommentMeta, at: (f32, Option<CardPart>, Rail)) {
        let (indent, card, rail) = at;
        let mut left = Vec::new();
        for (i, c) in ReactionContent::ALL.into_iter().enumerate() {
            let (count, viewer) = self.reaction_of(id, meta, c);
            if count > 0 {
                left.push(ItemControl::Reaction { emoji: c.emoji().into(), count, mine: viewer, hit: item_code(k, C_REACT + i as u32), key: None });
            }
        }
        // No reaction yet: no row (its ☺ is in the head strip,
        // `head_controls`), so the box has no empty band under the text.
        if left.is_empty() {
            return;
        }
        if meta.can_react {
            left.push(ItemControl::React { hit: item_code(k, C_PICK) });
        }
        st.space(8.0, card, rail);
        st.push(PullRow { height: 26.0, indent, card, rail, kind: PullKind::Controls { left, right: Vec::new() }, ..PullRow::default() });
    }

    /// Comment `id` has a reaction, counting those on their way.
    fn has_reactions(&self, id: &str, meta: &CommentMeta) -> bool {
        ReactionContent::ALL.into_iter().any(|c| self.reaction_of(id, meta, c).0 > 0)
    }

    /// How many of reaction `c` comment `id` has and whether the viewer
    /// gave it, with those on their way counted.
    fn reaction_of(&self, id: &str, meta: &CommentMeta, c: ReactionContent) -> (u32, bool) {
        let (count, viewer) = meta.reactions.iter().find(|r| r.content == c).map_or((0, false), |r| (r.count, r.viewer));
        match self.reacting.get(&(id.to_string(), c)) {
            Some(true) if !viewer => (count + 1, true),
            Some(false) if viewer => (count.saturating_sub(1), false),
            _ => (count, viewer),
        }
    }

    /// The ⋯ menu, the reaction picker or the reviewer picker, open over
    /// the page by the button that opened it.
    fn popover(&self, laid: &Laid, ctx: &Ctx) -> Option<Popover> {
        use crate::ui::Hit;
        let d = self.detail()?;
        if let Some(sel) = self.menu {
            let rows = self
                .menu_now(d, ctx)
                .into_iter()
                .enumerate()
                .map(|(k, (_, label, keys, off, danger))| PopRow::Item { label: label.into(), keys: keys.map(String::from), selected: k == sel, off: off.is_some(), note: off, danger, current: false, hit: Hit::GitItem(MENU_CODE + k as u32) })
                .collect();
            return Some(Popover { anchor: Hit::GitAction(MORE), rows, width: 220.0 });
        }
        if let Some(id) = &self.picker {
            let k = laid.stops.iter().position(|(s, _)| matches!(s, Stop::Comment { id: c, .. } if c == id))?;
            let meta = find_comment(d, id)?.2.clone();
            let pills = ReactionContent::ALL
                .into_iter()
                .enumerate()
                .map(|(i, c)| (c.emoji().to_string(), self.reaction_of(id, &meta, c).1, (i + 1).to_string(), Hit::GitItem(item_code(k, C_REACT + i as u32))))
                .collect();
            return Some(Popover { anchor: Hit::GitItem(item_code(k, C_PICK)), rows: vec![PopRow::Reactions(pills)], width: 0.0 });
        }
        let a = self.asking.as_ref()?;
        let typed = if a.query.is_empty() { "Type a name or login…".to_string() } else { format!("{}▏", a.query) };
        let mut rows = vec![PopRow::Text(vec![Span::plain("Ask: ").tone(Tone::Dim), Span::mono(&typed)])];
        let people = candidates(d, a);
        if people.is_empty() {
            rows.push(PopRow::Text(vec![Span::plain("No one found yet.").tone(Tone::Dim)]));
        }
        for (i, who) in people.iter().enumerate() {
            let name = if who.display_name() == who.login { who.login.clone() } else { format!("{} ({})", who.display_name(), who.login) };
            let busy = self.requesting.contains(&who.login);
            rows.push(PopRow::Item {
                label: name,
                keys: (i == a.selected).then(|| "⌘↩".to_string()),
                note: busy.then(|| "Requesting…".to_string()),
                selected: i == a.selected,
                off: busy,
                danger: false,
                current: false,
                hit: Hit::GitItem(PICK_CODE + i as u32),
            });
        }
        Some(Popover { anchor: Hit::GitItem(ASK_CODE), rows, width: 260.0 })
    }
    /// The page as laid out: made again only when the detail, the tab,
    /// the files, the width or the minute changed, not on every view, key
    /// and scroll.
    fn laid(&self, ctx: &Ctx) -> Option<Rc<Laid>> {
        let d = self.detail()?;
        let key: LaidKey = (Arc::as_ptr(d) as usize, self.tab, self.rev, ctx.width.to_bits(), ctx.mono.to_bits(), epoch(ctx.now).div_euclid(60));
        let mut slot = self.laid.borrow_mut();
        if let Some((k, l)) = slot.as_ref()
            && *k == key
        {
            return Some(Rc::clone(l));
        }
        let l = Rc::new(self.lay_out(d, ctx));
        *slot = Some((key, Rc::clone(&l)));
        Some(l)
    }

    pub fn view(&self, ctx: &Ctx, extra: Option<BannerView>) -> ScreenView {
        let footer = if self.editing() {
            // The word of the dock's button: an edit is saved, a reply sent.
            let save = matches!(self.reply, Some(Target::Edit { .. } | Target::Title)) && !self.asking.as_ref().is_some_and(|a| a.typing);
            vec![Hint::new(&["⌘↩"], if save { "save" } else { "send" }), Hint::new(&["Esc"], "keep draft")]
        } else {
            // A merged or closed pull request has no merge box for `m`; a
            // comment on it is still taken (`r`), as GitHub takes it.
            let open = self.detail().is_none_or(|d| d.summary.state.is_open());
            let comment = self.selected_comment(ctx).and_then(|(id, kind, _)| self.detail().and_then(|d| find_comment(d, &id)).map(|c| (c.2.clone(), kind)));
            if self.menu.is_some() {
                vec![Hint::new(&["j", "k"], "move"), Hint::new(&["↩"], "choose"), Hint::new(&["Esc"], "close")]
            } else if self.picker.is_some() {
                vec![Hint::new(&["1–8"], "react"), Hint::new(&["Esc"], "close")]
            } else if self.merge_focus && open {
                // The merge box's own keys, while `m` has it: ⌘↩ only where
                // its button takes it (never on a draft or a blocked one).
                let live = match self.dock(ctx) {
                    Some(Dock::Merge(m)) if !m.button.button.disabled && m.button.button.keys.is_some() => Some(if m.button.action == MERGE { "merge".to_string() } else { m.button.button.label.to_lowercase() }),
                    _ => None,
                };
                let methods = matches!(self.dock(ctx), Some(Dock::Merge(m)) if m.methods.len() > 1);
                [methods.then(|| Hint::new(&["←", "→"], "method")), live.map(|w| Hint::new(&["⌘↩"], &w)), Some(Hint::new(&["m", "Esc"], "fold merge box"))].into_iter().flatten().collect()
            } else {
                [
                    Some(Hint::new(&["j", "k"], "scroll")),
                    Some(Hint::new(&["[", "]"], "tabs")),
                    open.then(|| Hint::new(&["m"], "merge box")),
                    Some(Hint::new(&["r"], "reply")),
                    self.any_folded().map(|f| Hint::new(&["z"], if f { "show resolved" } else { "hide resolved" })),
                    comment.as_ref().map(|_| Hint::new(&["q"], "quote")),
                    comment.as_ref().filter(|c| c.0.can_update).map(|_| Hint::new(&["e"], "edit")),
                    comment.as_ref().filter(|c| c.0.can_react).map(|_| Hint::new(&["+"], "react")),
                    comment.as_ref().filter(|c| c.0.can_delete && c.1.is_some()).map(|_| Hint::new(&["⌫"], "delete")),
                    Some(Hint::new(&["."], "more")),
                    Some(Hint::new(&["c"], "checkout")),
                    Some(Hint::new(&["Esc"], "back to list")),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
        };
        let mut footer = footer;
        if let Some(c) = &self.copied {
            footer.insert(0, Hint::new(&["y"], c));
        }
        if let Some(body) = access_notice(&ctx.github.access) {
            return ScreenView { body, footer: screen::section_hints(), ..ScreenView::default() };
        }
        let Some(laid) = self.laid(ctx) else {
            let n = self.number.unwrap_or_default();
            let body = match &self.error {
                Some(Error::NotFound(_)) => screen::empty(
                    Icon::PullRequest,
                    Tone::Text2,
                    &format!("#{n} was not found"),
                    vec![Span::plain("It may have been deleted, or this account cannot see it.")],
                    vec![button("Back to the list", Some("Esc"), ButtonKind::Default)],
                ),
                Some(Error::Offline(why)) => screen::empty(Icon::Offline, Tone::Amber, "GitHub can't be reached", vec![Span::plain(why)], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                Some(e) => screen::empty(Icon::Warning, Tone::Danger, &format!("Could not read #{n}"), vec![Span::plain(&e.to_string())], vec![button("Retry", Some("r"), ButtonKind::Default)]),
                None => screen::loading(&format!("Fetching #{n} from GitHub…"), Icon::PullRequest),
            };
            return ScreenView { banner: extra, notice: self.notice(), body, footer, ..ScreenView::default() };
        };
        let banner = extra.or_else(|| self.banner(ctx));
        let room = self.room(ctx, banner.is_some());
        let top = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
        // The stop's row shows it is selected.
        let selected = self.stop.and_then(|k| laid.stops.get(k)).map(|s| s.1);
        let rows = laid
            .rows
            .iter()
            .enumerate()
            // Rows partly in view too: the drawing cuts them to it.
            .filter(|(_, (y, r))| y + r.height > top + 0.5 && *y < top + room - 0.5)
            .map(|(i, (y, r))| {
                // A box's rows show its selection all together.
                let mut row = PullRow { selected: Some(i) == selected || (r.group.is_some() && r.group == self.stop), ..r.clone() };
                // The link or fold selected shows so on its line.
                if let PullKind::Rich { line, focus } = &mut row.kind
                    && let Some(f) = self.inner.filter(|f| line.runs().any(|run| run.stop == Some(*f as u32)))
                {
                    *focus = Some(f as u32);
                }
                (y - top, row)
            })
            .collect();
        let popover = self.popover(&laid, ctx);
        let pinned = self.pinned(&laid, top);
        let body = Body::Pull(PullView { rows, dock: self.dock(ctx), room, pinned });
        // Offline, or a copy kept from before that GitHub could not confirm.
        let kept = self.number.and_then(|n| self.details.get(&n)).is_some_and(|l| l.kept);
        let stale = matches!(self.error, Some(Error::Offline(_) | Error::TimedOut)) || (kept && self.error.is_some());
        ScreenView { banner, notice: self.notice(), body, footer, stale, popover, ..ScreenView::default() }
    }

    /// The compact header pinned over the page scrolled `top` points,
    /// once its own header (title, state, tabs) is out of view: built from
    /// that header's rows, so it says and does what they do.
    fn pinned(&self, laid: &Laid, top: f32) -> Option<PinnedView> {
        if laid.head <= 0.0 || top < laid.head - 0.5 {
            return None;
        }
        let d = self.detail()?;
        let (mut back, mut chip, mut tabs) = (None, None, None);
        for (_, r) in &laid.rows {
            match &r.kind {
                PullKind::Top { back: b, .. } => back = Some(b.clone()),
                PullKind::State { chip: c, .. } => chip = Some(c.clone()),
                PullKind::Tabs(t) => tabs = Some(t.clone()),
                _ => {}
            }
            if tabs.is_some() {
                break;
            }
        }
        Some(PinnedView { back: back?, number: format!("#{}", d.summary.number), title: d.summary.title.clone(), chip: chip?, tabs: tabs? })
    }

    /// Points at the top of the rows' room the pinned strip covers, the
    /// page scrolled `top`.
    fn pin_at(laid: &Laid, top: f32) -> f32 {
        if laid.head > 0.0 && top >= laid.head - 0.5 { PIN_H } else { 0.0 }
    }

    /// Scroll so that row `r` of `laid` shows whole.
    fn reveal(&mut self, laid: &Laid, r: usize, room: f32) {
        let (y, row) = &laid.rows[r];
        self.reveal_span(laid, (*y, y + row.height), room);
    }

    /// Scroll so that the rows from `a` to `b` (points from the page's
    /// top) show whole between the pinned strip and the dock; the top of
    /// them when they are taller than that.
    fn reveal_span(&mut self, laid: &Laid, (a, b): (f32, f32), room: f32) {
        if b > self.scroll + room {
            self.scroll = b - room;
        }
        if a < self.scroll + Self::pin_at(laid, self.scroll) {
            // Under the strip, or with no strip where its header shows.
            self.scroll = (a - PIN_H).max(0.0);
            if self.scroll < laid.head - 0.5 && a < laid.head {
                self.scroll = a;
            }
        }
        self.clamp(laid, room);
    }

    /// Scroll so that stop `k` of `laid` shows whole: a comment its whole
    /// box (every row of its group), clear of the strip and the dock.
    fn reveal_stop(&mut self, laid: &Laid, k: usize, room: f32) {
        let Some(&(_, r)) = laid.stops.get(k) else {
            return;
        };
        let (y, row) = &laid.rows[r];
        let (mut a, mut b) = (*y, y + row.height);
        for (y, row) in laid.rows.iter().filter(|(_, row)| row.group == Some(k)) {
            a = a.min(*y);
            b = b.max(y + row.height);
        }
        // Taller than the room: its top.
        if b - a > room - PIN_H {
            b = a + row.height;
        }
        self.reveal_span(laid, (a, b), room);
    }

    fn clamp(&mut self, laid: &Laid, room: f32) {
        self.scroll = self.scroll.clamp(0.0, (laid.height - room).max(0.0));
    }

    pub fn scroll(&mut self, points: f32, ctx: &Ctx) -> bool {
        let Some(laid) = self.laid(ctx) else {
            return false;
        };
        let room = self.room(ctx, self.banner(ctx).is_some());
        self.scroll += points;
        self.clamp(&laid, room);
        true
    }

    /// `j` (`dir` 1) or `k` (-1): to the next stop when it is in view or
    /// right under it, else a step of scrolling.
    fn step(&mut self, dir: i32, ctx: &Ctx) {
        let Some(laid) = self.laid(ctx) else {
            return;
        };
        self.inner = None;
        let room = self.room(ctx, self.banner(ctx).is_some());
        let next = match (self.stop, dir > 0) {
            (None, true) => laid.stops.iter().position(|(_, r)| laid.rows[*r].0 + laid.rows[*r].1.height > self.scroll + Self::pin_at(&laid, self.scroll)),
            (None, false) => laid.stops.iter().rposition(|(_, r)| laid.rows[*r].0 < self.scroll + room),
            (Some(k), true) => (k + 1 < laid.stops.len()).then_some(k + 1),
            (Some(k), false) => k.checked_sub(1),
        };
        let near = |k: usize, top: f32| {
            let (y, row) = &laid.rows[laid.stops[k].1];
            *y < top + room + STEP && y + row.height > top - STEP
        };
        match next {
            Some(k) if near(k, self.scroll) => {
                self.stop = Some(k);
                self.reveal_stop(&laid, k, room);
            }
            _ => {
                self.scroll += STEP * dir as f32;
                self.clamp(&laid, room);
                // A stop scrolled out of view lets go.
                if let Some(k) = self.stop
                    && !near(k, self.scroll)
                {
                    self.stop = None;
                }
            }
        }
    }

    fn set_tab(&mut self, tab: Tab, ctx: &Ctx) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll = 0.0;
            self.stop = None;
            self.inner = None;
        }
        if tab == Tab::Files && self.number.is_some_and(|n| !self.files.contains_key(&n) || self.files_stale.remove(&n)) {
            self.load_files(ctx);
        }
    }

    fn stop_at(&self, ctx: &Ctx) -> Option<Stop> {
        let laid = self.laid(ctx)?;
        self.stop.and_then(|k| laid.stops.get(k)).map(|(s, _)| s.clone())
    }

    /// A reply in thread `id`, as `r` writes it.
    fn thread_target(&self, id: &str) -> Option<Target> {
        let t = self.detail()?.threads.iter().find(|t| t.id == id)?;
        let who = t.comments.first().map(|c| c.author.display_name().to_string()).unwrap_or_default();
        Some(Target::Thread { id: t.id.clone(), who, path: t.path.clone() })
    }

    /// Esc: the ⋯ menu or the reaction picker closes first, then the open
    /// merge box folds.
    pub fn escape(&mut self) -> bool {
        if self.merge_focus && self.menu.is_none() && self.picker.is_none() && self.asking.is_none() {
            self.merge_focus = false;
            return true;
        }
        if self.asking.is_some() {
            self.asking = None;
            self.rev += 1;
            return true;
        }
        if self.menu.is_some() || self.picker.is_some() {
            self.menu = None;
            self.picker = None;
            self.rev += 1;
            return true;
        }
        false
    }

    /// The ⋯ menu, the reaction picker or the reviewer picker is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some() || self.picker.is_some() || self.asking.is_some()
    }

    /// A click on `hit` is on what is open: the ⋯ menu's entries or ⋯;
    /// the picker's reactions or what opened it (☺); the reviewer
    /// picker's people or its button.
    pub fn menu_owns(&self, hit: &crate::ui::Hit) -> bool {
        use crate::ui::Hit;
        match *hit {
            Hit::GitAction(MORE) => self.menu.is_some(),
            Hit::GitItem(code) if code >= MENU_CODE => self.menu.is_some(),
            Hit::GitItem(code) if code == ASK_CODE || (PICK_CODE..PICK_CODE + 10).contains(&code) => self.asking.is_some(),
            Hit::GitItem(code) if code < PICK_CODE => {
                let c = code & 0xFF;
                self.picker.is_some() && (c == C_PICK || c == C_UNPICK || (C_REACT..C_REACT + 8).contains(&c))
            }
            _ => false,
        }
    }

    /// Close the ⋯ menu and the pickers.
    pub fn close_menu(&mut self) {
        if self.menu_open() {
            self.menu = None;
            self.picker = None;
            self.asking = None;
            self.rev += 1;
        }
    }

    /// A click on control `code` (`item_code`, `MENU_CODE`).
    pub fn item(&mut self, code: u32, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        if code >= MENU_CODE {
            return self.menu_pick((code - MENU_CODE) as usize, ctx);
        }
        if code == ASK_CODE {
            return self.toggle_asking(ctx);
        }
        if (PICK_CODE..PICK_CODE + 10).contains(&code) {
            if let Some(a) = self.asking.as_mut() {
                a.selected = (code - PICK_CODE) as usize;
            }
            return self.request_selected(ctx);
        }
        let Some(k) = ((code >> 8) as usize).checked_sub(1) else {
            return Reply::Ignored;
        };
        let Some(stop) = self.laid(ctx).and_then(|l| l.stops.get(k).map(|s| s.0.clone())) else {
            return Reply::Handled;
        };
        self.stop = Some(k);
        let control = code & 0xFF;
        match (control, stop) {
            (C_REPLY, Stop::Thread { id, .. }) => match self.thread_target(&id) {
                Some(t) => self.compose(t),
                None => Reply::Handled,
            },
            (C_RESOLVE, Stop::Thread { .. }) => self.resolve(ctx),
            (C_FOLD, Stop::Thread { id, .. }) => self.toggle_thread(&id),
            (C_EDIT, Stop::Comment { id, kind, .. }) => self.compose(Target::Edit { id, kind }),
            (C_QUOTE, Stop::Comment { id, thread, .. }) => self.quote(&id, thread.as_deref()),
            (C_REREQUEST, Stop::Reviewer(h)) => self.request(&h, ctx),
            (C_UNREQUEST, Stop::Reviewer(h)) => self.ask_unrequest(&h),
            (C_DELETE, Stop::Comment { .. }) => self.ask_delete(ctx),
            (C_PICK, Stop::Comment { id, .. }) => {
                self.toggle_picker(Some(id));
                Reply::Handled
            }
            (C_UNPICK, _) => {
                self.toggle_picker(None);
                Reply::Handled
            }
            (C_LOG, Stop::Check { .. }) => self.show_log(ctx),
            (C_UNLOG, _) => {
                self.log = None;
                self.rev += 1;
                Reply::Handled
            }
            (C_RERUN_FAILED, Stop::Check { .. }) => self.ask_rerun(true, ctx),
            (C_RERUN, Stop::Check { .. }) => self.ask_rerun(false, ctx),
            (c, Stop::Comment { id, .. }) if (C_REACT..C_REACT + 8).contains(&c) => self.react(&id, ReactionContent::ALL[(c - C_REACT) as usize], ctx),
            _ => Reply::Handled,
        }
    }

    /// A group of checks opens or folds; the selection stays on it.
    fn toggle_group(&mut self, name: &str, ctx: &Ctx) -> Reply {
        let open = self.detail().is_some_and(|d| self.group_open(d, name));
        self.check_groups.insert(name.to_string(), !open);
        self.rev += 1;
        if let Some(laid) = self.laid(ctx) {
            self.stop = laid.stops.iter().position(|(s, _)| matches!(s, Stop::CheckGroup(n) if n == name));
        }
        Reply::Handled
    }

    /// Group `name` of the Checks tab shows its checks: as opened or
    /// folded by hand, else when one of them fails or is still running.
    fn group_open(&self, d: &PullRequestDetail, name: &str) -> bool {
        self.check_groups.get(name).copied().unwrap_or_else(|| d.checks.iter().any(|c| group_of(c) == name && matches!(c.state, CheckState::Failed | CheckState::Pending)))
    }

    /// "Show all N checks", or back to the few.
    fn toggle_all_checks(&mut self, ctx: &Ctx) -> Reply {
        self.all_checks = !self.all_checks;
        self.rev += 1;
        // The selection stays on the row, now further down or up.
        if let Some(laid) = self.laid(ctx) {
            self.stop = laid.stops.iter().position(|(s, _)| matches!(s, Stop::AllChecks));
        }
        Reply::Handled
    }

    /// A resolved or outdated thread: GitHub folds it.
    fn foldable(t: &ReviewThread) -> bool {
        t.resolved || t.outdated
    }

    /// Thread `t` shows its place only, until opened.
    fn folded(&self, t: &ReviewThread) -> bool {
        Self::foldable(t) && !self.threads_open.get(&t.id).copied().unwrap_or(false)
    }

    /// Whether any resolved or outdated thread of the page is folded;
    /// None when there is none.
    fn any_folded(&self) -> Option<bool> {
        let d = self.detail()?;
        let mut foldable = d.threads.iter().filter(|t| Self::foldable(t)).peekable();
        foldable.peek()?;
        Some(foldable.any(|t| self.folded(t)))
    }

    /// Open thread `id` if it is folded, else fold it.
    fn toggle_thread(&mut self, id: &str) -> Reply {
        let Some(t) = self.detail().and_then(|d| d.threads.iter().find(|t| t.id == id)).cloned() else {
            return Reply::Handled;
        };
        if Self::foldable(&t) {
            let open = self.folded(&t);
            self.threads_open.insert(t.id.clone(), open);
            self.rev += 1;
        }
        Reply::Handled
    }

    /// `z`: every resolved and outdated thread opened, or, when all are
    /// open, folded again.
    fn toggle_all_threads(&mut self) -> Reply {
        let Some(open) = self.any_folded() else {
            return Reply::Handled;
        };
        let ids: Vec<String> = self.detail().map(|d| d.threads.iter().filter(|t| Self::foldable(t)).map(|t| t.id.clone()).collect()).unwrap_or_default();
        for id in ids {
            self.threads_open.insert(id, open);
        }
        self.rev += 1;
        Reply::Handled
    }

    /// The selected stop is a resolved or outdated thread: its id.
    fn foldable_at(&self, ctx: &Ctx) -> Option<String> {
        match self.stop_at(ctx) {
            Some(Stop::Thread { id, .. }) => self.detail().and_then(|d| d.threads.iter().find(|t| t.id == id)).filter(|t| Self::foldable(t)).map(|t| t.id.clone()),
            _ => None,
        }
    }

    /// ↩: what the selected stop opens.
    pub fn enter(&mut self, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        // ↩ in the ⋯ menu picks its entry: the title's field, or a
        // question; nothing that acts at once.
        if let Some(sel) = self.menu {
            return self.menu_pick(sel, ctx);
        }
        // A link or fold selected in the entry: it, not the entry.
        if let Some(i) = self.inner {
            return self.act(i, ctx);
        }
        match self.stop_at(ctx) {
            Some(Stop::Check { url: Some(url), .. }) => Reply::Command(Command::OpenUrl(url)),
            Some(Stop::File(path)) => self.open_file(path),
            // A resolved or outdated thread opens or folds; another is
            // replied to.
            Some(Stop::Thread { id, .. }) if self.foldable_at(ctx).is_some() => self.toggle_thread(&id),
            Some(Stop::Thread { id, who, path, .. }) => self.compose(Target::Thread { id, who, path }),
            // A commit: its page in Commits.
            Some(Stop::Commit(sha)) => Reply::Command(Command::Show(super::Section::Commits, Page::Detail(sha))),
            Some(Stop::AllChecks) => self.toggle_all_checks(ctx),
            Some(Stop::CheckGroup(name)) => self.toggle_group(&name, ctx),
            _ => Reply::Handled,
        }
    }

    /// Tab (`dir` 1) or ⇧Tab (-1): the next link or fold of the bodies,
    /// from the one selected, else from the entry selected, else from
    /// what is in view; its entry is selected with it.
    fn next_inner(&mut self, dir: i32, ctx: &Ctx) {
        let Some(laid) = self.laid(ctx) else {
            return;
        };
        let n = laid.inner.len();
        let room = self.room(ctx, self.banner(ctx).is_some());
        let entry = self.stop.and_then(|k| laid.stops.get(k).map(|s| (k, s.1)));
        let next = match (self.inner, dir > 0) {
            (Some(i), true) => (i + 1 < n).then_some(i + 1),
            (Some(i), false) => i.checked_sub(1),
            (None, true) => match entry {
                Some((k, r)) => laid.inner.iter().position(|s| s.owner == Some(k)).or_else(|| laid.inner.iter().position(|s| s.row >= r)),
                None => laid.inner.iter().position(|s| laid.rows[s.row].0 >= self.scroll - 0.5),
            },
            (None, false) => match entry {
                Some((k, r)) => laid.inner.iter().rposition(|s| s.owner == Some(k)).or_else(|| laid.inner.iter().rposition(|s| s.row <= r)),
                None => laid.inner.iter().rposition(|s| laid.rows[s.row].0 + laid.rows[s.row].1.height <= self.scroll + room + 0.5),
            },
        };
        if let Some(i) = next {
            self.inner = Some(i);
            if let Some(o) = laid.inner[i].owner {
                self.stop = Some(o);
            }
            self.reveal(&laid, laid.inner[i].row, room);
        }
    }

    /// A click on link or fold `index` of a body (`Hit::GitLink`).
    pub fn link(&mut self, index: u32, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            return Reply::Handled;
        }
        self.act(index as usize, ctx)
    }

    /// `#123` was followed to another pull request or issue (taken once).
    pub fn take_jump(&mut self) -> Option<u32> {
        self.jump.take()
    }

    /// Link or fold `i` of the bodies, selected and acted on: a fold folds
    /// or unfolds, a hidden comment shows or hides, a link opens (`follow`).
    fn act(&mut self, i: usize, ctx: &Ctx) -> Reply {
        let (Some(laid), Some(n)) = (self.laid(ctx), self.number) else {
            return Reply::Handled;
        };
        let Some(s) = laid.inner.get(i).cloned() else {
            return Reply::Handled;
        };
        self.inner = Some(i);
        if let Some(o) = s.owner {
            self.stop = Some(o);
        }
        let toggled = match &s.act {
            Inner::Link(target) => return self.follow(target, &laid, ctx),
            Inner::Fold(key, f, open) => {
                self.folds.insert((n, key.clone(), *f), !open);
                Inner::Fold(key.clone(), *f, !open)
            }
            Inner::Unhide(key, open) => {
                if *open {
                    self.unhidden.remove(&(n, key.clone()));
                } else {
                    self.unhidden.insert((n, key.clone()));
                }
                Inner::Unhide(key.clone(), !open)
            }
        };
        // Laid out again: the selection stays on the fold, in view.
        self.rev += 1;
        if let Some(laid) = self.laid(ctx) {
            self.inner = laid.inner.iter().position(|x| x.act.same(&toggled));
            if let Some(k) = self.inner {
                let room = self.room(ctx, self.banner(ctx).is_some());
                self.reveal(&laid, laid.inner[k].row, room);
            }
        }
        Reply::Handled
    }

    /// Follow link `target`: a review thread, comment or review of this
    /// pull request is selected on the page when it is on it; `#123` of
    /// this repository goes to `Pulls`; anything else opens as the panel
    /// opens links (`Panel::may_open`).
    fn follow(&mut self, target: &str, laid: &Laid, ctx: &Ctx) -> Reply {
        let Some(pr) = self.pr().cloned() else {
            return Reply::Handled;
        };
        if let Some(n) = target.strip_prefix('#').and_then(|t| t.parse::<u32>().ok()) {
            if Some(n) != self.number {
                self.jump = Some(n);
            }
            return Reply::Handled;
        }
        let Some(url) = resolve_link(target, &pr.url, &pr.base) else {
            return Reply::Handled;
        };
        if let Some(a) = page_anchor(&url, &pr.url)
            && let Some(&(_, k)) = laid.anchors.iter().find(|(x, _)| *x == a)
        {
            // A comment of a folded thread: the thread opens, and the
            // comment itself is selected.
            if let Some((Stop::Thread { id, .. }, _)) = laid.stops.get(k)
                && self.detail().and_then(|d| d.threads.iter().find(|t| t.id == *id)).is_some_and(|t| self.folded(t))
            {
                self.threads_open.insert(id.clone(), true);
                self.rev += 1;
                if let Some(again) = self.laid(ctx)
                    && let Some(&(_, k)) = again.anchors.iter().find(|(x, _)| *x == a)
                {
                    self.stop = Some(k);
                    self.inner = None;
                    let room = self.room(ctx, self.banner(ctx).is_some());
                    self.reveal_stop(&again, k, room);
                }
                return Reply::Handled;
            }
            self.stop = Some(k);
            self.inner = None;
            let room = self.room(ctx, self.banner(ctx).is_some());
            self.reveal_stop(laid, k, room);
            return Reply::Handled;
        }
        Reply::Command(Command::OpenUrl(url))
    }

    /// ↩ on a changed file: the review, at that file.
    fn open_file(&mut self, path: String) -> Reply {
        self.open_review(Some(path))
    }

    /// The review of this pull request, over the whole window.
    fn open_review(&mut self, at: Option<String>) -> Reply {
        let Some(n) = self.number else {
            return Reply::Handled;
        };
        self.review = Some(at);
        self.typing = false;
        Reply::Push(Page::Detail(format!("{n}:review")))
    }

    /// The review asked for, once.
    pub fn take_review(&mut self) -> Option<Option<String>> {
        self.review.take()
    }

    /// The ⋯ menu's Check out branch was chosen (taken once).
    pub fn take_checkout(&mut self) -> bool {
        std::mem::take(&mut self.checkout_asked)
    }

    /// The detail read, its row while it loads, the files read.
    pub fn detail_ref(&self) -> Option<&PullRequestDetail> {
        self.detail().map(|d| &**d)
    }

    pub fn summary(&self) -> Option<&PullRequest> {
        self.pr()
    }

    pub fn files_of(&self) -> Option<&PrFiles> {
        self.number.and_then(|n| self.files.get(&n))
    }

    /// Write a reply to `target`: its draft comes back if there is one.
    /// An edit starts from the text as GitHub has it.
    fn compose(&mut self, target: Target) -> Reply {
        let Some(d) = self.detail().cloned() else {
            return Reply::Handled;
        };
        let start = match &target {
            Target::Edit { id, .. } => match find_comment(&d, id) {
                Some((_, _, meta)) if !meta.can_update => {
                    self.fail(d.summary.number, "Not editable.", "GitHub does not let this account edit it.".into());
                    return Reply::Handled;
                }
                Some((_, body, _)) => Some(body.to_string()),
                None => return Reply::Handled,
            },
            Target::Title if !d.body_meta.can_update => {
                self.fail(d.summary.number, "Not editable.", "Only its author and the repository's writers can edit the title.".into());
                return Reply::Handled;
            }
            Target::Title => Some(d.summary.title.clone()),
            _ => None,
        };
        self.merge_focus = false;
        self.picker = None;
        self.reply = Some(target);
        // Laid out again: "Write a comment" goes while its composer is open.
        self.rev += 1;
        self.typing = true;
        self.clear_failed();
        if let (Some(text), Some(key)) = (start, self.draft_key())
            && !self.drafts.contains_key(&key)
        {
            let cursor = text.len();
            self.drafts.insert(key, TextArea { text, cursor, ..TextArea::default() });
        }
        Reply::Handled
    }

    /// The selected comment's subject: its id, kind and thread.
    fn selected_comment(&self, ctx: &Ctx) -> Option<(String, Option<CommentKind>, Option<String>)> {
        match self.stop_at(ctx)? {
            // One still on its way has no id: nothing to quote, edit or
            // delete yet.
            Stop::Comment { id, .. } if id.is_empty() => None,
            Stop::Comment { id, kind, thread } => Some((id, kind, thread)),
            _ => None,
        }
    }

    /// ⇧A, or Request a review: the picker of people, with the keys; again,
    /// it closes.
    fn toggle_asking(&mut self, ctx: &Ctx) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        if self.asking.is_some() {
            self.asking = None;
        } else if !d.viewer_can_triage {
            let n = d.summary.number;
            self.fail(n, "You can't request reviews on this repository.", "Asking for a review takes triage or write access to it.".into());
        } else if !d.summary.state.is_open() {
            let n = d.summary.number;
            self.fail(n, "No review requested.", format!("#{n} is {}.", d.summary.state.label().to_lowercase()));
        } else {
            self.asking = Some(Asking { typing: true, ..Asking::default() });
            self.search(ctx);
        }
        self.rev += 1;
        Reply::Handled
    }

    /// Ask GitHub for the people who match what is typed.
    fn search(&mut self, ctx: &Ctx) {
        let (Some(a), Some(gh)) = (self.asking.as_ref(), ctx.github.handle().cloned()) else {
            return;
        };
        let q = a.query.trim().to_string();
        ctx.run(Job::new(PULL_LANE, "pr-who", move |_| Ok::<_, Error>((q.clone(), gh.assignable_users(&q)))).coalesced());
    }

    /// The keys of the picker: text, ↑ ↓, ⌘↩ asks, Esc closes.
    fn asking_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        let n = self.detail().zip(self.asking.as_ref()).map_or(0, |(d, a)| candidates(d, a).len());
        let Some(a) = self.asking.as_mut() else {
            return Reply::Handled;
        };
        if m.cmd {
            return match key {
                Key::Enter if !m.shift && !m.alt && !m.ctrl => self.request_selected(ctx),
                Key::Char(c) if c.eq_ignore_ascii_case("v") => Reply::Paste,
                _ => Reply::Handled,
            };
        }
        let mut changed = false;
        match key {
            Key::Escape => {
                self.asking = None;
            }
            Key::Down => a.selected = (a.selected + 1).min(n.saturating_sub(1)),
            Key::Up => a.selected = a.selected.saturating_sub(1),
            Key::Backspace => {
                changed = a.query.pop().is_some();
            }
            Key::Char(c) if !m.ctrl => {
                a.query.push_str(c);
                changed = true;
            }
            _ => {}
        }
        if changed && let Some(a) = self.asking.as_mut() {
            a.selected = 0;
        }
        self.rev += 1;
        if changed {
            self.search(ctx);
        }
        Reply::Handled
    }

    /// The person selected in the picker is asked for a review.
    fn request_selected(&mut self, ctx: &Ctx) -> Reply {
        let who = self.detail().zip(self.asking.as_ref()).and_then(|(d, a)| candidates(d, a).into_iter().nth(a.selected));
        match who {
            Some(p) => {
                let r = self.request(&p.login, ctx);
                self.asking = None;
                self.rev += 1;
                r
            }
            None => Reply::Handled,
        }
    }

    /// Ask `handle` (a login, or a team's `org/slug`) for a review, again
    /// if they gave one: once while on its way.
    fn request(&mut self, handle: &str, ctx: &Ctx) -> Reply {
        let (Some(d), Some(gh)) = (self.detail().cloned(), ctx.github.handle().cloned()) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        if !d.viewer_can_triage {
            self.fail(n, "You can't request reviews on this repository.", "Asking for a review takes triage or write access to it.".into());
            return Reply::Handled;
        }
        if handle.is_empty() || !self.requesting.insert(handle.to_string()) {
            return Reply::Handled;
        }
        self.clear_failed();
        self.rev += 1;
        let h = handle.to_string();
        let (users, teams) = if h.contains('/') { (Vec::new(), vec![h.clone()]) } else { (vec![h.clone()], Vec::new()) };
        ctx.run(Job::new(WRITE_LANE, "pr-request", move |_| Ok::<_, Error>((n, h.clone(), gh.request_reviews(&d.summary.id, &users, &teams)))));
        Reply::Handled
    }

    /// ⌫ on a reviewer, or Remove request: asks first.
    fn ask_unrequest(&mut self, handle: &str) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        let Some(r) = d.reviewers.iter().find(|r| r.handle == handle && r.requested) else {
            return Reply::Handled;
        };
        if !d.viewer_can_triage || self.requesting.contains(handle) {
            return Reply::Handled;
        }
        let title = vec![Span::plain("Stop asking "), Span::mono(r.who.display_name()), Span::plain(" for a review?")];
        let text = vec![Span::plain(&format!("The request on #{n} goes; you can ask again later."))];
        Reply::Confirm(Dialog::new(&format!("unrequest:{n}:{handle}"), title, text, "Remove request", Confirm::CmdBackspace))
    }

    /// `q`, or Quote reply: comment `id` quoted (`> ` on each line, a
    /// blank line after) in the composer of its thread, else of the pull
    /// request; after what a kept draft already holds.
    fn quote(&mut self, id: &str, thread: Option<&str>) -> Reply {
        let Some(body) = self.detail().and_then(|d| find_comment(d, id)).map(|c| c.1.to_string()) else {
            return Reply::Handled;
        };
        let quoted: String = body.trim_end().lines().map(|l| if l.trim().is_empty() { ">\n".to_string() } else { format!("> {l}\n") }).collect::<String>() + "\n";
        let target = thread.and_then(|t| self.thread_target(t)).unwrap_or(Target::Comment);
        let r = self.compose(target);
        if let Some(key) = self.draft_key() {
            let d = self.drafts.entry(key).or_default();
            d.text = if d.text.trim().is_empty() { quoted } else { format!("{}\n\n{quoted}", d.text.trim_end()) };
            d.cursor = d.text.len();
            d.all = false;
        }
        r
    }

    /// `e`, or Edit: the selected comment (or description) in the field.
    fn edit(&mut self, ctx: &Ctx) -> Reply {
        match self.selected_comment(ctx) {
            Some((id, kind, _)) => self.compose(Target::Edit { id, kind }),
            None => Reply::Handled,
        }
    }

    /// ⌫, or Delete: asks before deleting the selected comment.
    fn ask_delete(&mut self, ctx: &Ctx) -> Reply {
        let (Some((id, Some(kind), _)), Some(d)) = (self.selected_comment(ctx), self.detail().cloned()) else {
            return Reply::Handled;
        };
        let Some((who, body, meta)) = find_comment(&d, &id) else {
            return Reply::Handled;
        };
        if !meta.can_delete || kind == CommentKind::Review {
            self.fail(d.summary.number, "Not deleted.", "GitHub does not let this account delete it.".into());
            return Reply::Handled;
        }
        if self.deleting.contains(&id) {
            return Reply::Handled;
        }
        let first = excerpt(body);
        let mine = find_login(&d, &id).as_deref() == Some(d.viewer.as_str());
        let by = if mine { "you".to_string() } else { who.clone() };
        let age = comment_time(&d, &id).map(|t| super::shared::ago(super::shared::epoch(ctx.now).saturating_sub(t).max(0) as u64));
        let who = if mine { "your".to_string() } else { format!("{who}’s") };
        let title = vec![Span::plain(&format!("Delete {who} comment?"))];
        let said = match age {
            Some(age) => format!("by {by}, {age}"),
            None => format!("by {by}"),
        };
        let text = vec![Span::plain(&format!("“{first}” ({said}) goes from #{} on GitHub. This cannot be undone.", d.summary.number))];
        let tag = format!("delete:{}:{}:{id}", d.summary.number, kind_tag(kind));
        Reply::Confirm(Dialog::new(&tag, title, text, "Delete", Confirm::CmdBackspace))
    }

    /// Toggle the viewer's `content` reaction on comment `id`; once while
    /// it is on its way.
    fn react(&mut self, id: &str, content: ReactionContent, ctx: &Ctx) -> Reply {
        let (Some(d), Some(gh)) = (self.detail().cloned(), ctx.github.handle().cloned()) else {
            return Reply::Handled;
        };
        let Some((_, _, meta)) = find_comment(&d, id) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        if !meta.can_react {
            self.fail(n, "No reaction.", "GitHub does not take reactions here from this account (a locked conversation, an archived repository).".into());
            return Reply::Handled;
        }
        let key = (id.to_string(), content);
        if self.reacting.contains_key(&key) {
            return Reply::Handled;
        }
        let had = meta.reactions.iter().any(|r| r.content == content && r.viewer);
        self.reacting.insert(key, !had);
        self.picker = None;
        self.clear_failed();
        self.rev += 1;
        let subject = id.to_string();
        ctx.run(Job::new(WRITE_LANE, "pr-react", move |_| Ok::<_, Error>((n, subject.clone(), content, gh.react(&subject, content, !had)))));
        Reply::Handled
    }

    /// The selected check, from the detail shown.
    fn selected_check(&self, ctx: &Ctx) -> Option<Check> {
        let Some(Stop::Check { name, .. }) = self.stop_at(ctx) else {
            return None;
        };
        self.detail()?.checks.iter().find(|c| c.name == name).cloned()
    }

    /// `l`, or Log: the selected failed check's log under it, read once;
    /// again, it closes.
    fn show_log(&mut self, ctx: &Ctx) -> Reply {
        let (Some(c), Some(n)) = (self.selected_check(ctx), self.number) else {
            return Reply::Handled;
        };
        let Some(run) = c.run.filter(|r| r.job_id != 0 && c.state == CheckState::Failed) else {
            let why = if c.run.is_none() { "Only a GitHub Actions job's log shows here; its page is on GitHub (↩)." } else { "Only a failed job's log shows here; its page is on GitHub (↩)." };
            self.fail(n, "No log.", why.into());
            return Reply::Handled;
        };
        if self.log.as_ref().is_some_and(|l| l.number == n && l.job == run.job_id) {
            self.log = None;
            self.rev += 1;
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "No log.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.log = Some(CheckLog { number: n, job: run.job_id, lines: None });
        self.rev += 1;
        let job = run.job_id;
        ctx.run(Job::new(FILES_LANE, "pr-log", move |_| Ok::<_, Error>((n, job, gh.job_log(job)))));
        Reply::Handled
    }

    /// `u` / ⇧U, or a Re-run button: asks before running the selected
    /// failed check's workflow run again (its failed jobs, or all).
    fn ask_rerun(&mut self, failed: bool, ctx: &Ctx) -> Reply {
        let (Some(c), Some(d)) = (self.selected_check(ctx), self.detail().cloned()) else {
            return Reply::Handled;
        };
        let n = d.summary.number;
        let Some(run) = c.run else {
            self.fail(n, "Not re-run.", "Only GitHub Actions checks run again from NyX; its page is on GitHub (↩).".into());
            return Reply::Handled;
        };
        if c.state != CheckState::Failed && failed {
            self.fail(n, "Not re-run.", "It did not fail.".into());
            return Reply::Handled;
        }
        if !d.viewer_can_push {
            self.fail(n, "Not re-run.", "Re-running takes write access to the repository.".into());
            return Reply::Handled;
        }
        if self.rerunning.contains(&run.run_id) {
            return Reply::Handled;
        }
        let what = if failed { "the failed jobs" } else { "all jobs" };
        let workflow = c.workflow.clone().unwrap_or_else(|| c.name.clone());
        let mut title = vec![Span::plain(&format!("Re-run {what} of "))];
        title.push(Span::mono(&workflow));
        title.push(Span::plain("?"));
        let text = vec![Span::plain(&format!("The run of #{n} goes again on GitHub Actions; its checks are pending until it is done."))];
        let tag = format!("rerun:{n}:{}:{}", run.run_id, u8::from(failed));
        Reply::Confirm(Dialog::new(&tag, title, text, "Re-run", Confirm::CmdEnter).primary())
    }

    /// `+`, or ☺: the reaction picker of the selected comment, or closes it.
    fn toggle_picker(&mut self, id: Option<String>) {
        self.picker = match (id, &self.picker) {
            (Some(id), Some(open)) if *open == id => None,
            (id, _) => id,
        };
        self.rev += 1;
    }

    /// `.`, or ⋯: the menu of the pull request's other actions.
    fn toggle_menu(&mut self, ctx: &Ctx) {
        let first = self.detail().map(|d| self.menu_now(d, ctx).iter().position(|e| e.3.is_none()).unwrap_or(0));
        self.menu = match (self.menu, first) {
            (Some(_), _) | (None, None) => None,
            (None, Some(k)) => {
                // Its button shows: the menu opens under it. The first
                // entry that is on is lit.
                self.scroll = 0.0;
                Some(k)
            }
        };
        self.rev += 1;
    }

    /// The ⋯ menu's entries at this width.
    fn menu_now(&self, d: &PullRequestDetail, ctx: &Ctx) -> Vec<MenuRow> {
        menu_entries(d, self.any_folded(), !header_keeps_checkout(ctx.width))
    }

    /// Entry `k` of the ⋯ menu: the title in the field, or a question
    /// before a change of state.
    fn menu_pick(&mut self, k: usize, ctx: &Ctx) -> Reply {
        let Some(d) = self.detail().cloned() else {
            return Reply::Handled;
        };
        let Some((entry, _, _, off, _)) = self.menu_now(&d, ctx).into_iter().nth(k) else {
            return Reply::Handled;
        };
        self.menu = None;
        self.rev += 1;
        if let Some(why) = off {
            self.fail(d.summary.number, "Not available.", why);
            return Reply::Handled;
        }
        match entry {
            MenuEntry::Checkout => {
                self.checkout_asked = true;
                Reply::Handled
            }
            MenuEntry::EditTitle => self.compose(Target::Title),
            MenuEntry::Threads => self.toggle_all_threads(),
            MenuEntry::Change(c) => self.ask_change(&d, c),
        }
    }

    /// Ask before closing, reopening, converting to draft or marking
    /// ready; the dialog names the pull request and the state it was in.
    fn ask_change(&mut self, d: &PullRequestDetail, change: PrChange) -> Reply {
        let pr = &d.summary;
        if self.changing.is_some() {
            return Reply::Handled;
        }
        let number = vec![Span::mono(&format!("#{}", pr.number))];
        let (verb, text) = match change {
            PrChange::Close => ("Close", "It stays on GitHub with its conversation, and can be reopened."),
            PrChange::Reopen => ("Reopen", "It is open again for reviews and merging."),
            PrChange::ToDraft => ("Convert to draft", "It cannot be merged until it is marked ready, and reviewers are no longer notified of pushes."),
            PrChange::Ready => ("Mark ready", "Its reviewers are asked for their review, and it can be merged."),
        };
        let mut title = vec![Span::plain(&format!("{verb} "))];
        title.extend(number);
        title.push(Span::plain("?"));
        let text = vec![Span::plain(&format!("“{}”. {text}", pr.title))];
        let tag = format!("state:{}:{}:{}", pr.number, change_tag(change), state_tag(pr.state));
        let dialog = Dialog::new(&tag, title, text, change.label(), Confirm::CmdEnter);
        Reply::Confirm(if change == PrChange::Close { dialog } else { dialog.primary() })
    }

    /// Ask before merging; nothing while blocked. The dialog is for the
    /// head and the method it shows (`MergeAsk`), whatever is read after.
    fn ask_merge(&mut self) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        // A draft is never merged: its box offers Ready for review only.
        if d.summary.state == PrState::Draft {
            return Reply::Handled;
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let available = mb.methods.iter().any(|m| m.method == chosen && m.available);
        if d.summary.state.is_open() && self.reply.is_none() {
            match auto_state(d, available) {
                Some(Auto::On(_)) => return self.ask_auto(false),
                Some(Auto::Off) if mb.blocked => return self.ask_auto(true),
                _ => {}
            }
        }
        // The reply box hides the merge box: nothing to confirm from.
        if !d.summary.state.is_open() || mb.blocked || !available || self.merging_this() || d.head_sha.is_empty() || self.reply.is_some() {
            return Reply::Handled;
        }
        let ask = MergeAsk { number: d.summary.number, head: d.head_sha.clone(), method: chosen };
        let pr = &d.summary;
        let title = vec![Span::plain("Merge "), Span::mono(&format!("#{}", pr.number)), Span::plain("?")];
        let how = match chosen {
            MergeMethod::Squash => "Its commits are squashed into one on ",
            MergeMethod::Merge => "A merge commit joins its commits to ",
            MergeMethod::Rebase => "Its commits are rebased onto ",
        };
        let text = vec![
            Span::plain(&format!("“{}”. {how}", pr.title)),
            Span::mono(&pr.base),
            Span::plain(" on GitHub. This cannot be undone from NyX."),
        ];
        let mut dialog = Dialog::new(&ask.tag(), title, text, chosen.label(), Confirm::CmdEnter);
        // Delete the branch after, as the repository prefers; only a
        // branch of this repository the viewer may push to.
        if d.head_ref_id.is_some() && d.viewer_can_push {
            dialog.check = Some((format!("Delete {} after the merge", pr.head), d.delete_branch_on_merge));
        }
        // The commit's message, as GitHub would write it, to edit.
        if let Some(m) = d.merge_message(chosen) {
            let text = if m.body.trim().is_empty() { m.title.clone() } else { format!("{}\n\n{}", m.title, m.body.trim_end()) };
            dialog = dialog.with_field("The commit's title on the first line, then its message");
            if let Some(f) = dialog.field.as_mut() {
                f.0 = TextArea { cursor: text.len(), text, ..TextArea::default() };
            }
        }
        Reply::Confirm(dialog)
    }

    /// Ask before turning auto-merge on (with the method chosen, for the
    /// head shown) or off.
    fn ask_auto(&mut self, on: bool) -> Reply {
        let Some(d) = self.detail() else {
            return Reply::Handled;
        };
        if self.autoing.is_some() || (on && !d.auto_merge.can_enable) || (!on && !d.auto_merge.can_disable) {
            return Reply::Handled;
        }
        let mb = merge_box(d);
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let pr = &d.summary;
        let n = pr.number;
        let mut title = vec![Span::plain(if on { "Merge " } else { "Stop auto-merge of " }), Span::mono(&format!("#{n}"))];
        title.push(Span::plain(if on { " when it can be?" } else { "?" }));
        let text = if on {
            vec![Span::plain(&format!("“{}”: GitHub merges it ({}) into ", pr.title, chosen.label().to_lowercase())), Span::mono(&pr.base), Span::plain(" once its checks and reviews allow, unless new commits come first.")]
        } else {
            vec![Span::plain(&format!("“{}” is no longer merged by itself; it stays open.", pr.title))]
        };
        let tag = if on { format!("auto:{n}:on:{}:{}", method_tag(chosen), d.head_sha) } else { format!("auto:{n}:off") };
        Reply::Confirm(Dialog::new(&tag, title, text, if on { "Enable auto-merge" } else { "Disable auto-merge" }, Confirm::CmdEnter).primary())
    }

    /// "N:on:method:head" or "N:off" was confirmed: only for the head and
    /// state the dialog showed.
    fn confirmed_auto(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(4, ':');
        let (Some(n), Some(on)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().map(|w| w == "on")) else {
            return Reply::Handled;
        };
        let method = it.next().and_then(method_of);
        let head = it.next().unwrap_or_default().to_string();
        if self.number != Some(n) || self.autoing.is_some() {
            return Reply::Handled;
        }
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if on && d.head_sha != head {
            self.fail(n, "Auto-merge not on.", format!("#{n} has new commits since you asked. Look them over, then ask again."));
            self.load(ctx);
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not changed.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.autoing = Some(n);
        self.clear_failed();
        let id = d.summary.id.clone();
        let job = match (on, method) {
            (true, Some(m)) => Job::new(WRITE_LANE, "pr-auto", move |_| Ok::<_, Error>((n, gh.enable_auto_merge(&id, m, &head)))),
            (true, None) => return Reply::Handled,
            (false, _) => Job::new(WRITE_LANE, "pr-auto", move |_| Ok::<_, Error>((n, gh.disable_auto_merge(&id)))),
        };
        ctx.run(job.changing());
        Reply::Handled
    }

    fn method_step(&mut self, by: isize) {
        let Some(d) = self.detail() else {
            return;
        };
        let mb = merge_box(d);
        let n = mb.methods.len() as isize;
        if n == 0 {
            return;
        }
        let chosen = self.method.or(mb.default).unwrap_or(MergeMethod::Squash);
        let at = mb.methods.iter().position(|m| m.method == chosen).unwrap_or(0) as isize;
        self.method = Some(mb.methods[(at + by).rem_euclid(n) as usize].method);
    }

    /// Forget why something failed, if it was on this pull request.
    fn clear_failed(&mut self) {
        if self.failed.as_ref().is_some_and(|f| Some(f.0) == self.number) {
            self.failed = None;
            self.failed_until = None;
        }
    }

    /// A key or click refused: said for a moment (`NOTICE_FOR`), or until
    /// the next key or click.
    fn fail(&mut self, n: u32, strong: &str, why: String) {
        self.failed = Some((n, strong.into(), why));
        self.failed_until = Some(Instant::now() + crate::gitpanel::NOTICE_FOR);
    }

    /// A write GitHub refused: said until the next key or click.
    fn failed_write(&mut self, n: u32, strong: &str, why: String) {
        self.failed = Some((n, strong.into(), why));
        self.failed_until = None;
    }

    /// ⌘↩ or Send: the reply to this pull request's target, once; its
    /// answer says which pull request and target it was for.
    fn send(&mut self, ctx: &Ctx) -> Reply {
        let (Some(target), Some(gh), Some(d), Some(key)) = (self.reply.clone(), ctx.github.handle().cloned(), self.detail().cloned(), self.draft_key()) else {
            return Reply::Handled;
        };
        let emptied = matches!(target, Target::Edit { kind: None, .. });
        let Some(body) = self.draft().map(|a| a.text.trim().to_string()).filter(|t| emptied || !t.is_empty()) else {
            return Reply::Handled;
        };
        if !self.sending.insert(key.clone()) {
            return Reply::Handled;
        }
        if let Some(a) = self.draft() {
            let was = a.text.clone();
            self.sent.insert(key.clone(), (was, target.clone()));
        }
        self.clear_failed();
        // Shown at once, as it will be (a new comment's box at its place,
        // marked as on its way), before GitHub answers; the composer closes.
        let n = key.0;
        let who = self.viewer(n, ctx);
        let at = epoch(SystemTime::now());
        let patch = match &target {
            Target::Title => Some(Patch::Title(body.split_whitespace().collect::<Vec<_>>().join(" "))),
            Target::Edit { kind: None, .. } => Some(Patch::Body(body.clone())),
            Target::Edit { id, .. } => Some(Patch::Edited { id: id.clone(), body: body.clone() }),
            Target::Comment => who.map(|who| Patch::Commented { who, body: body.clone(), at }),
            Target::Thread { id, .. } => who.map(|who| Patch::Replied { thread: id.clone(), who, body: body.clone(), at }),
        };
        if let Some(p) = patch {
            self.optimistic(n, key.1.clone(), p, ctx);
        }
        self.drafts.remove(&key);
        self.reply = None;
        self.typing = false;
        self.rev += 1;
        // A new comment shows whole, above the bar at the bottom.
        if matches!(target, Target::Comment | Target::Thread { .. })
            && let Some(laid) = self.laid(ctx)
        {
            let thread = match &target {
                Target::Thread { id, .. } => Some(id.clone()),
                _ => None,
            };
            let new = laid.stops.iter().rposition(|(s, _)| matches!(s, Stop::Comment { id, thread: t, .. } if id.is_empty() && *t == thread));
            if let Some(k) = new {
                let room = self.room(ctx, self.banner(ctx).is_some());
                self.reveal_stop(&laid, k, room);
            }
        }
        let job = match target {
            Target::Comment => Job::new(WRITE_LANE, "pr-comment", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.comment(&d.summary.id, &body)))),
            Target::Thread { id, .. } => Job::new(WRITE_LANE, "pr-reply", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.reply(&id, &body)))),
            Target::Edit { id, kind: Some(kind) } => Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.edit_comment(kind, &id, &body)))),
            Target::Edit { kind: None, .. } => Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.update_pull_request(&d.summary.id, None, Some(&body))))),
            Target::Title => {
                let title = body.split_whitespace().collect::<Vec<_>>().join(" ");
                Job::new(WRITE_LANE, "pr-edit", move |_| Ok::<_, Error>((key.0, key.1.clone(), gh.update_pull_request(&d.summary.id, Some(&title), None))))
            }
        };
        ctx.run(job);
        Reply::Handled
    }

    fn field_key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if m.cmd {
            let only = !m.shift && !m.alt && !m.ctrl;
            if *key == Key::Enter {
                return self.send(ctx);
            }
            let Some(d) = self.draft_mut() else {
                return Reply::Ignored;
            };
            match key {
                Key::Left => d.home(),
                Key::Right => d.end(),
                Key::Up => {
                    d.cursor = 0;
                    d.all = false;
                }
                Key::Down => {
                    d.cursor = d.text.len();
                    d.all = false;
                }
                Key::Backspace => d.delete_to_line_start(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("a") => d.select_all(),
                Key::Char(c) if only && c.eq_ignore_ascii_case("v") => return Reply::Paste,
                Key::Char(c) if only && ["c", "x", "z"].iter().any(|k| c.eq_ignore_ascii_case(k)) => {}
                _ => return Reply::Ignored,
            }
            return Reply::Handled;
        }
        if *key == Key::Escape {
            // The draft stays for the next `r`.
            self.typing = false;
            if self.draft().is_none_or(TextArea::is_blank) {
                self.reply = None;
                self.rev += 1;
            }
            return Reply::Handled;
        }
        let title = self.reply == Some(Target::Title);
        let cols = Self::field_cols(ctx);
        let Some(d) = self.draft_mut() else {
            return Reply::Handled;
        };
        match key {
            // Return is a new line: only ⌘↩ sends. A title has one line.
            Key::Enter if title => {}
            Key::Enter => d.newline(),
            Key::Left => d.left(),
            Key::Right => d.right(),
            // By the rows shown: the field wraps.
            Key::Up => d.step_wrapped(cols, -1),
            Key::Down => d.step_wrapped(cols, 1),
            Key::Home => d.home(),
            Key::End => d.end(),
            Key::Backspace if m.alt => d.delete_word(),
            Key::Backspace => d.backspace(),
            Key::Delete => d.delete(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("a") => d.home(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("e") => d.end(),
            Key::Char(c) if m.ctrl && c.eq_ignore_ascii_case("u") => d.delete_to_line_start(),
            Key::Char(_) if m.ctrl => {}
            Key::Char(c) => d.insert(c),
            _ => {}
        }
        Reply::Handled
    }

    pub fn key(&mut self, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        self.copied = None;
        if self.asking.as_ref().is_some_and(|a| a.typing) {
            return self.asking_key(key, m, ctx);
        }
        if self.editing() {
            return self.field_key(key, m, ctx);
        }
        if *key == Key::Char("A".into()) && !m.cmd && !m.alt && !m.ctrl {
            return self.toggle_asking(ctx);
        }
        if m.cmd {
            if *key != Key::Enter || m.shift || m.alt || m.ctrl {
                return Reply::Ignored;
            }
            // While the reply box shows (its draft kept by Esc), ⌘↩ is its
            // Send, as its button says: the merge box is not even on
            // screen. Else ⌘↩ asks to merge; never plain Return. A send
            // closes the box at once: ⌘↩ pressed again while it is on its
            // way (twice by habit) is not taken as a merge.
            if self.reply.is_some() {
                return self.send(ctx);
            }
            if self.number.is_some_and(|n| self.sending.iter().any(|k| k.0 == n)) {
                return Reply::Handled;
            }
            return self.ask_merge();
        }
        if m.alt || m.ctrl {
            return Reply::Ignored;
        }
        if *key == Key::Char("R".into()) {
            return self.open_review(None);
        }
        // The ⋯ menu has the moving keys while it is open.
        if let (Some(sel), Some(d)) = (self.menu, self.detail()) {
            let entries = self.menu_now(d, ctx);
            let n = entries.len().max(1) as isize;
            let step = match key {
                Key::Down | Key::Tab => Some(1),
                Key::Up => Some(-1),
                Key::Char(c) if c == "j" => Some(1),
                Key::Char(c) if c == "k" => Some(-1),
                _ => None,
            };
            if let Some(by) = step {
                // To the next entry that is on, past those that are off.
                let mut at = sel as isize;
                for _ in 0..n {
                    at = (at + by).rem_euclid(n);
                    if entries.get(at as usize).is_some_and(|e| e.3.is_none()) {
                        break;
                    }
                }
                self.menu = Some(at as usize);
                self.rev += 1;
                return Reply::Handled;
            }
            if *key == Key::Char(".".into()) {
                self.toggle_menu(ctx);
                return Reply::Handled;
            }
            // Another key closes it and goes on.
            self.menu = None;
            self.rev += 1;
        }
        // The picker takes its digits: one reaction each, once per press.
        if let Some(id) = self.picker.clone()
            && let Key::Char(c) = key
            && let Some(i) = c.parse::<usize>().ok().filter(|i| (1..=8).contains(i))
        {
            return self.react(&id, ReactionContent::ALL[i - 1], ctx);
        }
        // The links and folds of the bodies: Tab and ⇧Tab move between
        // them in reading order; Space folds the selected fold, `y` copies
        // the selected link.
        if *key == Key::Tab && !self.merge_focus {
            self.next_inner(if m.shift { -1 } else { 1 }, ctx);
            return Reply::Handled;
        }
        if let Some(i) = self.inner
            && let Some(s) = self.laid(ctx).and_then(|l| l.inner.get(i).cloned())
        {
            match (key, &s.act) {
                (Key::Char(c), Inner::Fold(..) | Inner::Unhide(..)) if c == " " => return self.act(i, ctx),
                (Key::Char(c), Inner::Link(l)) if c == "y" => {
                    return match self.pr().and_then(|p| resolve_link(l, &p.url, &p.base)) {
                        Some(url) => Reply::Command(Command::Copy(url)),
                        None => Reply::Handled,
                    };
                }
                _ => {}
            }
        }
        let room = || self.room(ctx, self.banner(ctx).is_some());
        match key {
            Key::Left | Key::Right | Key::Tab if self.merge_focus => {
                self.method_step(if *key == Key::Left || (*key == Key::Tab && m.shift) { -1 } else { 1 });
                Reply::Handled
            }
            Key::Down => {
                self.step(1, ctx);
                Reply::Handled
            }
            Key::Up => {
                self.step(-1, ctx);
                Reply::Handled
            }
            Key::PageDown | Key::PageUp => {
                let r = room();
                self.scroll(if *key == Key::PageDown { r - STEP } else { STEP - r }, ctx);
                Reply::Handled
            }
            Key::Backspace if !m.shift => match self.stop_at(ctx) {
                Some(Stop::Reviewer(h)) => self.ask_unrequest(&h),
                _ => self.ask_delete(ctx),
            },
            Key::Home => {
                self.scroll = 0.0;
                self.stop = None;
                self.inner = None;
                Reply::Handled
            }
            Key::End => {
                self.scroll = f32::MAX;
                self.scroll(0.0, ctx);
                self.stop = None;
                self.inner = None;
                Reply::Handled
            }
            Key::Char(c) => match c.as_str() {
                "j" => {
                    self.step(1, ctx);
                    Reply::Handled
                }
                "k" => {
                    self.step(-1, ctx);
                    Reply::Handled
                }
                " " => {
                    // On a resolved or outdated thread, Space opens or
                    // folds it; elsewhere it goes down a page.
                    if let Some(id) = self.foldable_at(ctx) {
                        return self.toggle_thread(&id);
                    }
                    let r = room();
                    self.scroll(r - STEP, ctx);
                    Reply::Handled
                }
                "z" => self.toggle_all_threads(),
                "G" => self.key(&Key::End, Mods::default(), ctx),
                "]" | "[" => {
                    let at = self.tab.index() as isize + if c == "]" { 1 } else { -1 };
                    self.set_tab(Tab::ALL[at.rem_euclid(4) as usize], ctx);
                    Reply::Handled
                }
                "m" => {
                    self.merge_focus = !self.merge_focus && self.detail().is_some_and(|d| d.summary.state.is_open());
                    Reply::Handled
                }
                "r" => {
                    if self.detail().is_none() {
                        self.clear_failed();
                        self.load(ctx);
                        return Reply::Handled;
                    }
                    let target = match self.stop_at(ctx) {
                        Some(Stop::Thread { id, who, path, resolved: false }) => Target::Thread { id, who, path },
                        Some(Stop::Comment { thread: Some(t), .. }) => self.thread_target(&t).unwrap_or(Target::Comment),
                        _ => Target::Comment,
                    };
                    self.compose(target)
                }
                "x" => self.resolve(ctx),
                "e" => self.edit(ctx),
                "a" => match self.stop_at(ctx) {
                    Some(Stop::Reviewer(h)) => self.request(&h, ctx),
                    _ => Reply::Handled,
                },
                "q" => match self.selected_comment(ctx) {
                    Some((id, _, thread)) => self.quote(&id, thread.as_deref()),
                    None => Reply::Handled,
                },
                "l" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.show_log(ctx),
                "u" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.ask_rerun(true, ctx),
                "U" if matches!(self.stop_at(ctx), Some(Stop::Check { .. })) => self.ask_rerun(false, ctx),
                "t" => self.compose(Target::Title),
                "+" => {
                    let id = self.selected_comment(ctx).map(|c| c.0);
                    match id {
                        Some(id) if self.detail().and_then(|d| find_comment(d, &id)).is_some_and(|c| c.2.can_react) => self.toggle_picker(Some(id)),
                        Some(_) => {
                            if let Some(n) = self.number {
                                self.fail(n, "No reaction.", "GitHub does not take reactions here from this account.".into());
                            }
                        }
                        None => {}
                    }
                    Reply::Handled
                }
                "." => {
                    self.toggle_menu(ctx);
                    Reply::Handled
                }
                "o" | "y" => {
                    // `y` on a check copies the check's link, and says so.
                    if c == "y"
                        && let Some(Stop::Check { url: Some(url), .. }) = self.stop_at(ctx)
                    {
                        self.copied = Some("copied the check's link".into());
                        return Reply::Command(Command::Copy(url));
                    }
                    // `y` on a commit copies its SHA.
                    if c == "y"
                        && let Some(Stop::Commit(sha)) = self.stop_at(ctx)
                    {
                        self.copied = Some(format!("copied {}", &sha[..sha.len().min(7)]));
                        return Reply::Command(Command::Copy(sha));
                    }
                    let Some(url) = self.pr().map(|p| p.url.clone()) else {
                        return Reply::Handled;
                    };
                    if c == "y" {
                        self.copied = Some("copied the link".into());
                    }
                    Reply::Command(if c == "o" { Command::OpenUrl(url) } else { Command::Copy(url) })
                }
                _ => Reply::Ignored,
            },
            _ => Reply::Ignored,
        }
    }

    /// `x`: resolve the selected thread, or unresolve it; once while it is
    /// on its way.
    fn resolve(&mut self, ctx: &Ctx) -> Reply {
        let thread = match self.stop_at(ctx) {
            Some(Stop::Thread { id, resolved, .. }) => Some((id, resolved)),
            Some(Stop::Comment { thread: Some(t), .. }) => self.detail().and_then(|d| d.threads.iter().find(|x| x.id == t)).map(|x| (x.id.clone(), x.resolved)),
            _ => None,
        };
        let (Some((id, resolved)), Some(gh), Some(n)) = (thread, ctx.github.handle().cloned(), self.number) else {
            return Reply::Handled;
        };
        if !self.resolving.insert(id.clone()) {
            return Reply::Handled;
        }
        self.resolve_to.insert(id.clone(), !resolved);
        // Its button says it is on its way.
        self.rev += 1;
        self.clear_failed();
        ctx.run(Job::new(WRITE_LANE, "pr-resolve", move |_| Ok::<_, Error>((n, id.clone(), gh.resolve_thread(&id, !resolved)))));
        Reply::Handled
    }

    pub fn action(&mut self, index: u8, ctx: &Ctx) -> Reply {
        if self.detail().is_none() {
            // The notice's one button: back when not found, else Retry.
            return match &self.error {
                Some(Error::NotFound(_)) => Reply::Command(Command::Back),
                _ => {
                    self.load(ctx);
                    Reply::Handled
                }
            };
        }
        match index {
            BACK => Reply::Command(Command::Back),
            REVIEW => self.open_review(None),
            GITHUB => match self.pr() {
                Some(p) => Reply::Command(Command::OpenUrl(p.url.clone())),
                None => Reply::Handled,
            },
            i if (TAB..TAB + 4).contains(&i) => {
                self.set_tab(Tab::ALL[(i - TAB) as usize], ctx);
                Reply::Handled
            }
            i if (METHOD..METHOD + 3).contains(&i) => {
                if let Some(m) = self.detail().map(|d| merge_box(d)).and_then(|mb| mb.methods.get((i - METHOD) as usize).cloned())
                    && m.available
                {
                    self.method = Some(m.method);
                }
                self.merge_focus = true;
                Reply::Handled
            }
            MERGE | AUTO => self.ask_merge(),
            EXPAND => {
                self.merge_focus = self.detail().is_some_and(|d| d.summary.state.is_open());
                Reply::Handled
            }
            READY => match self.detail().cloned() {
                Some(d) if d.summary.state == PrState::Draft && d.body_meta.can_update => self.ask_change(&d, PrChange::Ready),
                Some(d) if d.summary.state == PrState::Draft => {
                    self.fail(d.summary.number, "Not available.", "Only its author and the repository's writers can.".into());
                    Reply::Handled
                }
                _ => Reply::Handled,
            },
            ALL_CHECKS => self.toggle_all_checks(ctx),
            SEND => self.send(ctx),
            COMPOSE => self.compose(Target::Comment),
            MORE => {
                self.toggle_menu(ctx);
                Reply::Handled
            }
            CANCEL => {
                // The field goes; its draft stays for the next time.
                self.typing = false;
                self.reply = None;
                self.rev += 1;
                Reply::Handled
            }
            FIELD => {
                self.typing = true;
                Reply::Handled
            }
            RETRY => {
                if self.files_error.as_ref().is_some_and(|e| Some(e.0) == self.number) {
                    self.files_error = None;
                    self.rev += 1;
                }
                self.load_files(ctx);
                Reply::Handled
            }
            screen::BANNER => {
                self.load(ctx);
                Reply::Handled
            }
            i if i >= ITEM => {
                self.stop = Some((i - ITEM) as usize);
                if let Some(laid) = self.laid(ctx) {
                    let room = self.room(ctx, self.banner(ctx).is_some());
                    if let Some(&(_, r)) = laid.stops.get((i - ITEM) as usize) {
                        self.reveal(&laid, r, room);
                    }
                }
                match self.stop_at(ctx) {
                    Some(Stop::Check { url: Some(_), .. } | Stop::File(_) | Stop::AllChecks | Stop::CheckGroup(_)) => self.enter(ctx),
                    // A click on a resolved or outdated thread's place opens
                    // or folds it.
                    Some(Stop::Thread { id, .. }) if self.foldable_at(ctx).is_some() => self.toggle_thread(&id),
                    _ => Reply::Handled,
                }
            }
            _ => Reply::Ignored,
        }
    }

    /// The merge dialog was confirmed: the pull request, head and method
    /// it showed are merged, or nothing is. A head that moved under the
    /// dialog (a push read since) is refused with a banner and read again:
    /// GitHub would merge it, and those commits were never shown.
    pub fn confirmed(&mut self, tag: &str, check: bool, text: &str, ctx: &Ctx) -> Reply {
        if let Some(rest) = tag.strip_prefix("auto:") {
            return self.confirmed_auto(rest, ctx);
        }
        if let Some((n, handle)) = tag.strip_prefix("unrequest:").and_then(|r| r.split_once(':')) {
            let Some(n) = n.parse::<u32>().ok().filter(|n| self.number == Some(*n)) else {
                return Reply::Handled;
            };
            let Some(gh) = ctx.github.handle().cloned() else {
                return Reply::Handled;
            };
            if !self.requesting.insert(handle.to_string()) {
                return Reply::Handled;
            }
            self.rev += 1;
            self.clear_failed();
            let h = handle.to_string();
            let (users, teams) = if h.contains('/') { (Vec::new(), vec![h.clone()]) } else { (vec![h.clone()], Vec::new()) };
            ctx.run(Job::new(WRITE_LANE, "pr-request", move |_| Ok::<_, Error>((n, h.clone(), gh.remove_review_requests(n, &users, &teams)))));
            return Reply::Handled;
        }
        if let Some(rest) = tag.strip_prefix("delete:") {
            return self.confirmed_delete(rest, ctx);
        }
        if let Some(rest) = tag.strip_prefix("state:") {
            return self.confirmed_change(rest, ctx);
        }
        if let Some(rest) = tag.strip_prefix("rerun:") {
            let mut it = rest.splitn(3, ':');
            let (Some(n), Some(run), Some(failed)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(|r| r.parse::<u64>().ok()), it.next()) else {
                return Reply::Handled;
            };
            if self.number != Some(n) || !self.rerunning.insert(run) {
                return Reply::Handled;
            }
            let Some(gh) = ctx.github.handle().cloned() else {
                self.rerunning.remove(&run);
                self.fail(n, "Not re-run.", "GitHub can't be reached from here now.".into());
                return Reply::Handled;
            };
            self.rev += 1;
            self.clear_failed();
            let failed = failed == "1";
            ctx.run(Job::new(WRITE_LANE, "pr-rerun", move |_| Ok::<_, Error>((n, run, gh.rerun(run, failed)))));
            return Reply::Handled;
        }
        let Some(ask) = MergeAsk::parse(tag) else {
            return Reply::Handled;
        };
        let n = ask.number;
        if self.number != Some(n) || self.merging.contains(&n) {
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not merged.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if d.head_sha != ask.head {
            let short = short_sha(&d.head_sha);
            self.fail(n, "Not merged.", format!("#{n} has new commits since you asked (its head is {short} now). Look them over, then merge again."));
            self.load(ctx);
            return Reply::Handled;
        }
        let mb = merge_box(&d);
        if mb.blocked || !mb.methods.iter().any(|m| m.method == ask.method && m.available) {
            let why = if mb.message.is_empty() { format!("GitHub no longer allows {}.", ask.method.label().to_lowercase()) } else { mb.message.clone() };
            self.fail(n, "Not merged.", why);
            return Reply::Handled;
        }
        self.merging.insert(n);
        self.clear_failed();
        self.merge_focus = false;
        let opts = merge_options(ask.method, ask.head, check, text, &d);
        ctx.run(Job::new(WRITE_LANE, "pr-merge", move |_| Ok::<_, Error>((n, gh.merge(&d.summary.id, d.head_ref_id.as_deref(), &opts)))).changing());
        Reply::Handled
    }

    /// "N:kind:id" was confirmed: that comment of pull request N is
    /// deleted, once, while it is still on the page.
    fn confirmed_delete(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(3, ':');
        let (Some(n), Some(kind), Some(id)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(kind_of), it.next()) else {
            return Reply::Handled;
        };
        if self.number != Some(n) || self.deleting.contains(id) {
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not deleted.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        if self.detail().and_then(|d| find_comment(d, id)).is_none() {
            self.fail(n, "Not deleted.", "That comment is no longer on the pull request.".into());
            return Reply::Handled;
        }
        self.deleting.insert(id.to_string());
        self.clear_failed();
        self.rev += 1;
        // Gone from the page at once; back if GitHub refuses.
        self.optimistic(n, format!("delete:{id}"), Patch::Deleted(id.to_string()), ctx);
        let id = id.to_string();
        ctx.run(Job::new(WRITE_LANE, "pr-delete", move |_| Ok::<_, Error>((n, id.clone(), gh.delete_comment(kind, &id)))));
        Reply::Handled
    }

    /// "N:change:state" was confirmed: pull request N changes state, only
    /// when it is still in the state the dialog showed.
    fn confirmed_change(&mut self, rest: &str, ctx: &Ctx) -> Reply {
        let mut it = rest.splitn(3, ':');
        let (Some(n), Some(change), Some(was)) = (it.next().and_then(|n| n.parse::<u32>().ok()), it.next().and_then(change_of), it.next()) else {
            return Reply::Handled;
        };
        if self.number != Some(n) || self.changing.is_some() {
            return Reply::Handled;
        }
        let Some(d) = self.details.get(&n).map(|l| Arc::clone(&l.detail)) else {
            return Reply::Handled;
        };
        if state_tag(d.summary.state) != was {
            self.fail(n, "Not changed.", format!("#{n} is {} now; look again before you change it.", d.summary.state.label()));
            self.load(ctx);
            return Reply::Handled;
        }
        let Some(gh) = ctx.github.handle().cloned() else {
            self.fail(n, "Not changed.", "GitHub can't be reached from here now.".into());
            return Reply::Handled;
        };
        self.changing = Some(n);
        self.changing_to = Some(match change {
            PrChange::Close => PrState::Closed,
            PrChange::ToDraft => PrState::Draft,
            PrChange::Reopen | PrChange::Ready => PrState::Open,
        });
        self.clear_failed();
        ctx.run(Job::new(WRITE_LANE, "pr-state", move |_| Ok::<_, Error>((n, gh.change_pull_request(&d.summary.id, change)))).changing());
        Reply::Handled
    }

    pub fn done(&mut self, d: Done, ctx: &Ctx) -> Reply {
        // Any answer can change what the page shows (a "Sending…" or
        // "Merging…" ends, a log or a failure comes): it is laid out
        // again, rather than each answer having to remember to say so.
        self.rev += 1;
        match d.tag {
            "pr-detail" => {
                self.loading = false;
                match d.take::<(u32, PullRequestDetail)>() {
                    Ok((n, detail)) => {
                        // What was selected, found again by what it is: a
                        // thread or check added above it moves its index.
                        let before = if Some(n) == self.number { self.stop_at(ctx) } else { None };
                        let inner = if Some(n) == self.number { self.inner.and_then(|i| self.laid(ctx).and_then(|l| l.inner.get(i).map(|s| s.act.clone()))) } else { None };
                        // Reactions sent show as GitHub has them now.
                        self.reacting.retain(|(id, _), _| detail.summary.id != *id && find_comment(&detail, id).is_none());
                        self.details.insert(n, Loaded { detail: Arc::new(detail), at: SystemTime::now(), kept: false });
                        self.unsaved.insert(n);
                        self.rev += 1;
                        if Some(n) == self.number {
                            self.error = None;
                            self.stop = match (before, self.laid(ctx)) {
                                // A comment that was on its way, read back:
                                // the last of its place (the conversation's
                                // end, or its thread's), where it was.
                                (Some(Stop::Comment { id, thread, .. }), Some(laid)) if id.is_empty() => laid.stops.iter().rposition(|(t, _)| matches!(t, Stop::Comment { thread: th, .. } if *th == thread)),
                                (Some(s), Some(laid)) => laid.stops.iter().position(|(t, _)| t.same(&s)),
                                _ => None,
                            };
                            // The link or fold selected, found again in its entry.
                            self.inner = match (inner, self.laid(ctx)) {
                                (Some(a), Some(laid)) => laid.inner.iter().position(|s| s.act.same(&a) && s.owner == self.stop),
                                _ => None,
                            };
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            // From disk: only while GitHub has not answered for it.
            "pr-kept" => {
                if let Ok((n, Some(c))) = d.take::<(u32, Option<Cached<PullRequestDetail>>)>()
                    && !self.details.contains_key(&n)
                {
                    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(c.fetched_at.max(0) as u64);
                    let detail = Arc::new(c.value);
                    // As it is on disk already.
                    self.saved.insert(n, Arc::clone(&detail));
                    self.details.insert(n, Loaded { detail, at, kept: true });
                }
            }
            "pr-save" => {}
            "pr-files" => {
                self.rev += 1;
                match d.take::<(u32, PrFiles)>() {
                    Ok((n, f)) => {
                        self.files.insert(n, f);
                        if self.files_loading == Some(n) {
                            self.files_loading = None;
                        }
                        if self.files_error.as_ref().is_some_and(|e| e.0 == n) {
                            self.files_error = None;
                        }
                    }
                    // The read out was for this number: a read for another
                    // one asked after it is dropped by the worker.
                    Err(e) => {
                        if let Some(n) = self.files_loading.take() {
                            self.files_error = Some((n, e));
                        }
                    }
                }
            }
            "pr-auto" => {
                match d.take::<(u32, Result<(), Error>)>() {
                    Ok((n, r)) => match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Auto-merge not changed.", e.to_string()),
                    },
                    Err(e) => {
                        if let Some(n) = self.autoing {
                            self.failed_write(n, "Auto-merge not changed.", e.to_string());
                        }
                    }
                }
                self.autoing = None;
            }
            "pr-merge" => match d.take::<(u32, Result<(), Error>)>() {
                Ok((n, r)) => {
                    self.merging.remove(&n);
                    match r {
                        Ok(()) => {
                            self.patches.push((n, Patch::State(PrState::Merged)));
                            if Some(n) == self.number {
                                self.method = None;
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.failed_write(n, "Merge failed.", e.to_string()),
                    }
                }
                Err(e) => {
                    // Not run: which one is not said; only one is ever out.
                    let mine = self.merging_this();
                    self.merging.clear();
                    if let (true, Some(n)) = (mine, self.number) {
                        self.failed_write(n, "Merge failed.", e.to_string());
                    }
                }
            },
            "pr-comment" | "pr-reply" | "pr-edit" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, target, r)) => {
                    let key = (n, target);
                    self.sending.remove(&key);
                    let was = self.sent.remove(&key);
                    match r {
                        // It shows already (`send`): GitHub has it now, and
                        // the page is read back from it, the box becoming
                        // the real one where it is.
                        Ok(()) => {
                            self.pending.retain(|p| !(p.n == n && p.key == key.1));
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        // What it showed goes; the text goes back into its
                        // composer.
                        Err(e) => {
                            self.withdraw(n, &key.1, ctx);
                            let edit = key.1.starts_with("edit:") || key.1 == "title";
                            if let Some((text, target)) = was {
                                self.reopen(key, text, target);
                            }
                            let strong = if edit { "Not saved." } else { "Not sent." };
                            self.failed_write(n, strong, format!("{e}. The text is back in its field."));
                        }
                    }
                }
                Err(e) => {
                    // Not run: which one is not said; each on its way failed.
                    let keys: Vec<(u32, String)> = self.sending.drain().collect();
                    for key in keys {
                        self.withdraw(key.0, &key.1, ctx);
                        if let Some((text, target)) = self.sent.remove(&key) {
                            self.reopen(key.clone(), text, target);
                        }
                        if Some(key.0) == self.number {
                            self.failed_write(key.0, "Not sent.", format!("{e}. The text is back in its field."));
                        }
                    }
                }
            },
            "pr-react" => match d.take::<(u32, String, ReactionContent, Result<(), Error>)>() {
                Ok((n, id, content, r)) => {
                    match r {
                        // It shows as asked until the page is read again.
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {
                            self.reacting.remove(&(id, content));
                        }
                        Err(e) => {
                            self.reacting.remove(&(id, content));
                            self.failed_write(n, "No reaction.", e.to_string());
                        }
                    }
                    self.rev += 1;
                }
                Err(_) => {
                    self.reacting.clear();
                    self.rev += 1;
                }
            },
            "pr-log" => {
                if let Ok((n, job, r)) = d.take::<(u32, u64, Result<(String, bool), Error>)>()
                    && let Some(log) = self.log.as_mut().filter(|l| l.number == n && l.job == job)
                {
                    log.lines = Some(r.map(|(raw, cut)| {
                        let (lines, earlier) = clean_log(&raw);
                        (lines, earlier, cut)
                    }).map_err(|e| e.to_string()));
                    self.rev += 1;
                }
            }
            "pr-rerun" => match d.take::<(u32, u64, Result<(), Error>)>() {
                Ok((n, run, r)) => {
                    self.rerunning.remove(&run);
                    self.rev += 1;
                    match r {
                        Ok(()) if Some(n) == self.number => {
                            self.log = None;
                            self.load(ctx);
                        }
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Not re-run.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.rerunning.clear();
                    self.rev += 1;
                }
            },
            "pr-delete" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, id, r)) => {
                    self.deleting.remove(&id);
                    self.rev += 1;
                    let key = format!("delete:{id}");
                    match r {
                        // Gone from the page since it was confirmed.
                        Ok(()) => {
                            self.pending.retain(|p| !(p.n == n && p.key == key));
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        // It comes back where it was.
                        Err(e) => {
                            self.withdraw(n, &key, ctx);
                            self.failed_write(n, "Not deleted.", e.to_string());
                        }
                    }
                }
                Err(e) => {
                    for id in std::mem::take(&mut self.deleting) {
                        if let Some(n) = self.pending.iter().find(|p| p.key == format!("delete:{id}")).map(|p| p.n) {
                            self.withdraw(n, &format!("delete:{id}"), ctx);
                            self.failed_write(n, "Not deleted.", e.to_string());
                        }
                    }
                    self.rev += 1;
                }
            },
            "pr-state" => match d.take::<(u32, Result<(), Error>)>() {
                Ok((n, r)) => {
                    self.changing = None;
                    let to = self.changing_to.take();
                    match r {
                        Ok(()) => {
                            if let Some(s) = to {
                                self.patches.push((n, Patch::State(s)));
                            }
                            if Some(n) == self.number {
                                self.load(ctx);
                            }
                        }
                        Err(e) => self.failed_write(n, "Not changed.", e.to_string()),
                    }
                }
                Err(e) => {
                    self.changing_to = None;
                    if let Some(n) = self.changing.take() {
                        self.failed_write(n, "Not changed.", e.to_string());
                    }
                }
            },
            "pr-who" => {
                if let Ok((q, Ok(people))) = d.take::<(String, Result<Vec<nyx_git::github::Person>, Error>)>()
                    && let Some(a) = self.asking.as_mut().filter(|a| a.query.trim() == q)
                {
                    a.found = people;
                    self.rev += 1;
                }
            }
            "pr-request" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, h, r)) => {
                    self.requesting.remove(&h);
                    self.rev += 1;
                    match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Reviewers not changed.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.requesting.clear();
                    self.rev += 1;
                }
            },
            "pr-resolve" => match d.take::<(u32, String, Result<(), Error>)>() {
                Ok((n, id, r)) => {
                    self.resolving.remove(&id);
                    let to = self.resolve_to.remove(&id);
                    self.rev += 1;
                    if let (Ok(()), Some(resolved)) = (&r, to) {
                        self.patches.push((n, Patch::Resolved { thread: id.clone(), resolved }));
                    }
                    match r {
                        Ok(()) if Some(n) == self.number => self.load(ctx),
                        Ok(()) => {}
                        Err(e) => self.failed_write(n, "Not changed.", e.to_string()),
                    }
                }
                Err(_) => {
                    self.resolving.clear();
                    self.resolve_to.clear();
                    self.rev += 1;
                }
            },
            _ => return Reply::Ignored,
        }
        // Access lost on the way: the store checks again.
        if matches!(self.error, Some(ref e) if matches!(Access::of(e), Some(Access::NotSignedIn(_)) | Some(Access::GhMissing))) {
            ctx.github.refresh();
        }
        Reply::Handled
    }

    pub fn insert(&mut self, text: &str, ctx: &Ctx) {
        if let Some(a) = self.asking.as_mut().filter(|a| a.typing) {
            a.query.push_str(&text.replace(['\n', '\r'], " "));
            a.selected = 0;
            self.rev += 1;
            self.search(ctx);
            return;
        }
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit.clear();
            d.insert(text);
        }
    }

    pub fn preedit(&mut self, text: String, _ctx: &Ctx) {
        if self.editing()
            && let Some(d) = self.draft_mut()
        {
            d.preedit = text;
        }
    }

    pub fn end_composition(&mut self) -> bool {
        match self.draft_mut() {
            Some(d) if !d.preedit.is_empty() => {
                d.preedit.clear();
                true
            }
            _ => false,
        }
    }

    pub fn leave_field(&mut self) {
        self.typing = false;
        if let Some(a) = self.asking.as_mut() {
            a.typing = false;
        }
        if let Some(d) = self.draft_mut() {
            d.preedit.clear();
        }
    }
}

/// The address link `target` of a body of pull request `pr_url` (into
/// `base`) goes to: a reference to the repository's issue (GitHub sends a
/// pull request's on), a mention to the person or team, a path to the
/// host or the base branch. `None` for what goes nowhere (an anchor of
/// the body, `mailto:`).
pub fn resolve_link(target: &str, pr_url: &str, base: &str) -> Option<String> {
    let repo = pr_url.split("/pull/").next().unwrap_or(pr_url).trim_end_matches('/');
    let host = match pr_url.find("://") {
        Some(i) => &pr_url[..pr_url[i + 3..].find('/').map_or(pr_url.len(), |j| i + 3 + j)],
        None => "https://github.com",
    };
    let t = target.trim();
    if let Some(n) = t.strip_prefix('#') {
        return n.parse::<u32>().ok().map(|n| format!("{repo}/issues/{n}"));
    }
    if let Some(who) = t.strip_prefix('@') {
        return Some(match who.split_once('/') {
            Some((org, team)) => format!("{host}/orgs/{org}/teams/{team}"),
            None => format!("{host}/{who}"),
        });
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(t.to_string());
    }
    if t.starts_with("//") || lower.contains(':') {
        return None;
    }
    if t.starts_with('/') {
        return Some(format!("{host}{t}"));
    }
    Some(format!("{repo}/blob/{base}/{}", t.trim_start_matches("./")))
}

/// The anchor of `url` when it is of the page of pull request `pr_url`
/// (its conversation or its files).
fn page_anchor(url: &str, pr_url: &str) -> Option<String> {
    let (page, a) = url.split_once('#')?;
    let page = page.trim_end_matches('/');
    let pr = pr_url.trim_end_matches('/');
    let rest = page.strip_prefix(pr)?;
    matches!(rest, "" | "/files" | "/changes").then(|| a.to_string())
}

/// The hit of stop `k`: past what a `u8` holds, a stop is not clickable
/// (`j` and `k` still reach it).
fn item_hit(k: usize) -> Option<u8> {
    u8::try_from(k).ok().and_then(|k| ITEM.checked_add(k)).filter(|&h| h < u8::MAX)
}

fn note(icon: Icon, tone: Tone, text: &str) -> PullKind {
    PullKind::Note { icon, tone, text: text.into(), button: None }
}

/// The group of check `c` on the Checks tab: its workflow, or its app's
/// name before its first " / ", else "Other checks".
fn group_of(c: &Check) -> String {
    match &c.workflow {
        Some(w) if !w.is_empty() => w.clone(),
        _ => c.name.split_once(" / ").map_or_else(|| "Other checks".to_string(), |(a, _)| a.to_string()),
    }
}

/// The keys of a pull request's page, for the shortcuts sheet.
pub fn shortcuts() -> Vec<(Vec<String>, String)> {
    let k = |keys: &[&str], what: &str| (keys.iter().map(|s| s.to_string()).collect(), what.to_string());
    vec![
        k(&["j", "k"], "Scroll, stopping on checks, threads, commits and files"),
        k(&["Space"], "Page down  (on a fold or a link: open it)"),
        k(&["PageUp", "PageDown"], "Page up / down"),
        k(&["Home", "End", "⇧G"], "Top / bottom of the page"),
        k(&["[", "]"], "Previous / next tab"),
        k(&["↩"], "Open the check's page or the commit, review the file, or reply in the thread"),
        k(&["Tab", "⇧Tab"], "Next / previous link or fold in the bodies"),
        k(&["↩"], "Follow the link, or open or shut the fold"),
        k(&["⇧R"], "Review the changes"),
        k(&["m"], "Open or fold the merge box  (← → or Tab choose how)"),
        k(&["⌘↩"], "Merge, or auto-merge on / off (asks first; not on a draft or a blocked one)"),
        k(&["r"], "Comment, or reply in the thread  (⌘↩ sends, Esc keeps the draft)"),
        k(&["x"], "Resolve or unresolve the thread"),
        k(&["z"], "Show or hide every resolved and outdated thread  (↩ or Space one)"),
        k(&["q"], "Quote the selected comment in a reply"),
        k(&["⇧A"], "Request a review (type a name, ⌘↩ asks)"),
        k(&["a"], "Re-request the selected reviewer's review"),
        k(&["e"], "Edit the selected comment or description"),
        k(&["⌫"], "Delete the selected comment, or a reviewer's request (asks first)"),
        k(&["+"], "React to the selected comment  (1–8 pick)"),
        k(&["t"], "Edit the title"),
        k(&["."], "More: title, draft, ready, close, reopen"),
        k(&["l"], "The selected failed check's log"),
        k(&["u", "⇧U"], "Re-run its failed jobs / all jobs (asks first)"),
        k(&["c"], "Check out branch"),
        k(&["o"], "Open on GitHub"),
        k(&["y"], "Copy link  (of the check or the link selected; a commit's SHA)"),
        k(&["⌃R"], "Read the page again from GitHub  (or ↻ in the header)"),
    ]
}
