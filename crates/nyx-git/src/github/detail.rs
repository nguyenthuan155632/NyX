//! The Pull request screen: description, checks, reviewers, labels, the
//! timeline with its review threads, and the merge box.

use serde::Deserialize;
use serde_json::{Value, json};

use super::actions::{PendingReview, RawPending, Side};
use super::list::{CheckState, Person, PrState, PullRequest, context_name, context_state, join_and, latest_runs, pr_from_raw};
use super::raw::{Nodes, RawActor, RawCheckCommit, RawCommitNode, RawLatestReview, RawPr, RawRequest, at, items, pr_fragment};
use super::repo::{MergeMethod, MergeMethods, RawBranchRef};
use super::time::parse_time;
use super::{GitHub, Request};
use crate::diff::{DiffLimits, DiffLine, parse_diff};
use crate::error::Result;

/// Context lines kept above a review thread's line.
const THREAD_CONTEXT: usize = 4;

/// A commit of a pull request.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrCommit {
    /// The full SHA.
    pub sha: String,
    /// The first line of the message.
    pub subject: String,
    /// The author: their GitHub account when the email maps to one, else
    /// the name from the commit.
    pub author: Person,
    /// Commit time, in seconds since the Unix epoch.
    pub time: i64,
    /// It has more than one parent.
    pub is_merge: bool,
}

/// A check on the head commit.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Check {
    /// The check's name, such as `Build NyX.app`.
    pub name: String,
    /// The workflow (or app) it belongs to, such as `CI`.
    pub workflow: Option<String>,
    /// Passed, failed, pending or skipped.
    pub state: CheckState,
    /// Branch protection requires it to pass.
    pub required: bool,
    /// When it started, in seconds since the Unix epoch.
    pub started_at: Option<i64>,
    /// When it finished.
    pub completed_at: Option<i64>,
    /// How long it ran, in seconds, once finished.
    pub duration: Option<i64>,
    /// One line about the result: the first annotation's message, else the
    /// run's title, summary or status description.
    pub summary: Option<String>,
    /// Its page (the "Details" link).
    pub url: Option<String>,
    /// For a GitHub Actions job: its workflow run's id (`gh run rerun`)
    /// and the job's id (`gh run view --job`). `None` for other apps and
    /// for commit statuses.
    pub run: Option<ActionsRun>,
}

/// The GitHub Actions run and job behind a check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActionsRun {
    /// The workflow run's database id.
    pub run_id: u64,
    /// The job's (the check run's) database id.
    pub job_id: u64,
}

/// A reaction GitHub offers on a comment, in the order of its picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ReactionContent {
    ThumbsUp,
    ThumbsDown,
    Laugh,
    Hooray,
    Confused,
    Heart,
    Rocket,
    Eyes,
}

impl ReactionContent {
    /// The eight, in the order GitHub's picker shows them.
    pub const ALL: [ReactionContent; 8] = [
        ReactionContent::ThumbsUp,
        ReactionContent::ThumbsDown,
        ReactionContent::Laugh,
        ReactionContent::Hooray,
        ReactionContent::Confused,
        ReactionContent::Heart,
        ReactionContent::Rocket,
        ReactionContent::Eyes,
    ];

    /// The emoji drawn for it.
    pub fn emoji(self) -> &'static str {
        match self {
            ReactionContent::ThumbsUp => "👍",
            ReactionContent::ThumbsDown => "👎",
            ReactionContent::Laugh => "😄",
            ReactionContent::Hooray => "🎉",
            ReactionContent::Confused => "😕",
            ReactionContent::Heart => "❤️",
            ReactionContent::Rocket => "🚀",
            ReactionContent::Eyes => "👀",
        }
    }

    /// Its name in words: "thumbs up", "heart".
    pub fn name(self) -> &'static str {
        match self {
            ReactionContent::ThumbsUp => "thumbs up",
            ReactionContent::ThumbsDown => "thumbs down",
            ReactionContent::Laugh => "laugh",
            ReactionContent::Hooray => "hooray",
            ReactionContent::Confused => "confused",
            ReactionContent::Heart => "heart",
            ReactionContent::Rocket => "rocket",
            ReactionContent::Eyes => "eyes",
        }
    }

    /// GitHub's name for it (`ReactionContent`).
    pub(crate) fn graphql(self) -> &'static str {
        match self {
            ReactionContent::ThumbsUp => "THUMBS_UP",
            ReactionContent::ThumbsDown => "THUMBS_DOWN",
            ReactionContent::Laugh => "LAUGH",
            ReactionContent::Hooray => "HOORAY",
            ReactionContent::Confused => "CONFUSED",
            ReactionContent::Heart => "HEART",
            ReactionContent::Rocket => "ROCKET",
            ReactionContent::Eyes => "EYES",
        }
    }

    fn from_raw(s: &str) -> Option<ReactionContent> {
        ReactionContent::ALL.into_iter().find(|c| c.graphql() == s)
    }
}

/// How many reacted with one reaction, and whether the viewer did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reaction {
    pub content: ReactionContent,
    pub count: u32,
    /// The viewer is one of them: a click takes theirs back.
    pub viewer: bool,
}

/// What the viewer may do with a comment (a review's text, the
/// description) and what GitHub says of it besides its text.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommentMeta {
    /// The viewer may edit it.
    pub can_update: bool,
    /// The viewer may delete it.
    pub can_delete: bool,
    /// The viewer may react to it.
    pub can_react: bool,
    /// It was edited after it was written.
    pub edited: bool,
    /// Its reactions with at least one person, in the picker's order.
    pub reactions: Vec<Reaction>,
}

/// GitHub's commit message for a merge of the pull request: the title and
/// the body it would write itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MergeMessage {
    pub title: String,
    pub body: String,
}

/// Auto-merge: what the repository allows and what the viewer may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutoMerge {
    /// The repository allows auto-merge.
    pub allowed: bool,
    /// It is on, with this method.
    pub enabled: Option<MergeMethod>,
    /// The viewer may turn it on.
    pub can_enable: bool,
    /// The viewer may turn it off.
    pub can_disable: bool,
}

/// Where a reviewer stands, or what a review said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ReviewState {
    /// Approved.
    Approved,
    /// Requested changes.
    ChangesRequested,
    /// Commented without approving or requesting changes.
    Commented,
    /// Asked to review and has not yet (or asked again after reviewing);
    /// for a review, one the viewer has not submitted.
    Pending,
    /// The review was dismissed.
    Dismissed,
}

impl ReviewState {
    /// The words shown: "Approved", "Changes requested", "Commented",
    /// "Review pending", "Dismissed".
    pub fn label(self) -> &'static str {
        match self {
            ReviewState::Approved => "Approved",
            ReviewState::ChangesRequested => "Changes requested",
            ReviewState::Commented => "Commented",
            ReviewState::Pending => "Review pending",
            ReviewState::Dismissed => "Dismissed",
        }
    }

    fn from_raw(state: &str) -> ReviewState {
        match state {
            "APPROVED" => ReviewState::Approved,
            "CHANGES_REQUESTED" => ReviewState::ChangesRequested,
            "DISMISSED" => ReviewState::Dismissed,
            "PENDING" => ReviewState::Pending,
            _ => ReviewState::Commented,
        }
    }
}

/// A reviewer in the Reviewers section.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Reviewer {
    /// The person, or for a team its slug and name.
    pub who: Person,
    /// It is a team.
    pub team: bool,
    /// Their latest review, or pending.
    pub state: ReviewState,
    /// Asked to review and has not answered since.
    pub requested: bool,
    /// The login (or a team's `org/slug`) GitHub takes to ask them again
    /// or to take the request back; empty for a bot or a mannequin.
    pub handle: String,
}

/// A label.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Label {
    /// Its name.
    pub name: String,
    /// Its colour as six hex digits, without `#`.
    pub color: String,
}

/// The counts on the tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabCounts {
    /// Comments in the conversation and in review threads.
    pub conversation: u32,
    /// Commits.
    pub commits: u32,
    /// Checks on the head commit.
    pub checks: u32,
    /// Changed files.
    pub files: u32,
}

/// A comment on the conversation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrComment {
    /// Node id.
    pub id: String,
    /// The author.
    pub author: Person,
    /// The text, as Markdown source.
    pub body: String,
    /// When it was written, in seconds since the Unix epoch.
    pub created_at: i64,
    /// Its link.
    pub url: String,
    /// The author is an app (`github-actions`, `codecov`), not a person.
    pub bot: bool,
    /// Why it is hidden on GitHub ("outdated", "off topic"), when it is:
    /// GitHub folds it.
    pub minimized: Option<String>,    /// What the viewer may do with it, its reactions, whether it was edited.
    pub meta: CommentMeta,
}

/// A submitted review.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Review {
    /// Node id.
    pub id: String,
    /// The reviewer.
    pub author: Person,
    /// What it said.
    pub state: ReviewState,
    /// Its text, as Markdown source; may be empty.
    pub body: String,
    /// When it was submitted, in seconds since the Unix epoch.
    pub submitted_at: i64,
    /// The reviewer is an app, not a person.
    pub bot: bool,
    /// Why it is hidden on GitHub, when it is.
    pub minimized: Option<String>,    /// What the viewer may do with it, its reactions, whether it was edited.
    pub meta: CommentMeta,
    /// Its page ("…/pull/418#pullrequestreview-123"); empty when not read.
    pub url: String,
}

/// A comment in a review thread.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ThreadComment {
    /// Node id.
    pub id: String,
    /// The author.
    pub author: Person,
    /// The text, as Markdown source.
    pub body: String,
    /// When it was written, in seconds since the Unix epoch.
    pub created_at: i64,
    /// Part of the viewer's pending review: only they can see it.
    pub pending: bool,
    /// Its link.
    pub url: String,
    /// The author is an app, not a person.
    pub bot: bool,
    /// Why it is hidden on GitHub, when it is.
    pub minimized: Option<String>,    /// What the viewer may do with it, its reactions, whether it was edited.
    pub meta: CommentMeta,
}

