//! What the panel does on GitHub: check out, merge, mark files viewed,
//! comment, reply, resolve, and the viewer's pending review.
//!
//! Every request is built by a pure function. User text (bodies, commit
//! messages) only ever goes into the GraphQL variables, which travel in the
//! JSON body on gh's stdin; gh's argv holds constants, the host and a
//! number. So no value can be taken for a flag, and none goes through
//! `gh api -F`, which would read `@path` as a file and turn `true` or `12`
//! into other types.

use serde::Deserialize;
use serde_json::{Value, json};

use super::detail::ReactionContent;
use super::raw::{Nodes, at, items};
use super::repo::MergeMethod;
use super::{GitHub, Invocation, Request, errors};
use crate::error::{Error, Result};

/// A side of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Side {
    /// The old file: removed lines and the context lines' old numbers.
    Left,
    /// The new file: added lines and the context lines' new numbers.
    Right,
}

impl Side {
    fn graphql(self) -> &'static str {
        match self {
            Side::Left => "LEFT",
            Side::Right => "RIGHT",
        }
    }
}

/// A comment on a line (or range of lines) of a pull request's diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineComment {
    /// The file's path in the pull request.
    pub path: String,
    /// The line, numbered in the file on `side` (the last line of a range).
    pub line: u32,
    /// The side `line` is on.
    pub side: Side,
    /// For a range: its first line and that line's side.
    pub start: Option<(u32, Side)>,
    /// The comment, as Markdown.
    pub body: String,
}

/// How to merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeOptions {
    /// Squash, merge commit or rebase.
    pub method: MergeMethod,
    /// Merge only if the head is still this commit (what the user saw);
    /// GitHub refuses otherwise.
    pub expected_head: Option<String>,
    /// The commit title for squash and merge commits; GitHub's default
    /// when `None`.
    pub subject: Option<String>,
    /// The commit message body; GitHub's default when `None`.
    pub body: Option<String>,
    /// Delete the head branch on GitHub after merging. Off unless asked.
    pub delete_branch: bool,
}

impl MergeOptions {
    /// Merging with `method`, GitHub's default message, the branch kept.
    pub fn new(method: MergeMethod) -> MergeOptions {
        MergeOptions { method, expected_head: None, subject: None, body: None, delete_branch: false }
    }
}

/// How a review is submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReviewEvent {
    /// Comment without approving.
    Comment,
    /// Approve.
    Approve,
    /// Request changes.
    RequestChanges,
}

impl ReviewEvent {
    /// The button text: "Comment", "Approve", "Request changes".
    pub fn label(self) -> &'static str {
        match self {
            ReviewEvent::Comment => "Comment",
            ReviewEvent::Approve => "Approve",
            ReviewEvent::RequestChanges => "Request changes",
        }
    }

    fn graphql(self) -> &'static str {
        match self {
            ReviewEvent::Comment => "COMMENT",
            ReviewEvent::Approve => "APPROVE",
            ReviewEvent::RequestChanges => "REQUEST_CHANGES",
        }
    }
}

/// The viewer's review in progress: only they see it until it is
/// submitted.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingReview {
    /// Node id.
    pub id: String,
    /// The review's own text so far.
    pub body: String,
    /// Comments in it.
    pub comments: u32,
    /// Files those comments are on.
    pub files: u32,
}

impl PendingReview {
    /// The pending-review bar's text: "1 comment on 1 file", "3 comments on
    /// 2 files", "No comments yet".
    pub fn summary(&self) -> String {
        let plural = |n: u32, word: &str| if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") };
        if self.comments == 0 { "No comments yet".into() } else { format!("{} on {}", plural(self.comments, "comment"), plural(self.files.max(1), "file")) }
    }

    pub(crate) fn from_raw(raw: RawPending) -> PendingReview {
        let comments = raw.comments.map(|c| (c.total_count, c.items().map(|p| p.path).collect::<Vec<_>>())).unwrap_or_default();
        let mut paths = comments.1;
        paths.sort();
        paths.dedup();
        PendingReview { id: raw.id, body: raw.body, comments: comments.0, files: paths.len() as u32 }
    }
}

/// What a review is submitted against: what its confirmation showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewTarget<'a> {
    /// The head commit the pull request was reviewed at, when known.
    pub head: Option<&'a str>,
    /// The viewer's pending review, by node id, if they were shown one.
    pub pending: Option<&'a str>,
}

/// A pending review as GitHub sends it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawPending {
    id: String,
    body: String,
    comments: Option<Nodes<PathOnly>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct PathOnly {
    path: String,
}

/// The argv of `gh pr checkout`: the number and the repository only.
pub(crate) fn checkout_args(repo: &str, number: u32) -> Vec<String> {
    vec!["pr".into(), "checkout".into(), number.to_string(), "--repo".into(), repo.into()]
}

