//! The Pull request screen: description, checks, reviewers, labels, the
//! timeline with its review threads, and the merge box.

use serde::Deserialize;
use serde_json::{Value, json};

use super::actions::{PendingReview, RawPending, Side};
use super::list::{CheckState, Person, PrState, PullRequest, context_name, context_state, join_and, latest_runs, pr_from_raw};
use super::raw::{self, Nodes, RawActor, RawCheckCommit, RawCommitNode, RawLatestReview, RawPr, RawRequest, at, items};
use super::repo::{MergeMethod, MergeMethods, RawBranchRef};
use super::time::parse_time;
use super::{GitHub, Request};
use crate::diff::{DiffLimits, DiffLine, parse_diff};
use crate::error::Result;

mod merging;
mod parse;
mod request;

pub use merging::{MergeBox, MergeMethodOption, merge_box};
pub(crate) use parse::parse_detail;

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

#[cfg(test)]
mod tests;
