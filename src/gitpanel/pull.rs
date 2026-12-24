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

mod answers;
mod checks;
mod comments;
mod compose;
mod keys;
mod layout;
mod load;
mod merge;
mod popovers;
mod select;
mod timeline;
mod view;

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
use super::shared::{self, epoch, short_age, short_sha};
use super::screen::{self, Command, Ctx, Reply};
use super::textarea::{self, TextArea};
use super::touch::{self, Patch, Touches};
use super::worker::{Done, Job};
use super::{BANNER_H, GAP, Key, Mods, Section};
use crate::ui::git::cards::{CARD_PAD, FieldView};
use crate::ui::git::diff::Kind;
use crate::ui::git::popover::{PopRow, Popover};
use crate::ui::git::pr::{BAR_H, Dock, FieldItem, Fill, ItemControl, MergeView, MethodView, PIN_H, PinnedView, PullKind, PullRow, PullView, RAIL_W, Rail, ReplyView};
use crate::ui::git::{ActionView, BannerView, Body, ButtonKind, ButtonView, CardPart, ChipStyle, ChipView, Hint, Icon, ScreenView, Span, Status, Tone};

pub(crate) use checks::clean_log;
use comments::find_comment;
#[cfg(test)]
pub use comments::excerpt;
pub use keys::shortcuts;
use layout::{Stack, edited_age, item_hit, note, review_icon, said};
pub use layout::header_keeps_checkout;
pub use load::checkout_job;
pub(crate) use merge::merge_options;
#[cfg(test)]
pub use popovers::menu_labels_for_tests;
pub use select::resolve_link;
#[cfg(test)]
pub use timeline::review_threads_line;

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

fn state_tag(s: PrState) -> &'static str {
    match s {
        PrState::Open => "open",
        PrState::Draft => "draft",
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    }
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

fn button(label: &str, keys: Option<&str>, kind: ButtonKind) -> ButtonView {
    ButtonView { label: label.into(), kind, icon: None, keys: keys.map(str::to_string), disabled: false }
}