/// A thread for `addPullRequestReview` and `addPullRequestReviewThread`.
fn thread_fields(c: &LineComment) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("path".into(), json!(c.path));
    m.insert("line".into(), json!(c.line));
    m.insert("side".into(), json!(c.side.graphql()));
    if let Some((line, side)) = c.start {
        m.insert("startLine".into(), json!(line));
        m.insert("startSide".into(), json!(side.graphql()));
    }
    m.insert("body".into(), json!(c.body));
    m
}

pub(crate) fn merge_request(pr_id: &str, opts: &MergeOptions) -> Request {
    let mut input = json!({ "pullRequestId": pr_id, "mergeMethod": opts.method.graphql() });
    if let Some(sha) = &opts.expected_head {
        input["expectedHeadOid"] = json!(sha);
    }
    if let Some(subject) = &opts.subject {
        input["commitHeadline"] = json!(subject);
    }
    if let Some(body) = &opts.body {
        input["commitBody"] = json!(body);
    }
    Request::mutation("mutation($input: MergePullRequestInput!) { mergePullRequest(input: $input) { pullRequest { state } } }", json!({ "input": input }))
}

pub(crate) fn delete_branch_request(ref_id: &str) -> Request {
    Request::mutation("mutation($input: DeleteRefInput!) { deleteRef(input: $input) { clientMutationId } }", json!({ "input": { "refId": ref_id } }))
}

pub(crate) fn viewed_request(pr_id: &str, path: &str, viewed: bool) -> Request {
    let query = if viewed {
        "mutation($input: MarkFileAsViewedInput!) { markFileAsViewed(input: $input) { clientMutationId } }"
    } else {
        "mutation($input: UnmarkFileAsViewedInput!) { unmarkFileAsViewed(input: $input) { clientMutationId } }"
    };
    Request::mutation(query, json!({ "input": { "pullRequestId": pr_id, "path": path } }))
}

pub(crate) fn comment_request(pr_id: &str, body: &str) -> Request {
    Request::mutation("mutation($input: AddCommentInput!) { addComment(input: $input) { clientMutationId } }", json!({ "input": { "subjectId": pr_id, "body": body } }))
}

pub(crate) fn reply_request(thread_id: &str, body: &str) -> Request {
    Request::mutation(
        "mutation($input: AddPullRequestReviewThreadReplyInput!) { addPullRequestReviewThreadReply(input: $input) { clientMutationId } }",
        json!({ "input": { "pullRequestReviewThreadId": thread_id, "body": body } }),
    )
}

pub(crate) fn resolve_request(thread_id: &str, resolved: bool) -> Request {
    let query = if resolved {
        "mutation($input: ResolveReviewThreadInput!) { resolveReviewThread(input: $input) { thread { isResolved } } }"
    } else {
        "mutation($input: UnresolveReviewThreadInput!) { unresolveReviewThread(input: $input) { thread { isResolved } } }"
    };
    Request::mutation(query, json!({ "input": { "threadId": thread_id } }))
}

/// Starts the viewer's pending review with its first thread.
pub(crate) fn start_review_request(pr_id: &str, comment: &LineComment) -> Request {
    Request::mutation(
        concat!(
            "mutation($input: AddPullRequestReviewInput!) { addPullRequestReview(input: $input) { pullRequestReview { ",
            "id body comments(first: 100) { totalCount nodes { path } }",
            " } } }"
        ),
        json!({ "input": { "pullRequestId": pr_id, "threads": [Value::Object(thread_fields(comment))] } }),
    )
}

/// Adds a thread to the viewer's pending review.
pub(crate) fn add_thread_request(review_id: &str, comment: &LineComment) -> Request {
    let mut input = thread_fields(comment);
    input.insert("pullRequestReviewId".into(), json!(review_id));
    Request::mutation("mutation($input: AddPullRequestReviewThreadInput!) { addPullRequestReviewThread(input: $input) { thread { id } } }", json!({ "input": Value::Object(input) }))
}

pub(crate) fn pending_request(pr_id: &str) -> Request {
    Request::query(
        concat!("query($id: ID!) { node(id: $id) { ... on PullRequest { reviews(first: 1, states: [PENDING]) { nodes { ", "id body comments(first: 100) { totalCount nodes { path } }", " } } } } }"),
        json!({ "id": pr_id }),
    )
}

/// Submits the pending review.
pub(crate) fn submit_request(review_id: &str, event: ReviewEvent, body: Option<&str>) -> Request {
    let mut input = json!({ "pullRequestReviewId": review_id, "event": event.graphql() });
    if let Some(body) = body {
        input["body"] = json!(body);
    }
    Request::mutation("mutation($input: SubmitPullRequestReviewInput!) { submitPullRequestReview(input: $input) { pullRequestReview { state } } }", json!({ "input": input }))
}

