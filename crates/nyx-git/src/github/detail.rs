//! The Pull request screen: description, checks, reviewers, labels, the
//! timeline with its review threads, and the merge box.

use serde::Deserialize;
use serde_json::{Value, json};

use super::actions::{PendingReview, RawPending, Side};
use super::list::{CheckState, Person, PrState, PullRequest, context_name, context_state, join_and, pr_from_raw};
use super::raw::{Nodes, RawActor, RawCheckCommit, RawCommitNode, RawLatestReview, RawPr, RawRequest, at, items, pr_fragment};
use super::repo::{MergeMethod, MergeMethods, RawBranchRef};
use super::time::parse_time;
use super::{GitHub, Request};
use crate::diff::{DiffLimits, DiffLine, parse_diff};
use crate::error::Result;

/// Context lines kept above a review thread's line.
const THREAD_CONTEXT: usize = 4;

/// A commit of a pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
}

/// Where a reviewer stands, or what a review said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewer {
    /// The person, or for a team its slug and name.
    pub who: Person,
    /// It is a team.
    pub team: bool,
    /// Their latest review, or pending.
    pub state: ReviewState,
}

/// A label.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
}

/// A submitted review.
#[derive(Clone, Debug, PartialEq, Eq)]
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
}

/// A comment in a review thread.
#[derive(Clone, Debug, PartialEq, Eq)]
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
}

/// A review thread on a line (or lines) of a file.
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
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
        }
    }
}

/// Whether GitHub can merge the head into the base without conflicts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mergeable {
    /// No conflicts.
    Mergeable,
    /// Conflicts with the base branch.
    Conflicting,
    /// Not computed yet; ask again shortly.
    Unknown,
}

/// GitHub's merge state (`mergeStateStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq)]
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
    /// The conversation in order.
    pub timeline: Vec<TimelineItem>,
    /// The timeline has more than its first 100 entries; the rest are left
    /// out.
    pub timeline_truncated: bool,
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
}

impl PullRequestDetail {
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
        let parts: Vec<String> = [(CheckState::Failed, "failing"), (CheckState::Pending, "pending"), (CheckState::Passed, "passed"), (CheckState::Skipped, "skipped")]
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
        PrState::Merged => return MergeBox { methods, default: None, blocked: true, message: "Merged.".into() },
        PrState::Closed => return MergeBox { methods, default: None, blocked: true, message: "This pull request is closed.".into() },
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
    MergeBox { methods, default, blocked, message }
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
    squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed
    pullRequest(number: $number) {
      ...Pr
      body headRefOid
      headRef { id }
      baseRef { name refUpdateRule { requiredApprovingReviewCount } }
      mergeable mergeStateStatus canBeRebased
      labels(first: 30) { nodes { name color } }
      allCommits: commits(first: 100) { totalCount nodes { commit { oid message committedDate parents { totalCount } author { name user { login name } } } } }
      checkCommit: commits(last: 1) { nodes { commit { oid statusCheckRollup { state contexts(first: 100) { totalCount nodes { __typename
        ... on CheckRun { name status conclusion startedAt completedAt detailsUrl title summary isRequired(pullRequestNumber: $number)
          annotations(first: 1) { nodes { message title path } }
          checkSuite { app { name } workflowRun { workflow { name } } } }
        ... on StatusContext { context state description targetUrl createdAt isRequired(pullRequestNumber: $number) } } } } } } }
      timelineItems(first: 100, itemTypes: [PULL_REQUEST_COMMIT, PULL_REQUEST_REVIEW, ISSUE_COMMENT]) { pageInfo { hasNextPage endCursor } nodes { __typename
        ... on PullRequestCommit { commit { oid message committedDate parents { totalCount } author { name user { login name } } } }
        ... on PullRequestReview { id state body submittedAt createdAt author { login ... on User { name } } }
        ... on IssueComment { id body createdAt url author { login ... on User { name } } } } }
      reviewThreads(first: 100) { nodes { id isResolved isOutdated path line originalLine startLine diffSide
        comments(first: 50) { nodes { id body createdAt state diffHunk url author { login ... on User { name } } pullRequestReview { id } } } } }
      pending: reviews(first: 1, states: [PENDING]) { nodes { id body comments(first: 100) { totalCount nodes { path } } } }
    }
  }
}
",
    pr_fragment!()
);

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
    author: Option<RawActor>,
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
    author: Option<RawActor>,
    pull_request_review: Option<IdOnly>,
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
    review_threads: Option<Nodes<RawThread>>,
    pending: Option<Nodes<RawPending>>,
    review_requests: Option<Nodes<RawRequest>>,
    latest_reviews: Option<Nodes<RawLatestReview>>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawRepoMerge {
    squash_merge_allowed: bool,
    merge_commit_allowed: bool,
    rebase_merge_allowed: bool,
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
            .map(|c| ThreadComment { id: c.id, author: Person::from_raw(c.author), body: c.body, created_at: parse_time(&c.created_at).unwrap_or(0), pending: c.state == "PENDING", url: c.url })
            .collect(),
        diff_hunk,
        context,
        review_id,
    }
}