/// A review thread on a line (or lines) of a file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReviewThread {
    /// Node id, which reply and resolve take.
    pub id: String,
    /// The file.
    pub path: String,
    /// The line in the current diff; `None` when the thread is outdated
    /// and the line is gone.
    pub line: Option<u32>,
    /// The first line of a multi-line thread.
    pub start_line: Option<u32>,
    /// The line where the thread was started, in the diff of that time.
    pub original_line: Option<u32>,
    /// Which side of the diff the line is on.
    pub side: Side,
    /// It was resolved.
    pub resolved: bool,
    /// The code changed since; the thread is about an older version.
    pub outdated: bool,
    /// The comments, oldest first.
    pub comments: Vec<ThreadComment>,
    /// The diff hunk GitHub keeps with the thread, ending at its line.
    pub diff_hunk: String,
    /// The last few lines of that hunk, for showing the thread's code.
    pub context: Vec<DiffLine>,
    /// The review its first comment belongs to.
    pub review_id: Option<String>,
}

impl ReviewThread {
    /// The thread is only in the viewer's pending review so far.
    pub fn pending(&self) -> bool {
        self.comments.first().is_some_and(|c| c.pending)
    }

    /// When it was started, in seconds since the Unix epoch.
    pub fn created_at(&self) -> i64 {
        self.comments.first().map_or(0, |c| c.created_at)
    }
}

/// An entry of the conversation timeline.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TimelineItem {
    /// Consecutive commits by one author ("you pushed 2 commits").
    Commits {
        /// Their author.
        author: Person,
        /// The commits, oldest first.
        commits: Vec<PrCommit>,
    },
    /// A submitted review; the threads it started follow it.
    Review(Review),
    /// A comment on the conversation.
    Comment(PrComment),
    /// A review thread, right after the review that started it.
    Thread(ReviewThread),
    /// This many entries between the first hundred and the last hundred
    /// were not read: they are on GitHub.
    Gap(u32),
}

impl TimelineItem {
    /// When it happened, in seconds since the Unix epoch (the last commit's
    /// time for a group of commits).
    pub fn time(&self) -> i64 {
        match self {
            TimelineItem::Commits { commits, .. } => commits.last().map_or(0, |c| c.time),
            TimelineItem::Review(r) => r.submitted_at,
            TimelineItem::Comment(c) => c.created_at,
            TimelineItem::Thread(t) => t.created_at(),
            TimelineItem::Gap(_) => 0,
        }
    }
}

/// Whether GitHub can merge the head into the base without conflicts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mergeable {
    /// No conflicts.
    Mergeable,
    /// Conflicts with the base branch.
    Conflicting,
    /// Not computed yet; ask again shortly.
    Unknown,
}

/// GitHub's merge state (`mergeStateStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MergeState {
    /// Mergeable, and every requirement is met.
    Clean,
    /// A requirement is not met (reviews, required checks, rules).
    Blocked,
    /// The head must be brought up to date with the base first.
    Behind,
    /// Conflicts.
    Dirty,
    /// Mergeable, but some checks that are not required fail.
    Unstable,
    /// Mergeable; pre-receive hooks run on merge.
    HasHooks,
    /// A draft.
    Draft,
    /// Not computed yet.
    Unknown,
}

/// Everything the Pull request screen shows.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PullRequestDetail {
    /// The row: number, title, state, author, branches, counts, checks and
    /// review summaries.
    pub summary: PullRequest,
    /// The description, as Markdown source.
    pub body: String,
    /// The head commit's SHA, to merge only what was shown.
    pub head_sha: String,
    /// The head branch's node id, to delete it after a merge; `None` once
    /// it is deleted or when it is in a fork.
    pub head_ref_id: Option<String>,
    /// The commits, oldest first (the first 100).
    pub commits: Vec<PrCommit>,
    /// How many commits there are in all.
    pub commit_count: u32,
    /// The head commit's checks, failing first, then pending, passed and
    /// skipped, each by name.
    pub checks: Vec<Check>,
    /// Reviewers: those who reviewed, in GitHub's order, then those asked.
    pub reviewers: Vec<Reviewer>,
    /// Labels.
    pub labels: Vec<Label>,
    /// The conversation in order: its first 100 entries and its last 100,
    /// with a [`TimelineItem::Gap`] between them when they do not meet.
    pub timeline: Vec<TimelineItem>,
    /// Every review thread (the first 100), the viewer's pending ones
    /// included, for the review screen.
    pub threads: Vec<ReviewThread>,
    /// Whether it merges cleanly.
    pub mergeable: Mergeable,
    /// GitHub's merge state.
    pub merge_state: MergeState,
    /// GitHub can rebase it onto the base.
    pub can_be_rebased: bool,
    /// The repository's allowed merge methods.
    pub merge_methods: MergeMethods,
    /// Approvals the base branch requires, when the account may see that.
    pub required_approvals: Option<u32>,
    /// The viewer's review in progress, if any.
    pub pending_review: Option<PendingReview>,
    /// The viewer's login.
    pub viewer: String,
    /// The description's reactions, whether it was edited, and whether
    /// the viewer may edit the title and the description.
    pub body_meta: CommentMeta,
    /// The viewer may close it, or reopen it.
    pub viewer_can_close: bool,
    pub viewer_can_reopen: bool,
    /// The repository's node id (creating a pull request takes it).
    pub repo_id: String,
    /// The account may push to the repository (re-run jobs, for one).
    pub viewer_can_push: bool,
    /// The account may triage the repository's pull requests (write,
    /// maintain or admin too): ask for reviews, take requests back.
    pub viewer_can_triage: bool,
    /// The repository deletes head branches after a merge: the merge
    /// box's "Delete branch" starts ticked.
    pub delete_branch_on_merge: bool,
    /// Auto-merge, when the repository allows it.
    pub auto_merge: AutoMerge,
    /// GitHub's commit message for a squash and for a merge commit.
    pub squash_message: MergeMessage,
    pub merge_message: MergeMessage,
    /// People GitHub suggests as reviewers, by login.
    pub suggested_reviewers: Vec<Person>,
}

impl PullRequestDetail {
    /// GitHub's commit message for `method`; a rebase writes none.
    pub fn merge_message(&self, method: MergeMethod) -> Option<&MergeMessage> {
        match method {
            MergeMethod::Squash => Some(&self.squash_message),
            MergeMethod::Merge => Some(&self.merge_message),
            MergeMethod::Rebase => None,
        }
    }

    /// The counts on the Conversation, Commits, Checks and Files tabs.
    pub fn tab_counts(&self) -> TabCounts {
        TabCounts {
            conversation: self.summary.comments,
            commits: self.commit_count,
            checks: self.checks.len().max(self.summary.checks.total as usize) as u32,
            files: self.summary.changed_files,
        }
    }

    /// The checks line: "1 failing, 1 passed".
    pub fn checks_line(&self) -> String {
        let count = |s: CheckState| self.checks.iter().filter(|c| c.state == s).count();
        let parts: Vec<String> = [(CheckState::Failed, "failing"), (CheckState::Pending, "pending"), (CheckState::Passed, "passed"), (CheckState::Skipped, "skipped"), (CheckState::Cancelled, "cancelled")]
            .iter()
            .filter(|&&(s, _)| count(s) > 0)
            .map(|&(s, word)| format!("{} {word}", count(s)))
            .collect();
        if parts.is_empty() { "No checks".into() } else { parts.join(", ") }
    }
}

/// One merge method in the merge box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeMethodOption {
    /// The method.
    pub method: MergeMethod,
    /// It can be chosen.
    pub available: bool,
    /// Why not, when it cannot: "branch has a merge commit", "not allowed
    /// in this repository".
    pub reason: Option<String>,
}

/// The merge box's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeBox {
    /// The three methods in order, each with whether it can be chosen.
    pub methods: Vec<MergeMethodOption>,
    /// The method preselected: the first available one.
    pub default: Option<MergeMethod>,
    /// Merging is blocked ("Blocked.").
    pub blocked: bool,
    /// Nothing stands in the way, nothing is failing, pending or still
    /// being checked ("Ready."): not blocked yet not ready says "Can
    /// merge.", with what is wrong, as GitHub lets a failing check that
    /// is not required be merged past.
    pub ready: bool,
    /// The sentence under it: why it is blocked, what is still pending, or
    /// that it is ready.
    pub message: String,
}