/// Reviews at once, with no pending review (an approval without comments),
/// on `commit` when given: GitHub then puts the review on that commit even
/// if more were pushed since.
pub(crate) fn review_request(pr_id: &str, commit: Option<&str>, event: ReviewEvent, body: Option<&str>) -> Request {
    let mut input = json!({ "pullRequestId": pr_id, "event": event.graphql() });
    if let Some(sha) = commit {
        input["commitOID"] = json!(sha);
    }
    if let Some(body) = body {
        input["body"] = json!(body);
    }
    Request::mutation("mutation($input: AddPullRequestReviewInput!) { addPullRequestReview(input: $input) { pullRequestReview { state } } }", json!({ "input": input }))
}

pub(crate) fn discard_request(review_id: &str) -> Request {
    Request::mutation("mutation($input: DeletePullRequestReviewInput!) { deletePullRequestReview(input: $input) { clientMutationId } }", json!({ "input": { "pullRequestReviewId": review_id } }))
}

/// What kind of comment an edit or a delete is for: GitHub has a mutation
/// for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommentKind {
    /// A comment on the conversation (`IssueComment`).
    Issue,
    /// A submitted review's text (`PullRequestReview`): edited, never
    /// deleted.
    Review,
    /// A comment in a review thread (`PullRequestReviewComment`).
    ReviewComment,
}

pub(crate) fn edit_comment_request(kind: CommentKind, id: &str, body: &str) -> Request {
    match kind {
        CommentKind::Issue => Request::mutation("mutation($input: UpdateIssueCommentInput!) { updateIssueComment(input: $input) { clientMutationId } }", json!({ "input": { "id": id, "body": body } })),
        CommentKind::Review => Request::mutation(
            "mutation($input: UpdatePullRequestReviewInput!) { updatePullRequestReview(input: $input) { clientMutationId } }",
            json!({ "input": { "pullRequestReviewId": id, "body": body } }),
        ),
        CommentKind::ReviewComment => Request::mutation(
            "mutation($input: UpdatePullRequestReviewCommentInput!) { updatePullRequestReviewComment(input: $input) { clientMutationId } }",
            json!({ "input": { "pullRequestReviewCommentId": id, "body": body } }),
        ),
    }
}

/// `None` for a review: a submitted one cannot be deleted.
pub(crate) fn delete_comment_request(kind: CommentKind, id: &str) -> Option<Request> {
    let query = match kind {
        CommentKind::Issue => "mutation($input: DeleteIssueCommentInput!) { deleteIssueComment(input: $input) { clientMutationId } }",
        CommentKind::ReviewComment => "mutation($input: DeletePullRequestReviewCommentInput!) { deletePullRequestReviewComment(input: $input) { clientMutationId } }",
        CommentKind::Review => return None,
    };
    Some(Request::mutation(query, json!({ "input": { "id": id } })))
}

/// The title, the description or both of a pull request.
pub(crate) fn update_pr_request(pr_id: &str, title: Option<&str>, body: Option<&str>) -> Request {
    let mut input = json!({ "pullRequestId": pr_id });
    if let Some(t) = title {
        input["title"] = json!(t);
    }
    if let Some(b) = body {
        input["body"] = json!(b);
    }
    Request::mutation("mutation($input: UpdatePullRequestInput!) { updatePullRequest(input: $input) { clientMutationId } }", json!({ "input": input }))
}

pub(crate) fn reaction_request(subject_id: &str, content: ReactionContent, add: bool) -> Request {
    let query = if add {
        "mutation($input: AddReactionInput!) { addReaction(input: $input) { clientMutationId } }"
    } else {
        "mutation($input: RemoveReactionInput!) { removeReaction(input: $input) { clientMutationId } }"
    };
    Request::mutation(query, json!({ "input": { "subjectId": subject_id, "content": content.graphql() } }))
}

/// A change of a pull request's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrChange {
    Close,
    Reopen,
    /// Convert to draft.
    ToDraft,
    /// Ready for review.
    Ready,
}

impl PrChange {
    /// The button and menu text.
    pub fn label(self) -> &'static str {
        match self {
            PrChange::Close => "Close pull request",
            PrChange::Reopen => "Reopen pull request",
            PrChange::ToDraft => "Convert to draft",
            PrChange::Ready => "Ready for review",
        }
    }
}

pub(crate) fn change_request(pr_id: &str, change: PrChange) -> Request {
    let query = match change {
        PrChange::Close => "mutation($input: ClosePullRequestInput!) { closePullRequest(input: $input) { clientMutationId } }",
        PrChange::Reopen => "mutation($input: ReopenPullRequestInput!) { reopenPullRequest(input: $input) { clientMutationId } }",
        PrChange::ToDraft => "mutation($input: ConvertPullRequestToDraftInput!) { convertPullRequestToDraft(input: $input) { clientMutationId } }",
        PrChange::Ready => "mutation($input: MarkPullRequestReadyForReviewInput!) { markPullRequestReadyForReview(input: $input) { clientMutationId } }",
    };
    Request::mutation(query, json!({ "input": { "pullRequestId": pr_id } }))
}

