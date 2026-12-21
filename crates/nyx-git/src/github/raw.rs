//! GitHub's GraphQL responses as they come, before they become the panel's
//! types: every field optional or defaulted, so a missing or null field
//! (a deleted user, a field the account may not read) never fails a parse.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{Error, Result};

/// The pull request fields every list row needs, as the GraphQL fragment
/// `Pr`. Used by the list, the attention and the detail queries.
macro_rules! pr_fragment {
    () => {
        "fragment Pr on PullRequest {
  id number title state isDraft url updatedAt createdAt
  author { login ... on User { name } }
  headRefName baseRefName isCrossRepository
  changedFiles additions deletions
  reviewDecision totalCommentsCount viewerDidAuthor
  reviewRequests(first: 30) { nodes { requestedReviewer { __typename ... on User { login name } ... on Team { slug name } ... on Bot { login } ... on Mannequin { login } } } }
  latestReviews(first: 30) { nodes { state submittedAt author { login ... on User { name } } } }
  commits(last: 1) { nodes { commit { oid statusCheckRollup { state contexts(first: 50) {
    totalCount
    checkRunCountsByState { state count }
    statusContextCountsByState { state count }
    nodes { __typename ... on CheckRun { name status conclusion startedAt checkSuite { app { name } workflowRun { workflow { name } } } } ... on StatusContext { context state } } } } } } }
}
"
    };
}
pub(crate) use pr_fragment;

/// A GraphQL connection: its nodes (any may be null) and total count.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Nodes<T> {
    #[serde(default = "Vec::new")]
    pub nodes: Vec<Option<T>>,
    #[serde(default)]
    pub total_count: u32,
    #[serde(default)]
    pub page_info: Option<PageInfo>,
}

impl<T> Nodes<T> {
    /// The non-null nodes.
    pub fn items(self) -> impl Iterator<Item = T> {
        self.nodes.into_iter().flatten()
    }

    /// The cursor of the next page, when there is one.
    pub fn next(&self) -> Option<String> {
        self.page_info.as_ref().filter(|p| p.has_next_page).and_then(|p| p.end_cursor.clone())
    }
}

/// Nodes of an optional connection.
pub(crate) fn items<T>(conn: Option<Nodes<T>>) -> Vec<T> {
    conn.map(|c| c.items().collect()).unwrap_or_default()
}

/// Paging state of a connection.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct PageInfo {
    pub has_next_page: bool,
    pub end_cursor: Option<String>,
}

/// A user, bot, organization or mannequin.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawActor {
    pub login: String,
    pub name: Option<String>,
}

/// A requested reviewer: a user (login, name), a team (slug, name) or a bot.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawReviewer {
    #[serde(rename = "__typename")]
    pub typename: String,
    pub login: Option<String>,
    pub slug: Option<String>,
    pub name: Option<String>,
}

/// One review request.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawRequest {
    pub requested_reviewer: Option<RawReviewer>,
}

/// A review as `latestReviews` lists it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawLatestReview {
    pub state: String,
    pub submitted_at: Option<String>,
    pub author: Option<RawActor>,
}

/// A count of checks in one state.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawCount {
    pub state: String,
    pub count: u32,
}

/// A check run's annotation.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawAnnotation {
    pub message: String,
    pub title: Option<String>,
    pub path: Option<String>,
}

/// The workflow behind a check run.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawCheckSuite {
    pub app: Option<RawActorName>,
    pub workflow_run: Option<RawWorkflowRun>,
}

/// Something with a name.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawActorName {
    pub name: Option<String>,
}

/// A workflow run.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawWorkflowRun {
    pub workflow: Option<RawActorName>,
    #[serde(rename = "databaseId")]
    pub database_id: Option<u64>,
}

/// A check run (GitHub Actions and other apps) or a commit status context.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawContext {
    #[serde(rename = "__typename")]
    pub typename: String,
    // CheckRun
    pub name: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub details_url: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub annotations: Option<Nodes<RawAnnotation>>,
    pub check_suite: Option<RawCheckSuite>,
    pub is_required: Option<bool>,
    pub database_id: Option<u64>,
    // StatusContext
    pub context: Option<String>,
    pub state: Option<String>,
    pub description: Option<String>,
    pub target_url: Option<String>,
    pub created_at: Option<String>,
}

/// The checks of a commit.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawContexts {
    pub total_count: u32,
    pub check_run_counts_by_state: Option<Vec<RawCount>>,
    pub status_context_counts_by_state: Option<Vec<RawCount>>,
    pub nodes: Vec<Option<RawContext>>,
}

/// A commit's combined check state.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawRollup {
    pub state: Option<String>,
    pub contexts: Option<RawContexts>,
}

/// The head commit, for its checks.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawCheckCommit {
    pub oid: String,
    pub status_check_rollup: Option<RawRollup>,
}

/// `{ commit { … } }`, as a pull request's commits list it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct RawCommitNode<T> {
    pub commit: T,
}

/// The `Pr` fragment.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RawPr {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub state: String,
    pub is_draft: bool,
    pub url: String,
    pub updated_at: String,
    pub created_at: String,
    pub author: Option<RawActor>,
    pub head_ref_name: String,
    pub base_ref_name: String,
    pub is_cross_repository: bool,
    pub changed_files: u32,
    pub additions: u32,
    pub deletions: u32,
    pub review_decision: Option<String>,
    pub total_comments_count: u32,
    pub viewer_did_author: bool,
    pub review_requests: Option<Nodes<RawRequest>>,
    pub latest_reviews: Option<Nodes<RawLatestReview>>,
    pub commits: Option<Nodes<RawCommitNode<RawCheckCommit>>>,
}

/// The value at `path` in `data`, read as `T`. A missing or null value is
/// [`Error::NotFound`] (GitHub answers null for a pull request it cannot
/// see); a value of the wrong shape is [`Error::Other`].
pub(crate) fn at<T: DeserializeOwned>(data: &Value, path: &[&str]) -> Result<T> {
    let mut v = data;
    for key in path {
        v = v.get(key).filter(|x| !x.is_null()).ok_or_else(|| Error::NotFound(format!("GitHub sent no {}", path.join("."))))?;
    }
    T::deserialize(v).map_err(|e| Error::Other(format!("Could not read GitHub's answer ({}): {e}", path.join("."))))
}