/// Fills the merge box from a pull request: which methods can be used and
/// why not, whether merging is blocked, and one sentence saying why, such
/// as "Build NyX.app is failing, and Kenji Mori’s review is still pending
/// (2 approvals required)."
pub fn merge_box(d: &PullRequestDetail) -> MergeBox {
    let pr = &d.summary;
    let open = pr.state.is_open();
    let has_merge_commit = d.commits.iter().any(|c| c.is_merge);
    let methods: Vec<MergeMethodOption> = MergeMethod::ALL
        .iter()
        .map(|&method| {
            let reason = if !d.merge_methods.allows(method) {
                Some("not allowed in this repository")
            } else if method == MergeMethod::Rebase && has_merge_commit {
                Some("branch has a merge commit")
            } else if method == MergeMethod::Rebase && !d.can_be_rebased && open {
                Some("cannot be rebased cleanly")
            } else {
                None
            };
            MergeMethodOption { method, available: open && reason.is_none(), reason: reason.map(String::from) }
        })
        .collect();
    let default = methods.iter().find(|m| m.available).map(|m| m.method);
    match pr.state {
        PrState::Merged => return MergeBox { methods, default: None, blocked: true, ready: false, message: "Merged.".into() },
        PrState::Closed => return MergeBox { methods, default: None, blocked: true, ready: false, message: "This pull request is closed.".into() },
        _ => {}
    }

    let mut reasons: Vec<String> = Vec::new();
    if pr.state == PrState::Draft {
        reasons.push("this is still a draft".into());
    }
    let conflicting = d.mergeable == Mergeable::Conflicting || d.merge_state == MergeState::Dirty;
    if conflicting {
        reasons.push(format!("the branch has conflicts with {}", pr.base));
    }
    let names = |state: CheckState| -> Vec<&str> { d.checks.iter().filter(|c| c.state == state).map(|c| c.name.as_str()).collect() };
    let failing = names(CheckState::Failed);
    let running = names(CheckState::Pending);
    match failing.as_slice() {
        [] => {}
        [one] => reasons.push(format!("{one} is failing")),
        [a, b] => reasons.push(format!("{a} and {b} are failing")),
        more => reasons.push(format!("{} checks are failing", more.len())),
    }
    if failing.is_empty() {
        match running.as_slice() {
            [] => {}
            [one] => reasons.push(format!("{one} is still running")),
            more => reasons.push(format!("{} checks are still running", more.len())),
        }
    }
    let with_state = |state: ReviewState| -> Vec<&str> { d.reviewers.iter().filter(|r| r.state == state).map(|r| r.who.display_name()).collect() };
    let changes = with_state(ReviewState::ChangesRequested);
    if !changes.is_empty() {
        reasons.push(format!("{} requested changes", join_and(&changes)));
    }
    let waiting = with_state(ReviewState::Pending);
    let approvals = d.reviewers.iter().filter(|r| r.state == ReviewState::Approved).count() as u32;
    let missing = d.required_approvals.filter(|&n| approvals < n);
    let approvals_text = |n: u32| if n == 1 { "1 approval".to_string() } else { format!("{n} approvals") };
    if !waiting.is_empty() {
        let mut text = match waiting.as_slice() {
            [one] => format!("{one}’s review is still pending"),
            more => format!("reviews from {} are still pending", join_and(more)),
        };
        if let Some(n) = missing {
            text.push_str(&format!(" ({} required)", approvals_text(n)));
        }
        reasons.push(text);
    } else if let Some(n) = missing {
        reasons.push(format!("it needs {} ({approvals} so far)", approvals_text(n)));
    }
    if d.merge_state == MergeState::Behind {
        reasons.push(format!("the branch is behind {}", pr.base));
    }

    let blocked = pr.state == PrState::Draft || conflicting || matches!(d.merge_state, MergeState::Blocked | MergeState::Behind | MergeState::Draft) || default.is_none();
    let ready = !blocked && reasons.is_empty() && !matches!(d.merge_state, MergeState::Unknown);
    let message = if !reasons.is_empty() {
        sentence(&reasons)
    } else {
        match d.merge_state {
            MergeState::Blocked => "A branch rule blocks merging.".into(),
            MergeState::Unknown => "GitHub is still checking whether this can be merged.".into(),
            _ if default.is_none() => "No merge method is allowed for this pull request.".into(),
            _ => "Ready to merge.".into(),
        }
    };
    MergeBox { methods, default, blocked, ready, message }
}

/// "A, and B." / "A, B, and C." with the first letter capitalized.
fn sentence(parts: &[String]) -> String {
    let mut text = match parts {
        [one] => one.clone(),
        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        [] => String::new(),
    };
    if let Some(first) = text.chars().next() {
        let upper: String = first.to_uppercase().collect();
        text.replace_range(..first.len_utf8(), &upper);
    }
    text.push('.');
    text
}

const DETAIL_QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    id squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed deleteBranchOnMerge autoMergeAllowed viewerPermission
    pullRequest(number: $number) {
      ...Pr
      body headRefOid
      lastEditedAt viewerCanUpdate viewerCanReact viewerCanClose viewerCanReopen viewerCanEnableAutoMerge viewerCanDisableAutoMerge
      reactionGroups { ...Reactions }
      autoMergeRequest { mergeMethod }
      squashTitle: viewerMergeHeadlineText(mergeType: SQUASH) squashBody: viewerMergeBodyText(mergeType: SQUASH)
      mergeTitle: viewerMergeHeadlineText(mergeType: MERGE) mergeBody: viewerMergeBodyText(mergeType: MERGE)
      suggestedReviewers { reviewer { login name } }
      requests: reviewRequests(first: 30) { nodes { requestedReviewer { __typename ... on User { login } ... on Team { combinedSlug } } } }
      headRef { id }
      baseRef { name refUpdateRule { requiredApprovingReviewCount } }
      mergeable mergeStateStatus canBeRebased
      labels(first: 30) { nodes { name color } }
      allCommits: commits(first: 100) { totalCount nodes { commit { oid message committedDate parents { totalCount } author { name user { login name } } } } }
      checkCommit: commits(last: 1) { nodes { commit { oid statusCheckRollup { state contexts(first: 100) { totalCount pageInfo { hasNextPage endCursor } nodes { ...Context } } } } } }
      timelineItems(first: 100, itemTypes: [PULL_REQUEST_COMMIT, PULL_REQUEST_REVIEW, ISSUE_COMMENT]) { totalCount: filteredCount pageInfo { hasNextPage endCursor } nodes { ...Item } }
      recent: timelineItems(last: 100, itemTypes: [PULL_REQUEST_COMMIT, PULL_REQUEST_REVIEW, ISSUE_COMMENT]) { nodes { ...Item } }
      reviewThreads(first: 100) { nodes { id isResolved isOutdated path line originalLine startLine diffSide
        comments(first: 50) { nodes { id body createdAt state diffHunk url isMinimized minimizedReason author { __typename login ... on User { name } } pullRequestReview { id } ...Meta } } } }
      pending: reviews(first: 1, states: [PENDING]) { nodes { id body comments(first: 100) { totalCount nodes { path } } } }
    }
  }
}
fragment Item on PullRequestTimelineItems { __typename
  ... on PullRequestCommit { id commit { oid message committedDate parents { totalCount } author { name user { login name } } } }
  ... on PullRequestReview { id state body submittedAt createdAt url isMinimized minimizedReason author { __typename login ... on User { name } } comments(first: 1) { totalCount nodes { replyTo { id } } } ...Meta }
  ... on IssueComment { id body createdAt url isMinimized minimizedReason author { __typename login ... on User { name } } ...Meta } }
fragment Meta on Comment { lastEditedAt ... on Updatable { viewerCanUpdate } ... on Deletable { viewerCanDelete } ... on Reactable { viewerCanReact reactionGroups { ...Reactions } } }
fragment Reactions on ReactionGroup { content viewerHasReacted reactors { totalCount } }
",
    context_fragment!(),
    pr_fragment!()
);

/// A check of the head commit, as the GraphQL fragment `Context`: the
/// detail's query and the query for the checks past its first page.
macro_rules! context_fragment {
    () => {
        "fragment Context on StatusCheckRollupContext { __typename
  ... on CheckRun { name status conclusion startedAt completedAt detailsUrl title summary isRequired(pullRequestNumber: $number)
    annotations(first: 1) { nodes { message title path } }
    databaseId checkSuite { app { name } workflowRun { databaseId workflow { name } } } }
  ... on StatusContext { context state description targetUrl createdAt isRequired(pullRequestNumber: $number) } }
"
    };
}
use context_fragment;

/// The head commit's checks after `$after`: a pull request with more than
/// the detail's first page of them (a monorepo's CI can have hundreds).
const CONTEXTS_QUERY: &str = concat!(
    "query($owner: String!, $name: String!, $number: Int!, $after: String!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      checkCommit: commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { ...Context } } } } } }
    }
  }
}
",
    context_fragment!()
);

/// Most checks read: past the first page, up to this many in all.
pub const MAX_CHECKS: usize = 500;

/// Where the detail's checks are, in its answer.
const CONTEXTS_AT: &str = "/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup/contexts";

pub(crate) fn contexts_request(owner: &str, name: &str, number: u32, after: &str) -> Request {
    Request::query(CONTEXTS_QUERY, json!({ "owner": owner, "name": name, "number": number, "after": after }))
}

/// The cursor of the next page of checks in `contexts` (a detail's or a
/// page's), if GitHub has more.
fn next_page(contexts: Option<&Value>) -> Option<String> {
    let info = contexts?.get("pageInfo")?;
    if info.get("hasNextPage").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    info.get("endCursor").and_then(Value::as_str).map(str::to_string)
}

/// Read the pages of checks after the first into `data` (a detail's
/// answer), through `page` (a query by cursor), until there are no more
/// or `MAX_CHECKS` are read: the header, the tab, the groups and "Show
/// all" then count the same checks. A page that fails leaves those read.
fn more_checks(data: &mut Value, mut page: impl FnMut(&str) -> Result<Value>) {
    let mut after = next_page(data.pointer(CONTEXTS_AT));
    while let Some(cursor) = after.take() {
        let have = data.pointer(&format!("{CONTEXTS_AT}/nodes")).and_then(Value::as_array).map_or(0, Vec::len);
        if have >= MAX_CHECKS {
            break;
        }
        let Ok(more) = page(&cursor) else {
            break;
        };
        let at = more.pointer(CONTEXTS_AT);
        after = next_page(at);
        let nodes = at.and_then(|c| c.get("nodes")).and_then(Value::as_array).cloned().unwrap_or_default();
        if nodes.is_empty() {
            break;
        }
        match data.pointer_mut(&format!("{CONTEXTS_AT}/nodes")).and_then(Value::as_array_mut) {
            Some(list) => list.extend(nodes.into_iter().take(MAX_CHECKS - have)),
            None => break,
        }
    }
}