/// Asks `users` (logins) and `teams` (`org/slug`) for a review, keeping
/// those already asked; asks again someone who already reviewed.
pub(crate) fn request_reviews_request(pr_id: &str, users: &[String], teams: &[String]) -> Request {
    Request::mutation(
        "mutation($input: RequestReviewsByLoginInput!) { requestReviewsByLogin(input: $input) { clientMutationId } }",
        json!({ "input": { "pullRequestId": pr_id, "userLogins": users, "teamSlugs": teams, "union": true } }),
    )
}

/// The argv and the JSON body of taking review requests back (GitHub's
/// GraphQL has no mutation for it): `DELETE …/requested_reviewers`, the
/// logins and team slugs in the body on stdin.
pub(crate) fn remove_requests_invocation(repo: &str, number: u32, users: &[String], teams: &[String]) -> (Vec<String>, Vec<u8>) {
    let args = ["api", "--method", "DELETE", &format!("repos/{repo}/pulls/{number}/requested_reviewers"), "--input", "-"].map(String::from).to_vec();
    let slugs: Vec<&str> = teams.iter().map(|t| t.rsplit('/').next().unwrap_or(t)).collect();
    let body = serde_json::to_vec(&json!({ "reviewers": users, "team_reviewers": slugs })).expect("a JSON value serializes");
    (args, body)
}

/// Enables auto-merge with `method`, of the head shown.
pub(crate) fn auto_merge_request(pr_id: &str, method: MergeMethod, expected_head: &str) -> Request {
    Request::mutation(
        "mutation($input: EnablePullRequestAutoMergeInput!) { enablePullRequestAutoMerge(input: $input) { clientMutationId } }",
        json!({ "input": { "pullRequestId": pr_id, "mergeMethod": method.graphql(), "expectedHeadOid": expected_head } }),
    )
}

pub(crate) fn disable_auto_merge_request(pr_id: &str) -> Request {
    Request::mutation("mutation($input: DisablePullRequestAutoMergeInput!) { disablePullRequestAutoMerge(input: $input) { clientMutationId } }", json!({ "input": { "pullRequestId": pr_id } }))
}

/// A pull request to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPullRequest {
    /// The branch to merge into, on the repository.
    pub base: String,
    /// The branch with the changes, on the repository.
    pub head: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

pub(crate) fn create_pr_request(repo_id: &str, new: &NewPullRequest) -> Request {
    Request::mutation(
        "mutation($input: CreatePullRequestInput!) { createPullRequest(input: $input) { pullRequest { number url } } }",
        json!({ "input": { "repositoryId": repo_id, "baseRefName": new.base, "headRefName": new.head, "title": new.title, "body": new.body, "draft": new.draft } }),
    )
}

/// The argv of re-running a workflow run's jobs: all of them, or only
/// the failed ones (and what depends on them).
pub(crate) fn rerun_args(repo: &str, run_id: u64, failed_only: bool) -> Vec<String> {
    let mut args = vec!["run".to_string(), "rerun".into(), run_id.to_string(), "--repo".into(), repo.into()];
    if failed_only {
        args.push("--failed".into());
    }
    args
}

/// The argv of a job's log, its failed steps only.
pub(crate) fn log_args(repo: &str, job_id: u64) -> Vec<String> {
    vec!["run".into(), "view".into(), "--job".into(), job_id.to_string(), "--log-failed".into(), "--repo".into(), repo.into()]
}

/// How much of a job's log is read.
pub const LOG_LIMIT: usize = 2 * 1024 * 1024;

pub(crate) fn parse_pending(data: &Value) -> Result<Option<PendingReview>> {
    let reviews: Nodes<RawPending> = at(data, &["node", "reviews"])?;
    Ok(items(Some(reviews)).into_iter().next().map(PendingReview::from_raw))
}

impl GitHub {
    /// Checks out a pull request's branch in the working tree (`gh pr
    /// checkout`), creating or updating the local branch; works for forks.
    /// Needs a handle made with [`GitHub::for_repo`].
    pub fn checkout(&self, number: u32) -> Result<()> {
        if self.root().is_none() {
            return Err(Error::Other("No working tree to check the pull request out in".into()));
        }
        self.run_ok(Invocation { args: checkout_args(&self.repo_arg(), number), stdin: None }, self.write_timeout()).map(drop)
    }

    /// Merges a pull request (never as an administrator bypassing rules).
    /// With [`MergeOptions::delete_branch`], deletes its head branch on
    /// GitHub afterwards when `head_ref_id` (from
    /// [`PullRequestDetail::head_ref_id`](super::PullRequestDetail::head_ref_id))
    /// is given.
    pub fn merge(&self, pr_id: &str, head_ref_id: Option<&str>, opts: &MergeOptions) -> Result<()> {
        self.graphql(&merge_request(pr_id, opts))?;
        if let (true, Some(ref_id)) = (opts.delete_branch, head_ref_id) {
            self.graphql(&delete_branch_request(ref_id))?;
        }
        Ok(())
    }

