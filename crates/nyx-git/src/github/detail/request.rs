use super::*;
use crate::github::raw::pr_fragment;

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
pub(super) const CONTEXTS_AT: &str = "/repository/pullRequest/checkCommit/nodes/0/commit/statusCheckRollup/contexts";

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
pub(super) fn more_checks(data: &mut Value, mut page: impl FnMut(&str) -> Result<Value>) {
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