/// Reviewers: who reviewed (latest review each, the author's own replies
/// left out), then who is asked and has not answered. Someone asked again
/// after reviewing shows as pending.
fn reviewers(requests: Vec<RawRequest>, reviews: Vec<RawLatestReview>, author: &str) -> Vec<Reviewer> {
    let mut out: Vec<Reviewer> = Vec::new();
    for r in reviews {
        let who = Person::from_raw(r.author);
        if who.login == author || r.state == "PENDING" || out.iter().any(|x| x.who.login == who.login) {
            continue;
        }
        out.push(Reviewer { who, team: false, state: ReviewState::from_raw(&r.state) });
    }
    for r in requests.into_iter().filter_map(|r| r.requested_reviewer) {
        let team = r.typename == "Team";
        let login = if team { r.slug.clone() } else { r.login.clone() }.unwrap_or_default();
        if login.is_empty() {
            continue;
        }
        match out.iter_mut().find(|x| x.who.login == login && x.team == team) {
            Some(existing) => existing.state = ReviewState::Pending,
            None => out.push(Reviewer { who: Person { login, name: r.name.filter(|n| !n.is_empty()) }, team, state: ReviewState::Pending }),
        }
    }
    out
}

/// The timeline: commits grouped by author while consecutive, reviews
/// followed by the threads they started, comments; the viewer's pending
/// review is left out, and so is an empty "commented" review with no
/// thread of its own (GitHub makes one for every reply in a thread).
/// Threads whose review is not in the timeline come last, oldest first.
fn build_timeline(raw: Vec<RawTimelineItem>, threads: &[ReviewThread]) -> Vec<TimelineItem> {
    let mut out: Vec<TimelineItem> = Vec::new();
    let mut placed = vec![false; threads.len()];
    for item in raw {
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
                if item.state == "COMMENTED" && item.body.trim().is_empty() && mine.is_empty() {
                    continue;
                }
                let time = item.submitted_at.as_deref().or(item.created_at.as_deref()).and_then(parse_time).unwrap_or(0);
                out.push(TimelineItem::Review(Review { id: item.id, author: Person::from_raw(item.author), state: ReviewState::from_raw(&item.state), body: item.body, submitted_at: time }));
                for i in mine {
                    placed[i] = true;
                    out.push(TimelineItem::Thread(threads[i].clone()));
                }
            }
            "IssueComment" => out.push(TimelineItem::Comment(PrComment {
                id: item.id,
                author: Person::from_raw(item.author),
                body: item.body,
                created_at: item.created_at.as_deref().and_then(parse_time).unwrap_or(0),
                url: item.url,
            })),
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
    let mut checks: Vec<Check> = contexts.map(|c| c.nodes.into_iter().flatten().map(check_from_raw).collect()).unwrap_or_default();
    checks.sort_by(|a, b| check_rank(a.state).cmp(&check_rank(b.state)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));

    let threads: Vec<ReviewThread> = items(raw.review_threads).into_iter().map(thread_from_raw).collect();
    let timeline_conn = raw.timeline_items;
    let timeline_truncated = timeline_conn.as_ref().is_some_and(|t| t.next().is_some());
    let timeline = build_timeline(timeline_conn.map(|t| t.items().collect()).unwrap_or_default(), &threads);

    Ok(PullRequestDetail {
        body: raw.body,
        head_sha: raw.head_ref_oid,
        head_ref_id: raw.head_ref.map(|r| r.id).filter(|id| !id.is_empty() && !summary.from_fork),
        commits,
        commit_count,
        checks,
        reviewers: reviewers(items(raw.review_requests), items(raw.latest_reviews), &summary.author.login),
        labels: items(raw.labels).into_iter().map(|l| Label { name: l.name, color: l.color }).collect(),
        timeline,
        timeline_truncated,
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
        summary,
    })
}

impl GitHub {
    /// Everything the Pull request screen shows, in one request.
    /// [`Error::NotFound`](crate::Error::NotFound) when there is no such
    /// pull request.
    pub fn pull_request(&self, number: u32) -> Result<PullRequestDetail> {
        parse_detail(&self.graphql(&detail_request(&self.owner, &self.name, number))?)
    }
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
        assert!(!d.timeline_truncated);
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
        assert_eq!((ready.blocked, ready.message.as_str()), (false, "Ready to merge."));
        assert!(ready.methods.iter().all(|m| m.available));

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
        );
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

    #[test]
    fn missing_pull_request_is_not_found() {
        let data = json!({ "viewer": { "login": "you-dev" }, "repository": { "squashMergeAllowed": true, "pullRequest": null } });
        assert!(matches!(parse_detail(&data), Err(crate::Error::NotFound(_))));
    }
}