    /// Marks a file of a pull request as viewed by the viewer, or not.
    pub fn set_viewed(&self, pr_id: &str, path: &str, viewed: bool) -> Result<()> {
        self.graphql(&viewed_request(pr_id, path, viewed)).map(drop)
    }

    /// Adds a comment to the conversation.
    pub fn comment(&self, pr_id: &str, body: &str) -> Result<()> {
        self.graphql(&comment_request(pr_id, body)).map(drop)
    }

    /// Replies in a review thread.
    pub fn reply(&self, thread_id: &str, body: &str) -> Result<()> {
        self.graphql(&reply_request(thread_id, body)).map(drop)
    }

    /// Resolves a review thread, or reopens it.
    pub fn resolve_thread(&self, thread_id: &str, resolved: bool) -> Result<()> {
        self.graphql(&resolve_request(thread_id, resolved)).map(drop)
    }

    /// The viewer's pending review on a pull request, if they have one.
    pub fn pending_review(&self, pr_id: &str) -> Result<Option<PendingReview>> {
        parse_pending(&self.graphql(&pending_request(pr_id))?)
    }

    /// Adds a line comment to the viewer's pending review, starting one if
    /// there is none, and returns the review as it now stands.
    pub fn add_review_comment(&self, pr_id: &str, comment: &LineComment) -> Result<PendingReview> {
        match self.pending_review(pr_id)? {
            Some(review) => {
                self.graphql(&add_thread_request(&review.id, comment))?;
                self.pending_review(pr_id)?.ok_or_else(|| Error::Other("The pending review is gone".into()))
            }
            None => {
                let data = self.graphql(&start_review_request(pr_id, comment))?;
                at::<RawPending>(&data, &["addPullRequestReview", "pullRequestReview"]).map(PendingReview::from_raw)
            }
        }
    }

    /// Submits the viewer's review as they were shown it, never reading
    /// the pending review again: `target.pending` is submitted by its id
    /// (with its comments, which are on the commits they were written on),
    /// or, when it is `None`, a review with just `body` is made on
    /// `target.head`. GitHub refuses the first if that pending review is
    /// gone, and the second if a pending review was started since.
    pub fn submit_review_as_shown(&self, pr_id: &str, target: &ReviewTarget, event: ReviewEvent, body: Option<&str>) -> Result<()> {
        let body = body.filter(|b| !b.trim().is_empty());
        let req = match target.pending {
            Some(id) => submit_request(id, event, body),
            None => review_request(pr_id, target.head, event, body),
        };
        self.graphql(&req).map(drop)
    }

    /// Discards the viewer's pending review and its comments.
    pub fn discard_review(&self, review_id: &str) -> Result<()> {
        self.graphql(&discard_request(review_id)).map(drop)
    }

    /// Replaces the text of a comment, a review's text or a thread's
    /// comment.
    pub fn edit_comment(&self, kind: CommentKind, id: &str, body: &str) -> Result<()> {
        self.graphql(&edit_comment_request(kind, id, body)).map(drop)
    }

    /// Deletes a comment or a thread's comment; a review cannot be.
    pub fn delete_comment(&self, kind: CommentKind, id: &str) -> Result<()> {
        let req = delete_comment_request(kind, id).ok_or_else(|| Error::Other("A submitted review cannot be deleted".into()))?;
        self.graphql(&req).map(drop)
    }

    /// Replaces a pull request's title, its description, or both.
    pub fn update_pull_request(&self, pr_id: &str, title: Option<&str>, body: Option<&str>) -> Result<()> {
        self.graphql(&update_pr_request(pr_id, title, body)).map(drop)
    }

    /// Adds the viewer's reaction to a comment or a pull request, or takes
    /// it back.
    pub fn react(&self, subject_id: &str, content: ReactionContent, add: bool) -> Result<()> {
        self.graphql(&reaction_request(subject_id, content, add)).map(drop)
    }

    /// Closes, reopens, converts to draft or marks ready for review.
    pub fn change_pull_request(&self, pr_id: &str, change: PrChange) -> Result<()> {
        self.graphql(&change_request(pr_id, change)).map(drop)
    }

    /// Asks people (logins) and teams (`org/slug`) for a review, again for
    /// those who already reviewed.
    pub fn request_reviews(&self, pr_id: &str, users: &[String], teams: &[String]) -> Result<()> {
        self.graphql(&request_reviews_request(pr_id, users, teams)).map(drop)
    }