pub(crate) fn detail_request(owner: &str, name: &str, number: u32) -> Request {
    Request::query(DETAIL_QUERY, json!({ "owner": owner, "name": name, "number": number }))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawGitActor {
    name: Option<String>,
    user: Option<RawActor>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawFullCommit {
    oid: String,
    message: String,
    committed_date: String,
    parents: Option<Nodes<Value>>,
    author: Option<RawGitActor>,
}

/// An author: a user, a bot (an app, such as `github-actions`), an
/// organization or a mannequin; `null` for a deleted account.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawAuthor {
    #[serde(rename = "__typename")]
    typename: String,
    login: String,
    name: Option<String>,
}

/// The person, and whether it is an app.
fn author(raw: Option<RawAuthor>) -> (Person, bool) {
    let bot = raw.as_ref().is_some_and(|a| a.typename == "Bot");
    (Person::from_raw(raw.map(|a| RawActor { login: a.login, name: a.name })), bot)
}

/// Why a comment is hidden on GitHub, in words ("off topic"), when it is.
fn minimized(is: bool, reason: Option<String>) -> Option<String> {
    is.then(|| reason.map(|r| r.to_lowercase().replace(['-', '_'], " ")).filter(|r| !r.trim().is_empty()).unwrap_or_else(|| "hidden".into()))
}

/// A reaction's count as GitHub sends it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawReactionGroup {
    content: String,
    viewer_has_reacted: bool,
    reactors: Option<Nodes<Value>>,
}

/// The `Meta` fragment: what the viewer may do with a comment.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawMeta {
    last_edited_at: Option<String>,
    viewer_can_update: bool,
    viewer_can_delete: bool,
    viewer_can_react: bool,
    reaction_groups: Option<Vec<RawReactionGroup>>,
}

fn reactions(groups: Option<Vec<RawReactionGroup>>) -> Vec<Reaction> {
    let mut out: Vec<Reaction> = groups
        .unwrap_or_default()
        .into_iter()
        .filter_map(|g| {
            let count = g.reactors.map_or(0, |r| r.total_count);
            ReactionContent::from_raw(&g.content).filter(|_| count > 0).map(|content| Reaction { content, count, viewer: g.viewer_has_reacted })
        })
        .collect();
    out.sort_by_key(|r| ReactionContent::ALL.iter().position(|&c| c == r.content));
    out
}