    /// Takes back the review requests of `users` and `teams` on pull
    /// request `number`.
    pub fn remove_review_requests(&self, number: u32, users: &[String], teams: &[String]) -> Result<()> {
        let (args, body) = remove_requests_invocation(&self.name_with_owner(), number, users, teams);
        let mut args = args;
        args.splice(1..1, ["--hostname".to_string(), self.host().to_string()]);
        self.run_ok(Invocation { args, stdin: Some(body) }, self.write_timeout()).map(drop)
    }

    /// Turns auto-merge on with `method`, for the head shown: GitHub
    /// refuses when the branch moved since.
    pub fn enable_auto_merge(&self, pr_id: &str, method: MergeMethod, expected_head: &str) -> Result<()> {
        self.graphql(&auto_merge_request(pr_id, method, expected_head)).map(drop)
    }

    pub fn disable_auto_merge(&self, pr_id: &str) -> Result<()> {
        self.graphql(&disable_auto_merge_request(pr_id)).map(drop)
    }

    /// Opens a pull request on the repository (`repo_id`, from
    /// [`PullRequestDetail::repo_id`](super::PullRequestDetail::repo_id)
    /// or [`RepoInfo::id`](super::RepoInfo::id)); its number.
    pub fn create_pull_request(&self, repo_id: &str, new: &NewPullRequest) -> Result<u32> {
        let data = self.graphql(&create_pr_request(repo_id, new))?;
        data.pointer("/createPullRequest/pullRequest/number").and_then(Value::as_u64).map(|n| n as u32).ok_or_else(|| Error::Other("GitHub sent no pull request".into()))
    }

    /// Re-runs a GitHub Actions run: its failed jobs, or all of them.
    pub fn rerun(&self, run_id: u64, failed_only: bool) -> Result<()> {
        self.run_ok(Invocation { args: rerun_args(&self.repo_arg(), run_id, failed_only), stdin: None }, self.write_timeout()).map(drop)
    }

    /// The log of a GitHub Actions job's failed steps, as gh prints it (at
    /// most [`LOG_LIMIT`] bytes), with whether it was cut.
    pub fn job_log(&self, job_id: u64) -> Result<(String, bool)> {
        let out = self.run(Invocation { args: log_args(&self.repo_arg(), job_id), stdin: None }, self.read_timeout(), Some(LOG_LIMIT))?;
        if !out.status.success() && !out.truncated {
            return Err(errors::classify(&out.stderr, out.status.code()));
        }
        let cut = out.truncated;
        Ok((String::from_utf8_lossy(&out.stdout).into_owned(), cut))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bodies that must arrive as the exact text, never as a flag, a file
    /// reference or another type.
    const HOSTILE: &[&str] = &["@/etc/passwd", "-x", "--admin", "true", "12", "line one\nline two\n\n- a list\n", "a \"quote\" and \\ backslash", "--body-file=/etc/passwd", "{\"x\": 1}"];

    /// The variables as gh will send them: parsed back from the body bytes.
    fn sent(req: &Request) -> Value {
        let body: Value = serde_json::from_slice(&req.body()).unwrap();
        assert_eq!(body["query"], req.query);
        body["variables"].clone()
    }

    #[test]
    fn user_text_stays_text() {
        let gh = crate::github::tests::gh();
        for &text in HOSTILE {
            let comment = LineComment { path: "src/a.rs".into(), line: 3, side: Side::Right, start: None, body: text.into() };
            let mut opts = MergeOptions::new(MergeMethod::Squash);
            opts.subject = Some(text.into());
            opts.body = Some(text.into());
            for (req, pointer) in [
                (comment_request("PR_1", text), "/input/body"),
                (reply_request("PRRT_1", text), "/input/body"),
                (submit_request("PRR_1", ReviewEvent::Comment, Some(text)), "/input/body"),
                (review_request("PR_1", Some("a3f9c21"), ReviewEvent::Approve, Some(text)), "/input/body"),
                (start_review_request("PR_1", &comment), "/input/threads/0/body"),
                (add_thread_request("PRR_1", &comment), "/input/body"),
                (merge_request("PR_1", &opts), "/input/commitHeadline"),
                (merge_request("PR_1", &opts), "/input/commitBody"),
                (edit_comment_request(CommentKind::Issue, "IC_1", text), "/input/body"),
                (edit_comment_request(CommentKind::ReviewComment, "RC_1", text), "/input/body"),
                (update_pr_request("PR_1", Some(text), None), "/input/title"),
                (update_pr_request("PR_1", None, Some(text)), "/input/body"),
                (create_pr_request("R_1", &NewPullRequest { base: "main".into(), head: "x".into(), title: text.into(), body: text.into(), draft: false }), "/input/title"),
            ] {
                assert_eq!(sent(&req).pointer(pointer), Some(&Value::String(text.into())), "{text:?} at {pointer}");
                assert!(req.mutation);
            }
            // The argv never carries it.
            assert!(!gh.graphql_args().iter().any(|a| a == text));
        }
    }

    #[test]
    fn checkout_argv() {
        assert_eq!(checkout_args("github.com/nyx-term/nyx", 418), ["pr", "checkout", "418", "--repo", "github.com/nyx-term/nyx"]);
    }

    #[test]
    fn merge_variables() {
        let plain = sent(&merge_request("PR_1", &MergeOptions::new(MergeMethod::Rebase)));
        assert_eq!(plain, json!({ "input": { "pullRequestId": "PR_1", "mergeMethod": "REBASE" } }));
        let mut opts = MergeOptions::new(MergeMethod::Squash);
        opts.expected_head = Some("a3f9c21".into());
        opts.delete_branch = true;
        let req = merge_request("PR_1", &opts);
        assert_eq!(sent(&req), json!({ "input": { "pullRequestId": "PR_1", "mergeMethod": "SQUASH", "expectedHeadOid": "a3f9c21" } }));
        assert!(!req.query.contains("admin"));
        assert_eq!(sent(&delete_branch_request("REF_1")), json!({ "input": { "refId": "REF_1" } }));
    }

    #[test]
    fn small_mutations() {
        assert_eq!(sent(&viewed_request("PR_1", "a b/c.rs", true)), json!({ "input": { "pullRequestId": "PR_1", "path": "a b/c.rs" } }));
        assert!(viewed_request("PR_1", "x", true).query.contains("markFileAsViewed(") && viewed_request("PR_1", "x", false).query.contains("unmarkFileAsViewed("));
        assert_eq!(sent(&resolve_request("PRRT_1", true)), json!({ "input": { "threadId": "PRRT_1" } }));
        assert!(resolve_request("PRRT_1", false).query.contains("unresolveReviewThread("));
        assert_eq!(sent(&discard_request("PRR_1")), json!({ "input": { "pullRequestReviewId": "PRR_1" } }));
        assert_eq!(sent(&pending_request("PR_1")), json!({ "id": "PR_1" }));
        assert!(!pending_request("PR_1").mutation);
    }

    #[test]
    fn review_variables() {
        let range = LineComment { path: "crates/nyx-term/src/grid/reflow.rs".into(), line: 43, side: Side::Right, start: Some((41, Side::Left)), body: "Use UnicodeWidthStr::width".into() };
        assert_eq!(
            sent(&start_review_request("PR_1", &range)),
            json!({ "input": { "pullRequestId": "PR_1", "threads": [{ "path": "crates/nyx-term/src/grid/reflow.rs", "line": 43, "side": "RIGHT", "startLine": 41, "startSide": "LEFT", "body": "Use UnicodeWidthStr::width" }] } })
        );
        let single = LineComment { start: None, side: Side::Left, ..range };
        assert_eq!(
            sent(&add_thread_request("PRR_1", &single)),
            json!({ "input": { "path": "crates/nyx-term/src/grid/reflow.rs", "line": 43, "side": "LEFT", "body": "Use UnicodeWidthStr::width", "pullRequestReviewId": "PRR_1" } })
        );
        assert_eq!(sent(&submit_request("PRR_1", ReviewEvent::RequestChanges, None)), json!({ "input": { "pullRequestReviewId": "PRR_1", "event": "REQUEST_CHANGES" } }));
        assert_eq!(sent(&review_request("PR_1", None, ReviewEvent::Approve, None)), json!({ "input": { "pullRequestId": "PR_1", "event": "APPROVE" } }));
        assert_eq!(sent(&review_request("PR_1", Some("a3f9c21"), ReviewEvent::Comment, Some("ok"))), json!({ "input": { "pullRequestId": "PR_1", "event": "COMMENT", "commitOID": "a3f9c21", "body": "ok" } }));
        assert_eq!([ReviewEvent::Comment, ReviewEvent::Approve, ReviewEvent::RequestChanges].map(ReviewEvent::label), ["Comment", "Approve", "Request changes"]);
    }

    #[test]
    fn pending_review_counts() {
        let data = json!({ "node": { "reviews": { "nodes": [{ "id": "PRR_1", "body": "", "comments": { "totalCount": 3, "nodes": [{ "path": "a.rs" }, { "path": "b.rs" }, { "path": "a.rs" }] } }] } } });
        let review = parse_pending(&data).unwrap().unwrap();
        assert_eq!((review.id.as_str(), review.comments, review.files), ("PRR_1", 3, 2));
        assert_eq!(review.summary(), "3 comments on 2 files");
        assert_eq!(parse_pending(&json!({ "node": { "reviews": { "nodes": [] } } })).unwrap(), None);
        let empty = PendingReview { id: "x".into(), body: String::new(), comments: 0, files: 0 };
        assert_eq!(empty.summary(), "No comments yet");
    }

    /// Edits, deletes, reactions, state changes, review requests, auto-merge
    /// and a new pull request: each mutation and its variables, as the
    /// schema names them (checked against GitHub's introspection).
    #[test]
    fn conversation_mutations() {
        for (kind, name, field) in [(CommentKind::Issue, "updateIssueComment(", "/input/id"), (CommentKind::Review, "updatePullRequestReview(", "/input/pullRequestReviewId"), (CommentKind::ReviewComment, "updatePullRequestReviewComment(", "/input/pullRequestReviewCommentId")] {
            let req = edit_comment_request(kind, "C_1", "new text");
            assert!(req.mutation && req.query.contains(name), "{kind:?}");
            assert_eq!(sent(&req).pointer(field), Some(&json!("C_1")));
            assert_eq!(sent(&req).pointer("/input/body"), Some(&json!("new text")));
        }
        assert!(delete_comment_request(CommentKind::Issue, "IC_1").unwrap().query.contains("deleteIssueComment("));
        assert!(delete_comment_request(CommentKind::ReviewComment, "RC_1").unwrap().query.contains("deletePullRequestReviewComment("));
        assert_eq!(sent(&delete_comment_request(CommentKind::Issue, "IC_1").unwrap()), json!({ "input": { "id": "IC_1" } }));
        assert_eq!(delete_comment_request(CommentKind::Review, "PRR_1"), None, "a submitted review is never deleted");
        assert_eq!(sent(&update_pr_request("PR_1", Some("Title"), None)), json!({ "input": { "pullRequestId": "PR_1", "title": "Title" } }));
        assert_eq!(sent(&update_pr_request("PR_1", None, Some(""))), json!({ "input": { "pullRequestId": "PR_1", "body": "" } }));
        let add = reaction_request("IC_1", ReactionContent::Heart, true);
        assert!(add.query.contains("addReaction(") && reaction_request("IC_1", ReactionContent::Heart, false).query.contains("removeReaction("));
        assert_eq!(sent(&add), json!({ "input": { "subjectId": "IC_1", "content": "HEART" } }));
        assert_eq!(ReactionContent::ALL.map(ReactionContent::graphql), ["THUMBS_UP", "THUMBS_DOWN", "LAUGH", "HOORAY", "CONFUSED", "HEART", "ROCKET", "EYES"]);
        for (change, name) in [(PrChange::Close, "closePullRequest("), (PrChange::Reopen, "reopenPullRequest("), (PrChange::ToDraft, "convertPullRequestToDraft("), (PrChange::Ready, "markPullRequestReadyForReview(")] {
            let req = change_request("PR_1", change);
            assert!(req.mutation && req.query.contains(name));
            assert_eq!(sent(&req), json!({ "input": { "pullRequestId": "PR_1" } }));
        }
        assert_eq!(
            sent(&request_reviews_request("PR_1", &["kenji-m".into()], &["nyx-term/core".into()])),
            json!({ "input": { "pullRequestId": "PR_1", "userLogins": ["kenji-m"], "teamSlugs": ["nyx-term/core"], "union": true } })
        );
        let (args, body) = remove_requests_invocation("nyx-term/nyx", 418, &["kenji-m".into()], &["nyx-term/core".into()]);
        assert_eq!(args, ["api", "--method", "DELETE", "repos/nyx-term/nyx/pulls/418/requested_reviewers", "--input", "-"]);
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({ "reviewers": ["kenji-m"], "team_reviewers": ["core"] }));
        assert_eq!(sent(&auto_merge_request("PR_1", MergeMethod::Squash, "a3f9c21")), json!({ "input": { "pullRequestId": "PR_1", "mergeMethod": "SQUASH", "expectedHeadOid": "a3f9c21" } }));
        assert!(disable_auto_merge_request("PR_1").query.contains("disablePullRequestAutoMerge("));
        let new = NewPullRequest { base: "main".into(), head: "feat/x".into(), title: "--draft".into(), body: "@/etc/passwd".into(), draft: true };
        assert_eq!(
            sent(&create_pr_request("R_1", &new)),
            json!({ "input": { "repositoryId": "R_1", "baseRefName": "main", "headRefName": "feat/x", "title": "--draft", "body": "@/etc/passwd", "draft": true } })
        );
        assert_eq!(rerun_args("github.com/nyx-term/nyx", 42, true), ["run", "rerun", "42", "--repo", "github.com/nyx-term/nyx", "--failed"]);
        assert_eq!(rerun_args("github.com/nyx-term/nyx", 42, false), ["run", "rerun", "42", "--repo", "github.com/nyx-term/nyx"]);
        assert_eq!(log_args("github.com/nyx-term/nyx", 7), ["run", "view", "--job", "7", "--log-failed", "--repo", "github.com/nyx-term/nyx"]);
    }

    #[test]
    fn checkout_needs_a_working_tree() {
        let mut gh = crate::github::tests::gh();
        gh.set_program(Some("/nonexistent/gh".into()));
        assert!(matches!(gh.checkout(1), Err(Error::Other(m)) if m.contains("working tree")));
    }
}