impl RawMeta {
    fn meta(self) -> CommentMeta {
        CommentMeta {
            can_update: self.viewer_can_update,
            can_delete: self.viewer_can_delete,
            can_react: self.viewer_can_react,
            edited: self.last_edited_at.is_some_and(|t| !t.is_empty()),
            reactions: reactions(self.reaction_groups),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawReviewComment {
    reply_to: Option<IdOnly>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawTimelineItem {
    #[serde(rename = "__typename")]
    typename: String,
    commit: Option<RawFullCommit>,
    id: String,
    state: String,
    body: String,
    submitted_at: Option<String>,
    created_at: Option<String>,
    url: String,
    is_minimized: bool,
    minimized_reason: Option<String>,
    author: Option<RawAuthor>,
    /// A review's first comment: whether it started a thread.
    comments: Option<Nodes<RawReviewComment>>,
    #[serde(flatten)]
    meta: RawMeta,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawThreadComment {
    id: String,
    body: String,
    created_at: String,
    state: String,
    diff_hunk: String,
    url: String,
    is_minimized: bool,
    minimized_reason: Option<String>,
    author: Option<RawAuthor>,
    pull_request_review: Option<IdOnly>,
    #[serde(flatten)]
    meta: RawMeta,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IdOnly {
    id: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawThread {
    id: String,
    is_resolved: bool,
    is_outdated: bool,
    path: String,
    line: Option<u32>,
    original_line: Option<u32>,
    start_line: Option<u32>,
    diff_side: Option<String>,
    comments: Option<Nodes<RawThreadComment>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLabel {
    name: String,
    color: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawDetail {
    body: String,
    head_ref_oid: String,
    head_ref: Option<IdOnly>,
    base_ref: Option<RawBranchRef>,
    mergeable: String,
    merge_state_status: String,
    can_be_rebased: bool,
    labels: Option<Nodes<RawLabel>>,
    all_commits: Option<Nodes<RawCommitNode<RawFullCommit>>>,
    check_commit: Option<Nodes<RawCommitNode<RawCheckCommit>>>,
    timeline_items: Option<Nodes<RawTimelineItem>>,
    recent: Option<Nodes<RawTimelineItem>>,
    review_threads: Option<Nodes<RawThread>>,
    pending: Option<Nodes<RawPending>>,
    review_requests: Option<Nodes<RawRequest>>,
    latest_reviews: Option<Nodes<RawLatestReview>>,
    #[serde(flatten)]
    meta: RawMeta,
    viewer_can_close: bool,
    viewer_can_reopen: bool,
    viewer_can_enable_auto_merge: bool,
    viewer_can_disable_auto_merge: bool,
    auto_merge_request: Option<RawAutoMerge>,
    squash_title: Option<String>,
    squash_body: Option<String>,
    merge_title: Option<String>,
    merge_body: Option<String>,
    suggested_reviewers: Option<Vec<Option<RawSuggested>>>,
    requests: Option<Nodes<RawHandleRequest>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawAutoMerge {
    merge_method: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSuggested {
    reviewer: Option<RawActor>,
}

/// A review request with what GitHub takes to name its reviewer.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawHandleRequest {
    requested_reviewer: Option<RawHandle>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawHandle {
    #[serde(rename = "__typename")]
    typename: String,
    login: Option<String>,
    combined_slug: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawRepoMerge {
    id: String,
    squash_merge_allowed: bool,
    merge_commit_allowed: bool,
    rebase_merge_allowed: bool,
    delete_branch_on_merge: bool,
    auto_merge_allowed: bool,
    viewer_permission: Option<String>,
}

fn commit_from_raw(c: RawFullCommit) -> PrCommit {
    let author = match c.author {
        Some(RawGitActor { user: Some(user), .. }) if !user.login.is_empty() => Person::from_raw(Some(user)),
        Some(RawGitActor { name: Some(name), .. }) => Person { login: name.clone(), name: Some(name) },
        _ => Person::from_raw(None),
    };
    PrCommit {
        subject: c.message.lines().next().unwrap_or_default().to_string(),
        sha: c.oid,
        author,
        time: parse_time(&c.committed_date).unwrap_or(0),
        is_merge: c.parents.is_some_and(|p| p.total_count > 1),
    }
}

fn check_from_raw(c: super::raw::RawContext) -> Check {
    let state = context_state(&c);
    let first_line = |s: &Option<String>| s.as_deref().and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).map(String::from);
    let annotation = c.annotations.as_ref().and_then(|a| a.nodes.iter().flatten().next()).map(|a| a.message.clone());
    let summary = first_line(&annotation).or_else(|| first_line(&c.title)).or_else(|| first_line(&c.summary)).or_else(|| first_line(&c.description));
    let started_at = c.started_at.as_deref().or(c.created_at.as_deref()).and_then(parse_time);
    let completed_at = c.completed_at.as_deref().and_then(parse_time);
    let workflow = c.check_suite.as_ref().and_then(|s| s.workflow_run.as_ref().and_then(|w| w.workflow.as_ref()).and_then(|w| w.name.clone()).or_else(|| s.app.as_ref().and_then(|a| a.name.clone())));
    Check {
        name: context_name(&c),
        workflow,
        state,
        required: c.is_required.unwrap_or(false),
        duration: match (started_at, completed_at) {
            (Some(s), Some(e)) if e >= s => Some(e - s),
            _ => None,
        },
        started_at,
        completed_at,
        summary,
        run: match (c.check_suite.as_ref().and_then(|s| s.workflow_run.as_ref()).and_then(|w| w.database_id), c.database_id) {
            (Some(run_id), Some(job_id)) if c.typename == "CheckRun" => Some(ActionsRun { run_id, job_id }),
            _ => None,
        },
        url: c.details_url.or(c.target_url).filter(|u| !u.is_empty()),
    }
}

fn thread_from_raw(t: RawThread) -> ReviewThread {
    let raw_comments: Vec<RawThreadComment> = items(t.comments);
    let diff_hunk = raw_comments.first().map(|c| c.diff_hunk.clone()).unwrap_or_default();
    let review_id = raw_comments.first().and_then(|c| c.pull_request_review.as_ref()).map(|r| r.id.clone()).filter(|id| !id.is_empty());
    let context = parse_diff(diff_hunk.as_bytes(), DiffLimits::default())
        .files
        .into_iter()
        .next()
        .and_then(|f| f.hunks.into_iter().last())
        .map(|h| {
            let skip = h.lines.len().saturating_sub(THREAD_CONTEXT);
            h.lines.into_iter().skip(skip).collect()
        })
        .unwrap_or_default();
    ReviewThread {
        id: t.id,
        path: t.path,
        line: t.line,
        start_line: t.start_line,
        original_line: t.original_line,
        side: if t.diff_side.as_deref() == Some("LEFT") { Side::Left } else { Side::Right },
        resolved: t.is_resolved,
        outdated: t.is_outdated,
        comments: raw_comments
            .into_iter()
            .map(|c| {
                let (who, bot) = author(c.author);
                let minimized = minimized(c.is_minimized, c.minimized_reason);
                ThreadComment { id: c.id, author: who, body: c.body, created_at: parse_time(&c.created_at).unwrap_or(0), pending: c.state == "PENDING", url: c.url, bot, minimized, meta: c.meta.meta() }
            })
            .collect(),
        diff_hunk,
        context,
        review_id,
    }
}

/// Reviewers: who reviewed (latest review each, the author's own replies
/// left out), then who is asked and has not answered. Someone asked again
/// after reviewing shows as pending. `teams` are the `org/slug` of the
/// teams asked, for the requests GitHub takes back by that name.
fn reviewers(requests: Vec<RawRequest>, reviews: Vec<RawLatestReview>, author: &str, teams: &[String]) -> Vec<Reviewer> {
    let mut out: Vec<Reviewer> = Vec::new();
    for r in reviews {
        let who = Person::from_raw(r.author);
        if who.login == author || r.state == "PENDING" || out.iter().any(|x| x.who.login == who.login) {
            continue;
        }
        let handle = who.login.clone();
        out.push(Reviewer { who, team: false, state: ReviewState::from_raw(&r.state), requested: false, handle });
    }
    for r in requests.into_iter().filter_map(|r| r.requested_reviewer) {
        let team = r.typename == "Team";
        let login = if team { r.slug.clone() } else { r.login.clone() }.unwrap_or_default();
        if login.is_empty() {
            continue;
        }
        let handle = match r.typename.as_str() {
            "User" => login.clone(),
            "Team" => teams.iter().find(|t| t.rsplit('/').next() == Some(login.as_str())).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        match out.iter_mut().find(|x| x.who.login == login && x.team == team) {
            Some(existing) => {
                existing.state = ReviewState::Pending;
                existing.requested = true;
            }
            None => out.push(Reviewer { who: Person { login, name: r.name.filter(|n| !n.is_empty()) }, team, state: ReviewState::Pending, requested: true, handle }),
        }
    }
    out
}

/// The timeline: commits grouped by author while consecutive, reviews
/// followed by the threads they started, comments, bots' included; the
/// viewer's pending review is left out, and so is an empty "commented"
/// review with no thread of its own whose comments are all replies (GitHub
/// makes one for every reply in a thread, and shows the reply in its
/// thread). `head` is the first entries, `tail` the last ones not in
/// `head`, and `gap` how many between them were not read. Threads whose
/// review is not in the timeline come last, oldest first.
fn build_timeline(head: Vec<RawTimelineItem>, gap: u32, tail: Vec<RawTimelineItem>, threads: &[ReviewThread]) -> Vec<TimelineItem> {
    let mut out: Vec<TimelineItem> = Vec::new();
    let mut placed = vec![false; threads.len()];
    // `None` is the place of the gap.
    for item in head.into_iter().map(Some).chain(std::iter::once(None)).chain(tail.into_iter().map(Some)) {
        let Some(item) = item else {
            if gap > 0 {
                out.push(TimelineItem::Gap(gap));
            }
            continue;
        };
        match item.typename.as_str() {
            "PullRequestCommit" => {
                let Some(commit) = item.commit else { continue };
                let commit = commit_from_raw(commit);
                match out.last_mut() {
                    Some(TimelineItem::Commits { author, commits }) if *author == commit.author => commits.push(commit),
                    _ => out.push(TimelineItem::Commits { author: commit.author.clone(), commits: vec![commit] }),
                }
            }
            "PullRequestReview" => {
                if item.state == "PENDING" {
                    continue;
                }
                let mine: Vec<usize> = threads.iter().enumerate().filter(|(i, t)| !placed[*i] && t.review_id.as_deref() == Some(item.id.as_str())).map(|(i, _)| i).collect();
                // It started a thread that is not among those read (past
                // the first 100): it is shown, as GitHub shows it.
                let starts_thread = item.comments.as_ref().is_some_and(|c| c.total_count > 0 && c.nodes.first().is_some_and(|n| n.as_ref().is_some_and(|n| n.reply_to.is_none())));
                if item.state == "COMMENTED" && item.body.trim().is_empty() && mine.is_empty() && !starts_thread {
                    continue;
                }
                let time = item.submitted_at.as_deref().or(item.created_at.as_deref()).and_then(parse_time).unwrap_or(0);
                let (who, bot) = author(item.author);
                let minimized = minimized(item.is_minimized, item.minimized_reason);
                let meta = item.meta.meta();
                out.push(TimelineItem::Review(Review { id: item.id, author: who, state: ReviewState::from_raw(&item.state), body: item.body, submitted_at: time, bot, minimized, meta, url: item.url }));
                for i in mine {
                    placed[i] = true;
                    out.push(TimelineItem::Thread(threads[i].clone()));
                }
            }
            "IssueComment" => {
                let (who, bot) = author(item.author);
                out.push(TimelineItem::Comment(PrComment {
                    id: item.id,
                    author: who,
                    body: item.body,
                    created_at: item.created_at.as_deref().and_then(parse_time).unwrap_or(0),
                    url: item.url,
                    bot,
                    minimized: minimized(item.is_minimized, item.minimized_reason),
                    meta: item.meta.meta(),
                }));
            }
            _ => {}
        }
    }
    let mut rest: Vec<&ReviewThread> = threads.iter().enumerate().filter(|(i, t)| !placed[*i] && !t.pending()).map(|(_, t)| t).collect();
    rest.sort_by_key(|t| t.created_at());
    out.extend(rest.into_iter().cloned().map(TimelineItem::Thread));
    out
}

fn check_rank(state: CheckState) -> u8 {
    match state {
        CheckState::Failed => 0,
        CheckState::Pending => 1,
        CheckState::Passed => 2,
        CheckState::Skipped => 3,
        CheckState::Cancelled => 4,
    }
}

pub(crate) fn parse_detail(data: &Value) -> Result<PullRequestDetail> {
    let viewer = data.pointer("/viewer/login").and_then(Value::as_str).unwrap_or_default().to_string();
    let repo: RawRepoMerge = at(data, &["repository"])?;
    let raw_pr: RawPr = at(data, &["repository", "pullRequest"])?;
    let raw: RawDetail = at(data, &["repository", "pullRequest"])?;
    let summary = pr_from_raw(raw_pr, &viewer).ok_or_else(|| crate::Error::NotFound("GitHub sent no pull request".into()))?;

    let commits_conn = raw.all_commits;
    let commit_count = commits_conn.as_ref().map_or(0, |c| c.total_count);
    let commits: Vec<PrCommit> = commits_conn.map(|c| c.items().map(|n| commit_from_raw(n.commit)).collect()).unwrap_or_default();

    let contexts = raw.check_commit.and_then(|c| c.items().last()).and_then(|n| n.commit.status_check_rollup).and_then(|r| r.contexts);
    // Of several runs of one check, the latest decides, as on GitHub.
    let mut checks: Vec<Check> = contexts.map(|c| latest_runs(c.nodes.into_iter().flatten().collect()).into_iter().map(check_from_raw).collect()).unwrap_or_default();
    checks.sort_by(|a, b| check_rank(a.state).cmp(&check_rank(b.state)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));

    let teams: Vec<String> = items(raw.requests).into_iter().filter_map(|r| r.requested_reviewer).filter(|r| r.typename == "Team").filter_map(|r| r.combined_slug).collect();
    let threads: Vec<ReviewThread> = items(raw.review_threads).into_iter().map(thread_from_raw).collect();
    // The first 100 entries and the last 100: on a long pull request (a
    // bot reviewing every push fills it fast) the newest are the ones read
    // most, and what lies between them is counted.
    let first = raw.timeline_items;
    let more = first.as_ref().is_some_and(|t| t.page_info.as_ref().is_some_and(|p| p.has_next_page));
    let count = first.as_ref().map_or(0, |t| t.total_count) as usize;
    let head: Vec<RawTimelineItem> = items(first);
    let tail: Vec<RawTimelineItem> = if more {
        let seen: std::collections::HashSet<String> = head.iter().map(|i| i.id.clone()).filter(|id| !id.is_empty()).collect();
        items(raw.recent).into_iter().filter(|i| i.id.is_empty() || !seen.contains(&i.id)).collect()
    } else {
        Vec::new()
    };
    // Unknown how many when only the first page came: at least one.
    let gap = if more { count.saturating_sub(head.len() + tail.len()).max(usize::from(tail.is_empty())) as u32 } else { 0 };
    let timeline = build_timeline(head, gap, tail, &threads);

    Ok(PullRequestDetail {
        body: raw.body,
        head_sha: raw.head_ref_oid,
        head_ref_id: raw.head_ref.map(|r| r.id).filter(|id| !id.is_empty() && !summary.from_fork),
        commits,
        commit_count,
        checks,
        reviewers: reviewers(items(raw.review_requests), items(raw.latest_reviews), &summary.author.login, &teams),
        labels: items(raw.labels).into_iter().map(|l| Label { name: l.name, color: l.color }).collect(),
        timeline,
        threads,
        mergeable: match raw.mergeable.as_str() {
            "MERGEABLE" => Mergeable::Mergeable,
            "CONFLICTING" => Mergeable::Conflicting,
            _ => Mergeable::Unknown,
        },
        merge_state: match raw.merge_state_status.as_str() {
            "CLEAN" => MergeState::Clean,
            "BLOCKED" => MergeState::Blocked,
            "BEHIND" => MergeState::Behind,
            "DIRTY" => MergeState::Dirty,
            "UNSTABLE" => MergeState::Unstable,
            "HAS_HOOKS" => MergeState::HasHooks,
            "DRAFT" => MergeState::Draft,
            _ => MergeState::Unknown,
        },
        can_be_rebased: raw.can_be_rebased,
        merge_methods: MergeMethods { squash: repo.squash_merge_allowed, merge: repo.merge_commit_allowed, rebase: repo.rebase_merge_allowed },
        required_approvals: raw.base_ref.and_then(|b| b.ref_update_rule).and_then(|r| r.required_approving_review_count),
        pending_review: items(raw.pending).into_iter().next().map(PendingReview::from_raw),
        viewer,
        body_meta: raw.meta.meta(),
        viewer_can_close: raw.viewer_can_close,
        viewer_can_reopen: raw.viewer_can_reopen,
        repo_id: repo.id,
        viewer_can_push: matches!(repo.viewer_permission.as_deref(), Some("ADMIN" | "MAINTAIN" | "WRITE")),
        viewer_can_triage: matches!(repo.viewer_permission.as_deref(), Some("ADMIN" | "MAINTAIN" | "WRITE" | "TRIAGE")),
        delete_branch_on_merge: repo.delete_branch_on_merge,
        auto_merge: AutoMerge {
            allowed: repo.auto_merge_allowed,
            enabled: raw.auto_merge_request.map(|a| match a.merge_method.as_str() {
                "MERGE" => MergeMethod::Merge,
                "REBASE" => MergeMethod::Rebase,
                _ => MergeMethod::Squash,
            }),
            can_enable: raw.viewer_can_enable_auto_merge,
            can_disable: raw.viewer_can_disable_auto_merge,
        },
        squash_message: MergeMessage { title: raw.squash_title.unwrap_or_default(), body: raw.squash_body.unwrap_or_default() },
        merge_message: MergeMessage { title: raw.merge_title.unwrap_or_default(), body: raw.merge_body.unwrap_or_default() },
        suggested_reviewers: raw.suggested_reviewers.unwrap_or_default().into_iter().flatten().filter_map(|s| s.reviewer).map(|r| Person::from_raw(Some(r))).filter(|p| !p.login.is_empty()).collect(),
        summary,
    })
}

impl GitHub {
    /// Everything the Pull request screen shows, in one request.
    /// [`Error::NotFound`](crate::Error::NotFound) when there is no such
    /// pull request.
    pub fn pull_request(&self, number: u32) -> Result<PullRequestDetail> {
        let mut data = self.graphql(&detail_request(&self.owner, &self.name, number))?;
        more_checks(&mut data, |after| self.graphql(&contexts_request(&self.owner, &self.name, number, after)));
        parse_detail(&data)
    }

    /// People who can be asked to review here (and assigned), those whose
    /// login or name matches `query` (all when it is empty), at most 30.
    pub fn assignable_users(&self, query: &str) -> Result<Vec<Person>> {
        let data = self.graphql(&assignable_request(&self.owner, &self.name, query))?;
        let nodes: Vec<Option<RawActor>> = super::raw::at(&data, &["repository", "assignableUsers", "nodes"])?;
        Ok(nodes.into_iter().flatten().filter(|a| !a.login.is_empty()).map(|a| Person::from_raw(Some(a))).collect())
    }
}

pub(crate) fn assignable_request(owner: &str, name: &str, query: &str) -> Request {
    Request::query(
        "query($owner: String!, $name: String!, $q: String) { repository(owner: $owner, name: $name) { assignableUsers(first: 30, query: $q) { nodes { login name } } } }",
        json!({ "owner": owner, "name": name, "q": query }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::LineKind;
    use crate::github::list::tests::fixture;

    fn detail() -> PullRequestDetail {
        parse_detail(&fixture("pr-418.json")).unwrap()
    }

    #[test]
    fn request() {
        let req = detail_request("nyx-term", "nyx", 418);
        assert_eq!(req.variables, json!({ "owner": "nyx-term", "name": "nyx", "number": 418 }));
        assert!(!req.mutation);
    }

    #[test]
    fn header_body_commits_and_labels() {
        let d = detail();
        assert_eq!(d.summary.number, 418);
        assert_eq!(d.summary.title, "Add fuzzy history palette (⌃R) with per-directory ranking");
        assert!(d.body.starts_with("Adds a history palette on ⌃R."));
        assert_eq!(d.head_sha, "a3f9c21e0b5c4d0f8e7a6b5c4d3e2f1a0b9c8d7e");
        assert_eq!(d.head_ref_id.as_deref(), Some("REF_kwDOAAAAAM5feat"));
        assert_eq!(d.commit_count, 4);
        assert_eq!(d.commits.len(), 4);
        assert_eq!(d.commits[3].subject, "Rank history entries by directory before recency", "the subject is the first line, never GitHub's cut headline");
        assert_eq!(d.commits[0].author.display_name(), "You Dev");
        assert_eq!(d.commits[1].author, Person { login: "Laptop Name".into(), name: Some("Laptop Name".into()) }, "an email with no account");
        assert!(d.commits.iter().all(|c| !c.is_merge));
        assert_eq!(d.labels, [Label { name: "feature".into(), color: "a2eeef".into() }, Label { name: "ui".into(), color: "c5def5".into() }, Label { name: "palette".into(), color: "fbca04".into() }]);
        assert_eq!(d.tab_counts(), TabCounts { conversation: 6, commits: 4, checks: 2, files: 9 });
        assert_eq!(d.viewer, "you-dev");
    }

    /// More checks than a page: the pages after the first are read by
    /// cursor and added, up to `MAX_CHECKS`, so every count agrees.
    #[test]
    fn checks_past_the_first_page_are_read() {
        let run = |i: usize| json!({ "__typename": "StatusContext", "context": format!("ci/{i:03}"), "state": "SUCCESS", "description": null, "targetUrl": null, "createdAt": "2024-05-01T10:00:00Z", "isRequired": false });
        let page = |from: usize, n: usize, more: bool| json!({ "pageInfo": { "hasNextPage": more, "endCursor": format!("c{}", from + n) }, "nodes": (from..from + n).map(run).collect::<Vec<_>>() });
        let mut data = fixture("pr-418.json");
        *data.pointer_mut(CONTEXTS_AT).unwrap() = page(0, 100, true);
        let mut asked = Vec::new();
        more_checks(&mut data, |after| {
            asked.push(after.to_string());
            let from: usize = after[1..].parse().unwrap();
            let mut answer = json!({ "repository": { "pullRequest": { "checkCommit": { "nodes": [{ "commit": { "statusCheckRollup": {} } }] } } } });
            *answer.pointer_mut("/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup").unwrap() = json!({ "contexts": page(from, if from < 200 { 100 } else { 2 }, from < 200) });
            Ok(answer)
        });
        assert_eq!(asked, ["c100", "c200"]);
        let d = parse_detail(&data).unwrap();
        assert_eq!(d.checks.len(), 202);
        assert_eq!(d.checks_line(), "202 passed");
        // No more than `MAX_CHECKS`, however many GitHub has.
        let mut data = fixture("pr-418.json");
        *data.pointer_mut(CONTEXTS_AT).unwrap() = page(0, 100, true);
        more_checks(&mut data, |after| {
            let from: usize = after[1..].parse().unwrap();
            let mut answer = json!({ "repository": { "pullRequest": { "checkCommit": { "nodes": [{ "commit": { "statusCheckRollup": {} } }] } } } });
            *answer.pointer_mut("/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup").unwrap() = json!({ "contexts": page(from, 100, true) });
            Ok(answer)
        });
        assert_eq!(parse_detail(&data).unwrap().checks.len(), MAX_CHECKS);
    }

    #[test]
    fn checks_failing_first() {
        let d = detail();
        assert_eq!(d.checks_line(), "1 failing, 1 passed");
        let build = &d.checks[0];
        assert_eq!(build.name, "Build NyX.app");
        assert_eq!(build.state, CheckState::Failed);
        assert_eq!(build.duration, Some(108));
        assert_eq!(build.summary.as_deref(), Some("error[E0432]: unresolved import `nyx_ui::palette::Ranker`"));
        assert_eq!(build.workflow.as_deref(), Some("CI"));
        assert!(build.required);
        assert_eq!(build.url.as_deref(), Some("https://github.com/nyx-term/nyx/actions/runs/1/job/11"));
        let test = &d.checks[1];
        assert_eq!((test.name.as_str(), test.state, test.duration, test.summary.as_deref()), ("Test", CheckState::Passed, Some(192), Some("214 tests")));
    }

    #[test]
    fn reviewers_and_pending_review() {
        let d = detail();
        let shown: Vec<(&str, ReviewState)> = d.reviewers.iter().map(|r| (r.who.display_name(), r.state)).collect();
        assert_eq!(shown, [("Zoë Ångström", ReviewState::Approved), ("Kenji Mori", ReviewState::Pending)], "the author's own reply review is not a reviewer");
        let pending = d.pending_review.as_ref().unwrap();
        assert_eq!((pending.comments, pending.files), (1, 1));
        assert_eq!(pending.summary(), "1 comment on 1 file");
    }

    #[test]
    fn timeline_in_order_with_threads_under_their_review() {
        let d = detail();
        let kinds: Vec<String> = d
            .timeline
            .iter()
            .map(|item| match item {
                TimelineItem::Commits { author, commits } => format!("commits {} {}", author.login, commits.len()),
                TimelineItem::Review(r) => format!("review {} {:?}", r.author.login, r.state),
                TimelineItem::Comment(c) => format!("comment {}", c.author.login),
                TimelineItem::Thread(t) => format!("thread {}:{}", t.path, t.line.or(t.original_line).unwrap_or(0)),
                TimelineItem::Gap(n) => format!("gap {n}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "commits you-dev 1",
                "commits Laptop Name 1",
                "commits you-dev 2",
                "review zoe-a Approved",
                "thread crates/nyx-ui/src/palette/rank.rs:18",
                "comment priya-n",
                "thread crates/nyx-ui/src/palette/view.rs:4",
            ]
        );
        assert!(!d.timeline.iter().any(|i| matches!(i, TimelineItem::Gap(_))));
        let TimelineItem::Review(review) = &d.timeline[3] else { panic!() };
        assert_eq!(review.body, "Ranking reads well. One question about the bonus weight inline.");
        let TimelineItem::Thread(thread) = &d.timeline[4] else { panic!() };
        assert_eq!(thread.id, "PRRT_kwDOAAAAAM5rank");
        assert_eq!(thread.side, Side::Right);
        assert!(!thread.resolved && !thread.outdated && !thread.pending());
        let comments: Vec<(&str, &str)> = thread.comments.iter().map(|c| (c.author.login.as_str(), c.body.as_str())).collect();
        assert_eq!(comments[0], ("zoe-a", "Could DIR_BONUS come from config? 0.35 feels tuned for your shell history, not everyone’s."));
        assert_eq!(comments[1].0, "you-dev");
        let context: Vec<(Option<u32>, &str, LineKind)> = thread.context.iter().map(|l| (l.new_line, l.text.as_str(), l.kind)).collect();
        assert_eq!(
            context,
            [
                (Some(15), "", LineKind::Context),
                (Some(16), "/// Extra weight for entries run in the current directory.", LineKind::Added),
                (Some(17), "// tuned on one shell history", LineKind::Added),
                (Some(18), "const DIR_BONUS: f32 = 0.35;", LineKind::Added),
            ]
        );
        assert_eq!(d.threads.len(), 3, "the pending thread is kept for the review screen");
        let pending = d.threads.iter().find(|t| t.pending()).unwrap();
        assert_eq!(pending.path, "crates/nyx-ui/src/palette/store.rs");
        let TimelineItem::Thread(resolved) = &d.timeline[6] else { panic!() };
        assert!(resolved.resolved && resolved.outdated && resolved.line.is_none());
    }

    #[test]
    fn merge_box_blocked_with_reasons() {
        let d = detail();
        let mb = merge_box(&d);
        assert!(mb.blocked);
        assert_eq!(mb.message, "Build NyX.app is failing, and Kenji Mori’s review is still pending (2 approvals required).");
        assert_eq!(mb.default, Some(MergeMethod::Squash));
        let methods: Vec<(MergeMethod, bool, Option<&str>)> = mb.methods.iter().map(|m| (m.method, m.available, m.reason.as_deref())).collect();
        assert_eq!(methods, [(MergeMethod::Squash, true, None), (MergeMethod::Merge, true, None), (MergeMethod::Rebase, false, Some("cannot be rebased cleanly"))]);
    }

    fn with(edit: impl FnOnce(&mut PullRequestDetail)) -> MergeBox {
        let mut d = detail();
        edit(&mut d);
        merge_box(&d)
    }

    #[test]
    fn merge_box_cases() {
        // Everything passing and approved.
        let ready = with(|d| {
            d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
            d.reviewers.retain(|r| r.state == ReviewState::Approved);
            d.required_approvals = Some(1);
            d.merge_state = MergeState::Clean;
            d.mergeable = Mergeable::Mergeable;
            d.can_be_rebased = true;
        });
        assert_eq!((ready.blocked, ready.ready, ready.message.as_str()), (false, true, "Ready to merge."));
        assert!(ready.methods.iter().all(|m| m.available));

        // A check that is not required failed: it can be merged past it,
        // but it is not "Ready." with a failing check under it.
        let unstable = with(|d| {
            d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
            d.checks[0].state = CheckState::Failed;
            d.reviewers.retain(|r| r.state == ReviewState::Approved);
            d.required_approvals = Some(1);
            d.merge_state = MergeState::Unstable;
        });
        assert!(!unstable.blocked && !unstable.ready, "{}", unstable.message);
        assert!(unstable.message.ends_with("is failing."), "{}", unstable.message);
        // A cancelled run is no failure.
        let cancelled = with(|d| {
            d.checks.iter_mut().for_each(|c| c.state = CheckState::Passed);
            d.checks[0].state = CheckState::Cancelled;
            d.reviewers.retain(|r| r.state == ReviewState::Approved);
            d.required_approvals = Some(1);
            d.merge_state = MergeState::Clean;
        });
        assert_eq!((cancelled.ready, cancelled.message.as_str()), (true, "Ready to merge."));

        let rebase_off = with(|d| d.commits[1].is_merge = true);
        assert_eq!(rebase_off.methods[2].reason.as_deref(), Some("branch has a merge commit"));

        let repo_rules = with(|d| d.merge_methods.squash = false);
        assert_eq!(repo_rules.methods[0].reason.as_deref(), Some("not allowed in this repository"));
        assert_eq!(repo_rules.default, Some(MergeMethod::Merge));

        let conflicts = with(|d| {
            d.checks.clear();
            d.reviewers.clear();
            d.mergeable = Mergeable::Conflicting;
            d.merge_state = MergeState::Dirty;
            d.required_approvals = Some(2);
        });
        assert!(conflicts.blocked);
        assert_eq!(conflicts.message, "The branch has conflicts with main, and it needs 2 approvals (0 so far).");

        let several = with(|d| {
            d.summary.state = PrState::Draft;
            d.checks.iter_mut().for_each(|c| c.state = CheckState::Pending);
            d.reviewers[0].state = ReviewState::ChangesRequested;
            d.required_approvals = None;
            d.merge_state = MergeState::Behind;
        });
        assert_eq!(several.message, "This is still a draft, 2 checks are still running, Zoë Ångström requested changes, Kenji Mori’s review is still pending, and the branch is behind main.");

        let merged = with(|d| d.summary.state = PrState::Merged);
        assert_eq!((merged.blocked, merged.message.as_str(), merged.default), (true, "Merged.", None));
        assert!(merged.methods.iter().all(|m| !m.available));

        let unknown = with(|d| {
            d.checks.clear();
            d.reviewers.clear();
            d.required_approvals = None;
            d.merge_state = MergeState::Unknown;
            d.mergeable = Mergeable::Unknown;
        });
        assert_eq!((unknown.blocked, unknown.message.as_str()), (false, "GitHub is still checking whether this can be merged."));
    }

    #[test]
    fn reviewers_from_reviews_and_requests() {
        let review = |state: &str, login: &str| RawLatestReview { state: state.into(), submitted_at: None, author: Some(RawActor { login: login.into(), name: None }) };
        let request = |typename: &str, login: Option<&str>, slug: Option<&str>, name: Option<&str>| RawRequest {
            requested_reviewer: Some(super::super::raw::RawReviewer { typename: typename.into(), login: login.map(String::from), slug: slug.map(String::from), name: name.map(String::from) }),
        };
        let list = reviewers(
            vec![request("User", Some("kenji-m"), None, None), request("Team", None, Some("core"), Some("Core")), request("Bot", Some("helper-bot"), None, None), RawRequest { requested_reviewer: None }],
            vec![review("CHANGES_REQUESTED", "kenji-m"), review("COMMENTED", "author"), review("DISMISSED", "priya-n"), review("APPROVED", "zoe-a")],
            "author",
            &["nyx-term/core".to_string()],
        );
        assert_eq!(list.iter().map(|r| (r.handle.as_str(), r.requested)).collect::<Vec<_>>(), [("kenji-m", true), ("priya-n", false), ("zoe-a", false), ("nyx-term/core", true), ("", true)]);
        let shown: Vec<(&str, bool, ReviewState)> = list.iter().map(|r| (r.who.display_name(), r.team, r.state)).collect();
        assert_eq!(
            shown,
            [
                ("kenji-m", false, ReviewState::Pending),
                ("priya-n", false, ReviewState::Dismissed),
                ("zoe-a", false, ReviewState::Approved),
                ("Core", true, ReviewState::Pending),
                ("helper-bot", false, ReviewState::Pending),
            ],
            "asked again after requesting changes shows as pending"
        );
    }

    /// What the viewer may do with each comment, the reactions, "edited",
    /// the merge messages, auto-merge, Actions ids and review requests, in
    /// the shapes GitHub sent for a public pull request (checked with a
    /// read-only query).
    #[test]
    fn assignable_people_are_asked_with_the_text_in_variables() {
        let body: Value = serde_json::from_slice(&assignable_request("nyx-term", "nyx", "ma\"} x").body()).unwrap();
        assert!(body["query"].as_str().unwrap().contains("assignableUsers(first: 30, query: $q)"));
        assert_eq!(body["variables"], json!({ "owner": "nyx-term", "name": "nyx", "q": "ma\"} x" }));
    }

    #[test]
    fn permissions_reactions_and_more() {
        let mut data = fixture("pr-418.json");
        let groups = json!([
            { "content": "THUMBS_UP", "viewerHasReacted": true, "reactors": { "totalCount": 2 } },
            { "content": "LAUGH", "viewerHasReacted": false, "reactors": { "totalCount": 0 } },
            { "content": "EYES", "viewerHasReacted": false, "reactors": { "totalCount": 1 } }
        ]);
        let pr = data.pointer_mut("/repository/pullRequest").unwrap();
        pr["viewerCanUpdate"] = json!(true);
        pr["viewerCanReact"] = json!(true);
        pr["viewerCanClose"] = json!(true);
        pr["lastEditedAt"] = json!("2025-10-27T15:44:09Z");
        pr["reactionGroups"] = groups.clone();
        pr["autoMergeRequest"] = json!({ "mergeMethod": "REBASE" });
        pr["viewerCanDisableAutoMerge"] = json!(true);
        pr["squashTitle"] = json!("Add fuzzy history palette (#418)");
        pr["squashBody"] = json!("* Rank history");
        pr["mergeTitle"] = json!("Merge pull request #418 from you-dev/feat/history-palette");
        pr["suggestedReviewers"] = json!([{ "reviewer": { "login": "priya-n", "name": "Priya N" } }, null]);
        pr["requests"] = json!({ "nodes": [{ "requestedReviewer": { "__typename": "User", "login": "kenji-m" } }] });
        for n in pr["timelineItems"]["nodes"].as_array_mut().unwrap() {
            if n["__typename"] == "IssueComment" {
                n["viewerCanUpdate"] = json!(true);
                n["viewerCanDelete"] = json!(true);
                n["reactionGroups"] = groups.clone();
            }
        }
        let first = pr.pointer_mut("/checkCommit/nodes/0/commit/statusCheckRollup/contexts/nodes/1").unwrap();
        first["databaseId"] = json!(11);
        first["checkSuite"]["workflowRun"]["databaseId"] = json!(1);
        data["repository"]["id"] = json!("R_1");
        data["repository"]["deleteBranchOnMerge"] = json!(true);
        data["repository"]["autoMergeAllowed"] = json!(true);
        data["repository"]["viewerPermission"] = json!("WRITE");
        let d = parse_detail(&data).unwrap();
        let meta = &d.body_meta;
        assert!(meta.can_update && meta.can_react && meta.edited && !meta.can_delete);
        let shown: Vec<(&str, u32, bool)> = meta.reactions.iter().map(|r| (r.content.emoji(), r.count, r.viewer)).collect();
        assert_eq!(shown, [("👍", 2, true), ("👀", 1, false)], "only those with people, in the picker's order");
        assert!(d.viewer_can_close && !d.viewer_can_reopen && d.viewer_can_push && d.delete_branch_on_merge);
        assert_eq!(d.repo_id, "R_1");
        assert_eq!(d.auto_merge, AutoMerge { allowed: true, enabled: Some(MergeMethod::Rebase), can_enable: false, can_disable: true });
        assert_eq!(d.merge_message(MergeMethod::Squash).map(|m| (m.title.as_str(), m.body.as_str())), Some(("Add fuzzy history palette (#418)", "* Rank history")));
        assert_eq!(d.merge_message(MergeMethod::Merge).map(|m| m.body.as_str()), Some(""));
        assert_eq!(d.merge_message(MergeMethod::Rebase), None);
        assert_eq!(d.suggested_reviewers.iter().map(|p| p.login.as_str()).collect::<Vec<_>>(), ["priya-n"]);
        assert_eq!(d.checks[0].run, Some(ActionsRun { run_id: 1, job_id: 11 }));
        assert_eq!(d.checks[1].run, None, "no ids: not an Actions job to re-run");
        let comment = d.timeline.iter().find_map(|i| if let TimelineItem::Comment(c) = i { Some(c) } else { None }).unwrap();
        assert!(comment.meta.can_update && comment.meta.can_delete && !comment.meta.edited);
        assert_eq!(comment.meta.reactions.len(), 2);
        let kenji = d.reviewers.iter().find(|r| r.who.login == "kenji-m").unwrap();
        assert!(kenji.requested);
        assert_eq!(kenji.handle, "kenji-m");
        let zoe = d.reviewers.iter().find(|r| r.who.login == "zoe-a").unwrap();
        assert!(!zoe.requested && zoe.handle == "zoe-a");
        // Fields an older answer lacks: nothing allowed, nothing shown.
        let plain = detail();
        assert_eq!(plain.body_meta, CommentMeta::default());
        assert_eq!(plain.auto_merge, AutoMerge::default());
        assert!(plain.checks.iter().all(|c| c.run.is_none()));
        assert_eq!([ReactionContent::ThumbsUp, ReactionContent::Heart].map(ReactionContent::emoji), ["👍", "❤️"]);
    }

    #[test]
    fn missing_pull_request_is_not_found() {
        let data = json!({ "viewer": { "login": "you-dev" }, "repository": { "squashMergeAllowed": true, "pullRequest": null } });
        assert!(matches!(parse_detail(&data), Err(crate::Error::NotFound(_))));
    }

    fn entries(d: &PullRequestDetail) -> Vec<String> {
        d.timeline
            .iter()
            .map(|item| match item {
                TimelineItem::Commits { commits, .. } => format!("commits {}", commits.len()),
                TimelineItem::Review(r) => format!("review {}{} {:?}", r.author.login, if r.bot { " (bot)" } else { "" }, r.state),
                TimelineItem::Comment(c) => format!("comment {}{}", c.author.login, if c.bot { " (bot)" } else { "" }),
                TimelineItem::Thread(t) => format!("thread {}", t.comments.first().map_or("", |c| c.author.login.as_str())),
                TimelineItem::Gap(n) => format!("gap {n}"),
            })
            .collect()
    }

    /// Bots' comments and reviews, as GitHub sent them for public pull
    /// requests (bodies cut, people's logins made up): every one is in the
    /// timeline, marked as a bot's, its body whole.
    #[test]
    fn bot_comments_and_reviews_are_in_the_timeline() {
        let d = parse_detail(&fixture("pr-bots.json")).unwrap();
        assert_eq!(
            entries(&d),
            [
                "commits 1",
                "comment vs-code-issue-moderation (bot)",
                "review copilot-pull-request-reviewer (bot) Commented",
                "thread copilot-pull-request-reviewer",
                "commits 1",
                "comment chatgpt-codex-connector (bot)",
                "comment codecov (bot)",
                "comment coderabbitai (bot)",
                "comment github-actions (bot)",
            ]
        );
        let TimelineItem::Review(review) = &d.timeline[2] else { panic!() };
        assert!(review.body.contains("Changes recommended"));
        let TimelineItem::Thread(thread) = &d.timeline[3] else { panic!() };
        let bots: Vec<(&str, bool)> = thread.comments.iter().map(|c| (c.author.login.as_str(), c.bot)).collect();
        assert_eq!(bots[0], ("copilot-pull-request-reviewer", true));
        assert!(bots[1..].iter().all(|&(_, bot)| !bot), "people's replies are not bots': {bots:?}");
        for item in &d.timeline {
            if let TimelineItem::Comment(c) = item {
                assert!(c.body.len() > 200 && c.minimized.is_none() && !c.url.is_empty(), "{c:?}");
            }
        }
    }

    /// A deleted app's comment (no author) is the ghost's; a hidden one
    /// says why, and is still there.
    #[test]
    fn deleted_and_hidden_comments_stay() {
        let mut data = fixture("pr-bots.json");
        let nodes = data.pointer_mut("/repository/pullRequest/timelineItems/nodes").unwrap().as_array_mut().unwrap();
        nodes[1]["author"] = Value::Null;
        nodes[4]["isMinimized"] = json!(true);
        nodes[4]["minimizedReason"] = json!("OFF_TOPIC");
        nodes[5]["isMinimized"] = json!(true);
        nodes[5]["minimizedReason"] = json!("outdated");
        let d = parse_detail(&data).unwrap();
        let comments: Vec<(&str, bool, Option<&str>)> = d
            .timeline
            .iter()
            .filter_map(|i| if let TimelineItem::Comment(c) = i { Some((c.author.login.as_str(), c.bot, c.minimized.as_deref())) } else { None })
            .collect();
        assert_eq!(comments[..3], [("ghost", false, None), ("chatgpt-codex-connector", true, Some("off topic")), ("codecov", true, Some("outdated"))]);
        assert_eq!(comments.len(), 5);
    }

    /// A pull request with 128 entries, a bot reviewing every push: the
    /// first ones and the newest ones are read, the count between them is
    /// a gap, and the last approval is there. Bots' empty reviews that
    /// started threads are kept, those of their threads not read too.
    #[test]
    fn a_long_timeline_keeps_its_newest_entries() {
        let d = parse_detail(&fixture("pr-long.json")).unwrap();
        let e = entries(&d);
        assert_eq!(e.iter().filter(|s| s.starts_with("gap")).collect::<Vec<_>>(), ["gap 104"]);
        assert_eq!(e.last().map(String::as_str), Some("review dev-c Approved"));
        assert!(e.contains(&"review chatgpt-codex-connector (bot) Commented".to_string()), "{e:?}");
        // Its thread is past the hundred read: the review shows alone.
        let kept = e.iter().filter(|s| *s == "review github-actions (bot) Commented").count();
        assert_eq!(kept, 9, "{e:?}");
        let gap = e.iter().position(|s| s.starts_with("gap")).unwrap();
        assert!(e[..gap].contains(&"comment github-actions (bot)".to_string()));

        // A review whose only comment replies in a thread is left out, as
        // GitHub shows the reply in its thread.
        let mut data = fixture("pr-long.json");
        let recent = data.pointer_mut("/repository/pullRequest/recent/nodes").unwrap().as_array_mut().unwrap();
        let last_bot = recent.iter().rposition(|n| n["author"]["login"] == "github-actions").unwrap();
        recent[last_bot]["comments"]["nodes"][0]["replyTo"] = json!({ "id": "PRRC_1" });
        let e2 = entries(&parse_detail(&data).unwrap());
        assert_eq!(e2.iter().filter(|s| *s == "review github-actions (bot) Commented").count(), kept - 1);
    }

    /// When the first and last hundred overlap, the entries in both show
    /// once and there is no gap.
    #[test]
    fn overlapping_pages_meet() {
        let mut data = fixture("pr-long.json");
        let pr = data.pointer_mut("/repository/pullRequest").unwrap();
        let head = pr["timelineItems"]["nodes"].as_array().unwrap().clone();
        let tail = pr["recent"]["nodes"].as_array().unwrap().clone();
        pr["recent"]["nodes"] = Value::Array(head[6..].iter().chain(&tail[..6]).cloned().collect());
        pr["timelineItems"]["totalCount"] = json!(18);
        let d = parse_detail(&data).unwrap();
        assert!(!d.timeline.iter().any(|i| matches!(i, TimelineItem::Gap(_))));
        let mut ids: Vec<&str> = d
            .timeline
            .iter()
            .filter_map(|i| match i {
                TimelineItem::Review(r) => Some(r.id.as_str()),
                TimelineItem::Comment(c) => Some(c.id.as_str()),
                _ => None,
            })
            .collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "an entry in both pages shows once");
        let commits: usize = d.timeline.iter().map(|i| if let TimelineItem::Commits { commits, .. } = i { commits.len() } else { 0 }).sum();
        assert_eq!(commits, 10);
    }

    /// A page that says there is more, without the last entries (an
    /// answer of an older shape): still a gap, of at least one.
    #[test]
    fn more_without_the_last_page_is_a_gap() {
        let mut data = fixture("pr-long.json");
        data.pointer_mut("/repository/pullRequest").unwrap().as_object_mut().unwrap().remove("recent");
        data["repository"]["pullRequest"]["timelineItems"].as_object_mut().unwrap().remove("totalCount");
        let e = entries(&parse_detail(&data).unwrap());
        assert!(e.contains(&"gap 1".to_string()), "{e:?}");
    }
}
