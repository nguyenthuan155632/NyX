//! The Pull requests screen: the rows, the filter chips with their counts,
//! the text filter, "Needs your attention" on the overview, and a branch's
//! pull request for the branches screen.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

use super::raw::{self, Nodes, RawActor, RawContexts, RawLatestReview, RawPr, RawRequest, at, items, pr_fragment};
use super::time::parse_time;
use super::{GitHub, Request};
use crate::error::Result;

/// Rows fetched per page of a list.
pub(crate) const PAGE_SIZE: u32 = 30;
/// Recent pull requests read for the branch → pull request lookup.
const BRANCH_PRS: u32 = 100;

/// A GitHub account as shown: login, and the display name when it has one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Person {
    /// The login, such as `zoe-a`; a team's slug for a team; `ghost` for a
    /// deleted account.
    pub login: String,
    /// The profile name, such as `Zoë Ångström`, when set.
    pub name: Option<String>,
}

impl Person {
    /// The name to show: the profile name, else the login.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&self.login)
    }

    pub(crate) fn from_raw(raw: Option<RawActor>) -> Person {
        match raw {
            Some(a) if !a.login.is_empty() => Person { login: a.login, name: a.name.filter(|n| !n.is_empty()) },
            // GitHub returns a null author for deleted accounts.
            _ => Person { login: "ghost".into(), name: None },
        }
    }
}

/// Where a pull request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrState {
    /// Open and ready for review.
    Open,
    /// Open as a draft.
    Draft,
    /// Merged.
    Merged,
    /// Closed without merging.
    Closed,
}

impl PrState {
    /// The word shown: `open`, `draft`, `merged`, `closed`.
    pub fn label(self) -> &'static str {
        match self {
            PrState::Open => "open",
            PrState::Draft => "draft",
            PrState::Merged => "merged",
            PrState::Closed => "closed",
        }
    }

    /// Open or draft: not merged or closed.
    pub fn is_open(self) -> bool {
        matches!(self, PrState::Open | PrState::Draft)
    }

    pub(crate) fn from_raw(state: &str, draft: bool) -> PrState {
        match state {
            "MERGED" => PrState::Merged,
            "CLOSED" => PrState::Closed,
            _ if draft => PrState::Draft,
            _ => PrState::Open,
        }
    }
}

/// How one check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CheckState {
    /// Finished and succeeded.
    Passed,
    /// Finished and failed, errored, timed out, could not start or
    /// needs action: what GitHub marks with a red cross.
    Failed,
    /// Queued, running or waiting.
    Pending,
    /// Skipped, neutral or stale: neither passed nor failed.
    Skipped,
    /// Cancelled (by hand, or by a newer run of its workflow): grey on
    /// GitHub, not a failure.
    Cancelled,
}

impl CheckState {
    /// The word shown: `Passed`, `Failed`, `Pending`, `Skipped`.
    pub fn label(self) -> &'static str {
        match self {
            CheckState::Passed => "Passed",
            CheckState::Failed => "Failed",
            CheckState::Pending => "Pending",
            CheckState::Skipped => "Skipped",
            CheckState::Cancelled => "Cancelled",
        }
    }

    /// Neither passed, failed nor still running (skipped, neutral, stale,
    /// cancelled): counted apart, and blocking nothing GitHub's own
    /// "checks" summary would not.
    pub fn is_neither(self) -> bool {
        matches!(self, CheckState::Skipped | CheckState::Cancelled)
    }

    /// A check run's state from its status and conclusion, or a status
    /// context's from its state; also the states `checkRunCountsByState`
    /// counts by.
    pub(crate) fn from_raw(status_or_state: &str, conclusion: Option<&str>) -> CheckState {
        match conclusion.unwrap_or(status_or_state) {
            "SUCCESS" => CheckState::Passed,
            "FAILURE" | "ERROR" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => CheckState::Failed,
            "CANCELLED" => CheckState::Cancelled,
            "NEUTRAL" | "SKIPPED" | "STALE" => CheckState::Skipped,
            _ => CheckState::Pending,
        }
    }
}

/// The checks column of a row: `1/2` with its colour, and the names of
/// failing checks for "Build NyX.app failed".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecksSummary {
    /// Checks that passed.
    pub passed: u32,
    /// Checks that failed.
    pub failed: u32,
    /// Checks still queued or running.
    pub pending: u32,
    /// Checks skipped, neutral, stale or cancelled.
    pub skipped: u32,
    /// All checks on the head commit.
    pub total: u32,
    /// Overall: failed if any failed, else pending if any is pending, else
    /// passed. `None` when there are no checks (the row shows `—`).
    pub state: Option<CheckState>,
    /// Names of the failed checks, in GitHub's order (of the first 50).
    pub failing: Vec<String>,
}

impl ChecksSummary {
    pub(crate) fn from_raw(contexts: Option<RawContexts>) -> ChecksSummary {
        let Some(c) = contexts else { return ChecksSummary::default() };
        let mut s = ChecksSummary::default();
        let raw: Vec<raw::RawContext> = c.nodes.into_iter().flatten().collect();
        // GitHub's counts take every run, a cancelled one a newer run
        // replaced too: the nodes, when they are all there, count each
        // check once, by its latest run, as GitHub's checks show them.
        let all = c.total_count > 0 && raw.len() >= c.total_count as usize;
        let nodes = latest_runs(raw);
        let counts = c.check_run_counts_by_state.into_iter().flatten().chain(c.status_context_counts_by_state.into_iter().flatten()).filter(|_| !all);
        let mut counted = false;
        for count in counts {
            counted = true;
            s.add(CheckState::from_raw(&count.state, None), count.count);
        }
        for node in nodes {
            let state = context_state(&node);
            if !counted {
                s.add(state, 1);
            }
            if state == CheckState::Failed {
                s.failing.push(context_name(&node));
            }
        }
        s.total = if counted { c.total_count.max(s.passed + s.failed + s.pending + s.skipped) } else { s.passed + s.failed + s.pending + s.skipped };
        s.state = if s.failed > 0 {
            Some(CheckState::Failed)
        } else if s.pending > 0 {
            Some(CheckState::Pending)
        } else if s.total > 0 {
            Some(CheckState::Passed)
        } else {
            None
        };
        s
    }
}

impl ChecksSummary {
    fn add(&mut self, state: CheckState, n: u32) {
        match state {
            CheckState::Passed => self.passed += n,
            CheckState::Failed => self.failed += n,
            CheckState::Pending => self.pending += n,
            CheckState::Skipped | CheckState::Cancelled => self.skipped += n,
        }
    }
}

/// One check, whatever its runs: its kind, its workflow (or app), its name.
type RunKey = (String, Option<String>, String);

/// The contexts as GitHub's checks list them: of several runs of one check
/// on the commit (one cancelled by the run after it, a re-run), only the
/// latest, where the first of them was. Status contexts come one per
/// context already.
pub(crate) fn latest_runs(nodes: Vec<raw::RawContext>) -> Vec<raw::RawContext> {
    let key = |c: &raw::RawContext| {
        let workflow = c.check_suite.as_ref().and_then(|s| s.workflow_run.as_ref()).and_then(|r| r.workflow.as_ref()).and_then(|w| w.name.clone());
        let app = c.check_suite.as_ref().and_then(|s| s.app.as_ref()).and_then(|a| a.name.clone());
        (c.typename.clone(), workflow.or(app), context_name(c))
    };
    // A later start wins; without times, the later in GitHub's order.
    let mut best: HashMap<RunKey, usize> = HashMap::new();
    let mut first: HashMap<RunKey, usize> = HashMap::new();
    for (i, c) in nodes.iter().enumerate() {
        let k = key(c);
        first.entry(k.clone()).or_insert(i);
        let newer = best.get(&k).is_none_or(|&b| c.started_at.as_deref().unwrap_or("") >= nodes[b].started_at.as_deref().unwrap_or(""));
        if newer {
            best.insert(k, i);
        }
    }
    let mut kept: Vec<(usize, raw::RawContext)> = nodes
        .into_iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let k = key(&c);
            (best.get(&k) == Some(&i)).then(|| (first[&k], c))
        })
        .collect();
    kept.sort_by_key(|(at, _)| *at);
    kept.into_iter().map(|(_, c)| c).collect()
}

/// A check run's or status context's state.
pub(crate) fn context_state(c: &raw::RawContext) -> CheckState {
    if c.typename == "StatusContext" {
        return CheckState::from_raw(c.state.as_deref().unwrap_or("PENDING"), None);
    }
    match c.status.as_deref() {
        Some("COMPLETED") => CheckState::from_raw("COMPLETED", c.conclusion.as_deref()),
        _ => CheckState::Pending,
    }
}

/// A check run's name, or a status context's context.
pub(crate) fn context_name(c: &raw::RawContext) -> String {
    c.name.clone().or_else(|| c.context.clone()).unwrap_or_default()
}

/// The review column of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReviewSummary {
    /// Your review is requested.
    YourReview,
    /// Approved (as GitHub decides, or by every reviewer so far).
    Approved,
    /// A reviewer requested changes.
    ChangesRequested,
    /// Reviews are requested or required and not all in.
    Pending,
    /// Nobody reviewed and nobody is asked to.
    None,
}

impl ReviewSummary {
    /// The words shown: "Your review", "Approved", "Changes requested",
    /// "Review pending", "No reviews".
    pub fn label(self) -> &'static str {
        match self {
            ReviewSummary::YourReview => "Your review",
            ReviewSummary::Approved => "Approved",
            ReviewSummary::ChangesRequested => "Changes requested",
            ReviewSummary::Pending => "Review pending",
            ReviewSummary::None => "No reviews",
        }
    }
}

/// A row of the Pull requests screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// GitHub's node id, which the actions take.
    pub id: String,
    /// The number, such as 418.
    pub number: u32,
    /// The title.
    pub title: String,
    /// Open, draft, merged or closed.
    pub state: PrState,
    /// Who opened it.
    pub author: Person,
    /// The head branch's name.
    pub head: String,
    /// The base branch's name.
    pub base: String,
    /// The head branch is in another repository (a fork).
    pub from_fork: bool,
    /// Last update, in seconds since the Unix epoch.
    pub updated_at: i64,
    /// Creation, in seconds since the Unix epoch.
    pub created_at: i64,
    /// Files changed.
    pub changed_files: u32,
    /// Lines added.
    pub additions: u32,
    /// Lines removed.
    pub deletions: u32,
    /// The head commit's checks.
    pub checks: ChecksSummary,
    /// The review column.
    pub review: ReviewSummary,
    /// Reviewers whose latest review requests changes.
    pub changes_requested_by: Vec<Person>,
    /// Reviewers whose latest review approves.
    pub approved_by: Vec<Person>,
    /// Comments: on the conversation and in review threads.
    pub comments: u32,
    /// The viewer's review is requested (directly; team requests count
    /// only in the Review requested list, which GitHub itself filters).
    pub review_requested: bool,
    /// The viewer opened it.
    pub viewer_is_author: bool,
    /// Its page on GitHub.
    pub url: String,
}

impl PullRequest {
    /// Whether the row matches the text filter: every word must be found,
    /// case-insensitively, in the title, the author's login or name, or the
    /// head or base branch; a word like `#41` (or `41`) also matches the
    /// numbers that start with those digits.
    pub fn matches(&self, filter: &str) -> bool {
        let haystack = [self.title.as_str(), &self.author.login, self.author.name.as_deref().unwrap_or(""), &self.head, &self.base].join("\n").to_lowercase();
        let number = self.number.to_string();
        filter.split_whitespace().all(|word| {
            let digits = word.strip_prefix('#').unwrap_or(word);
            let by_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && number.starts_with(digits);
            by_number || (!word.starts_with('#') && haystack.contains(&word.to_lowercase()))
        })
    }

    /// The `head → base` line; a fork's head shows as `fork:head`.
    pub fn branches(&self) -> String {
        let head = if self.from_fork { format!("fork:{}", self.head) } else { self.head.clone() };
        format!("{head} → {}", self.base)
    }
}

/// The rows of `prs` that match `filter` (see [`PullRequest::matches`]), in
/// order. An empty filter keeps them all.
pub fn filter_prs<'a>(prs: &'a [PullRequest], filter: &str) -> Vec<&'a PullRequest> {
    prs.iter().filter(|pr| pr.matches(filter)).collect()
}

/// A filter chip of the Pull requests screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrFilter {
    /// Every open pull request, drafts included.
    Open,
    /// Open pull requests you opened.
    Mine,
    /// Open pull requests waiting for your review (yours or a team's).
    ReviewRequested,
    /// Open drafts.
    Draft,
    /// Merged pull requests.
    Merged,
}

impl PrFilter {
    /// The chips in order; chip `n` has digit key `n + 1`.
    pub const ALL: [PrFilter; 5] = [PrFilter::Open, PrFilter::Mine, PrFilter::ReviewRequested, PrFilter::Draft, PrFilter::Merged];

    /// The chip's text.
    pub fn label(self) -> &'static str {
        match self {
            PrFilter::Open => "Open",
            PrFilter::Mine => "Mine",
            PrFilter::ReviewRequested => "Review requested",
            PrFilter::Draft => "Draft",
            PrFilter::Merged => "Merged",
        }
    }

    /// A short stable name, for cache file names.
    pub fn key(self) -> &'static str {
        match self {
            PrFilter::Open => "open",
            PrFilter::Mine => "mine",
            PrFilter::ReviewRequested => "review-requested",
            PrFilter::Draft => "draft",
            PrFilter::Merged => "merged",
        }
    }

    /// GitHub search qualifiers for the chip.
    fn qualifiers(self) -> &'static str {
        match self {
            PrFilter::Open => "is:open",
            PrFilter::Mine => "is:open author:@me",
            PrFilter::ReviewRequested => "is:open review-requested:@me",
            PrFilter::Draft => "is:open draft:true",
            PrFilter::Merged => "is:merged",
        }
    }

    /// The search query for the chip in `owner/name`, newest update first.
    pub(crate) fn search(self, owner: &str, name: &str) -> String {
        self.search_sorted(owner, name, PrSort::Updated)
    }

    /// The search query for the chip in `owner/name`, in the order `sort`.
    pub(crate) fn search_sorted(self, owner: &str, name: &str, sort: PrSort) -> String {
        format!("repo:{owner}/{name} is:pr {} {}", self.qualifiers(), sort.qualifier())
    }
}

/// The order of a list of pull requests, as GitHub's search sorts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrSort {
    /// Most recently updated first.
    #[default]
    Updated,
    /// Most recently opened first.
    Newest,
    /// Opened longest ago first.
    Oldest,
    /// Most comments first.
    MostCommented,
    /// Updated longest ago first.
    LeastUpdated,
}

impl PrSort {
    /// The menu's entries in order.
    pub const ALL: [PrSort; 5] = [PrSort::Updated, PrSort::Newest, PrSort::Oldest, PrSort::MostCommented, PrSort::LeastUpdated];

    /// The menu's text.
    pub fn label(self) -> &'static str {
        match self {
            PrSort::Updated => "Recently updated",
            PrSort::Newest => "Newest",
            PrSort::Oldest => "Oldest",
            PrSort::MostCommented => "Most commented",
            PrSort::LeastUpdated => "Least recently updated",
        }
    }

    /// The sort button's text.
    pub fn short(self) -> &'static str {
        match self {
            PrSort::Updated => "Updated",
            PrSort::Newest => "Newest",
            PrSort::Oldest => "Oldest",
            PrSort::MostCommented => "Comments",
            PrSort::LeastUpdated => "Least updated",
        }
    }

    /// A short stable name, for cache file names.
    pub fn key(self) -> &'static str {
        match self {
            PrSort::Updated => "updated",
            PrSort::Newest => "newest",
            PrSort::Oldest => "oldest",
            PrSort::MostCommented => "comments",
            PrSort::LeastUpdated => "least-updated",
        }
    }

    /// GitHub's search qualifier for it.
    fn qualifier(self) -> &'static str {
        match self {
            PrSort::Updated => "sort:updated-desc",
            PrSort::Newest => "sort:created-desc",
            PrSort::Oldest => "sort:created-asc",
            PrSort::MostCommented => "sort:comments-desc",
            PrSort::LeastUpdated => "sort:updated-asc",
        }
    }
}

/// The counts on the filter chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrCounts {
    /// Open pull requests.
    pub open: u32,
    /// Open pull requests by the viewer.
    pub mine: u32,
    /// Open pull requests waiting for the viewer's review.
    pub review_requested: u32,
    /// Open drafts.
    pub draft: u32,
    /// Merged pull requests.
    pub merged: u32,
}

impl PrCounts {
    /// The count for a chip.
    pub fn get(&self, filter: PrFilter) -> u32 {
        match filter {
            PrFilter::Open => self.open,
            PrFilter::Mine => self.mine,
            PrFilter::ReviewRequested => self.review_requested,
            PrFilter::Draft => self.draft,
            PrFilter::Merged => self.merged,
        }
    }
}

/// One page of a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrPage {
    /// The rows, most recently updated first.
    pub prs: Vec<PullRequest>,
    /// How many pull requests the filter matches in all.
    pub total: u32,
    /// Pass to [`GitHub::pull_requests`] for the next page; `None` on the
    /// last one.
    pub next: Option<String>,
}

/// Why a pull request is in "Needs your attention".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttentionReason {
    /// Someone asked for your review.
    ReviewRequested,
    /// Checks failed on your pull request; their names.
    CheckFailed(Vec<String>),
    /// Reviewers requested changes on your pull request.
    ChangesRequested(Vec<Person>),
}

/// A row of "Needs your attention".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attention {
    /// The pull request.
    pub pr: PullRequest,
    /// Why it needs you.
    pub reason: AttentionReason,
}

impl Attention {
    /// The reason as shown: "Your review requested", "Build NyX.app
    /// failed", "Changes requested by Kenji Mori".
    pub fn text(&self) -> String {
        match &self.reason {
            AttentionReason::ReviewRequested => "Your review requested".into(),
            AttentionReason::CheckFailed(names) => match names.as_slice() {
                [] => "A check failed".into(),
                [one] => format!("{one} failed"),
                [a, b] => format!("{a} and {b} failed"),
                more => format!("{} checks failed", more.len()),
            },
            AttentionReason::ChangesRequested(people) => {
                let names: Vec<&str> = people.iter().map(Person::display_name).collect();
                format!("Changes requested by {}", join_and(&names))
            }
        }
    }
}

/// "A", "A and B", "A, B and C".
pub(crate) fn join_and(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// "Needs your attention" from any mix of lists (duplicates are merged):
/// open pull requests where your review is requested, then your own with a
/// failing check or, failing that, with changes requested. One row per
/// pull request, most recently updated first.
pub fn attention(prs: &[PullRequest]) -> Vec<Attention> {
    let mut merged: Vec<PullRequest> = Vec::new();
    for pr in prs.iter().filter(|p| p.state.is_open()) {
        match merged.iter_mut().find(|m| m.number == pr.number) {
            Some(m) => m.review_requested |= pr.review_requested,
            None => merged.push(pr.clone()),
        }
    }
    let mut out: Vec<Attention> = merged
        .into_iter()
        .filter_map(|pr| {
            let reason = if pr.review_requested && !pr.viewer_is_author {
                AttentionReason::ReviewRequested
            } else if pr.viewer_is_author && pr.checks.failed > 0 {
                AttentionReason::CheckFailed(pr.checks.failing.clone())
            } else if pr.viewer_is_author && !pr.changes_requested_by.is_empty() {
                AttentionReason::ChangesRequested(pr.changes_requested_by.clone())
            } else {
                return None;
            };
            Some(Attention { pr, reason })
        })
        .collect();
    out.sort_by(|a, b| b.pr.updated_at.cmp(&a.pr.updated_at).then(b.pr.number.cmp(&a.pr.number)));
    out
}

/// A pull request as the branches screen shows it next to a branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchPr {
    /// The number.
    pub number: u32,
    /// Its state.
    pub state: PrState,
    /// The head branch.
    pub branch: String,
    /// The head branch is in another repository than this one and the
    /// checkout's other remotes on the host (a stranger's fork), so it is not
    /// the checkout's branch of the same name. A pull request from a fork
    /// that is one of the checkout's remotes (`origin` when `upstream` is
    /// the repository, the usual fork workflow) is not from a fork here.
    pub from_fork: bool,
    /// Last update, in seconds since the Unix epoch.
    pub updated_at: i64,
    /// Its page on GitHub.
    pub url: String,
}

impl BranchPr {
    /// The chip text, such as `#418 open`.
    pub fn label(&self) -> String {
        format!("#{} {}", self.number, self.state.label())
    }
}

/// The pull request of a branch of the checkout: an open (or draft) one
/// first, else the most recently updated. Pull requests from forks that are
/// not the checkout's remotes never match, since their head is someone
/// else's branch (see [`BranchPr::from_fork`]).
pub fn find_branch_pr<'a>(prs: &'a [BranchPr], branch: &str) -> Option<&'a BranchPr> {
    prs.iter().filter(|p| p.branch == branch && !p.from_fork).max_by(|a, b| (a.state.is_open(), a.updated_at, a.number).cmp(&(b.state.is_open(), b.updated_at, b.number)))
}

/// A `Pr` fragment as a row, from the viewer's point of view.
pub(crate) fn pr_from_raw(raw: RawPr, viewer: &str) -> Option<PullRequest> {
    if raw.id.is_empty() || raw.number == 0 {
        // A search hit that is an issue: the fragment selected nothing.
        return None;
    }
    let requests: Vec<RawRequest> = items(raw.review_requests);
    let review_requested = requests.iter().filter_map(|r| r.requested_reviewer.as_ref()).any(|r| r.typename == "User" && r.login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(viewer)));
    let reviews: Vec<RawLatestReview> = items(raw.latest_reviews);
    let by_state = |state: &str| -> Vec<Person> { reviews.iter().filter(|r| r.state == state).map(|r| Person::from_raw(r.author.as_ref().map(|a| RawActor { login: a.login.clone(), name: a.name.clone() }))).collect() };
    let changes_requested_by = by_state("CHANGES_REQUESTED");
    let approved_by = by_state("APPROVED");
    let commented = reviews.iter().any(|r| r.state == "COMMENTED");
    let review = review_summary(raw.review_decision.as_deref(), review_requested, !requests.is_empty(), !changes_requested_by.is_empty(), !approved_by.is_empty(), commented);
    let contexts = raw.commits.and_then(|c| c.items().last()).and_then(|n| n.commit.status_check_rollup).and_then(|r| r.contexts);
    Some(PullRequest {
        id: raw.id,
        number: raw.number,
        title: raw.title,
        state: PrState::from_raw(&raw.state, raw.is_draft),
        author: Person::from_raw(raw.author),
        head: raw.head_ref_name,
        base: raw.base_ref_name,
        from_fork: raw.is_cross_repository,
        updated_at: parse_time(&raw.updated_at).unwrap_or(0),
        created_at: parse_time(&raw.created_at).unwrap_or(0),
        changed_files: raw.changed_files,
        additions: raw.additions,
        deletions: raw.deletions,
        checks: ChecksSummary::from_raw(contexts),
        review,
        changes_requested_by,
        approved_by,
        comments: raw.total_comments_count,
        review_requested,
        viewer_is_author: raw.viewer_did_author,
        url: raw.url,
    })
}

/// The review column: your review when it is requested; else GitHub's
/// decision when the branch requires reviews; else from the latest reviews
/// and the open requests.
fn review_summary(decision: Option<&str>, yours: bool, requested: bool, changes: bool, approved: bool, commented: bool) -> ReviewSummary {
    if yours {
        return ReviewSummary::YourReview;
    }
    match decision {
        Some("APPROVED") => return ReviewSummary::Approved,
        Some("CHANGES_REQUESTED") => return ReviewSummary::ChangesRequested,
        Some("REVIEW_REQUIRED") => return ReviewSummary::Pending,
        _ => {}
    }
    if changes {
        ReviewSummary::ChangesRequested
    } else if requested {
        ReviewSummary::Pending
    } else if approved {
        ReviewSummary::Approved
    } else if commented {
        ReviewSummary::Pending
    } else {
        ReviewSummary::None
    }
}

const COUNTS_QUERY: &str = "query($open: String!, $mine: String!, $requested: String!, $draft: String!, $merged: String!) {
  open: search(query: $open, type: ISSUE, first: 0) { issueCount }
  mine: search(query: $mine, type: ISSUE, first: 0) { issueCount }
  requested: search(query: $requested, type: ISSUE, first: 0) { issueCount }
  draft: search(query: $draft, type: ISSUE, first: 0) { issueCount }
  merged: search(query: $merged, type: ISSUE, first: 0) { issueCount }
}";

const LIST_QUERY: &str = concat!(
    "query($q: String!, $first: Int!, $after: String) {
  viewer { login }
  search(query: $q, type: ISSUE, first: $first, after: $after) {
    issueCount
    pageInfo { hasNextPage endCursor }
    nodes { ...Pr }
  }
}
",
    pr_fragment!()
);

/// "Needs your attention" and the branches' pull requests in one request,
/// each part read by its own parser.
const WATCH_QUERY: &str = concat!(
    "query($requested: String!, $mine: String!, $q: String!, $first: Int!) {
  viewer { login }
  requested: search(query: $requested, type: ISSUE, first: 50) { nodes { ...Pr } }
  mine: search(query: $mine, type: ISSUE, first: 50) { nodes { ...Pr } }
  search(query: $q, type: ISSUE, first: $first) {
    nodes { ... on PullRequest { number state isDraft headRefName isCrossRepository headRepository { name owner { login } } updatedAt url } }
  }
}
",
    pr_fragment!()
);

const BRANCH_PR_QUERY: &str = "query($owner: String!, $name: String!, $branch: String!) {
  repository(owner: $owner, name: $name) {
    pullRequests(headRefName: $branch, first: 20, orderBy: { field: UPDATED_AT, direction: DESC }) {
      nodes { number state isDraft headRefName isCrossRepository headRepository { name owner { login } } updatedAt url }
    }
  }
}";

pub(crate) fn counts_request(owner: &str, name: &str) -> Request {
    let q = |f: PrFilter| format!("repo:{owner}/{name} is:pr {}", f.qualifiers());
    Request::query(
        COUNTS_QUERY,
        json!({
            "open": q(PrFilter::Open),
            "mine": q(PrFilter::Mine),
            "requested": q(PrFilter::ReviewRequested),
            "draft": q(PrFilter::Draft),
            "merged": q(PrFilter::Merged),
        }),
    )
}

pub(crate) fn list_request(owner: &str, name: &str, filter: PrFilter, sort: PrSort, after: Option<&str>) -> Request {
    Request::query(LIST_QUERY, json!({ "q": filter.search_sorted(owner, name, sort), "first": PAGE_SIZE, "after": after }))
}

pub(crate) fn watch_request(owner: &str, name: &str) -> Request {
    Request::query(
        WATCH_QUERY,
        json!({
            "requested": PrFilter::ReviewRequested.search(owner, name),
            "mine": PrFilter::Mine.search(owner, name),
            "q": format!("repo:{owner}/{name} is:pr sort:updated-desc"),
            "first": BRANCH_PRS,
        }),
    )
}

pub(crate) fn branch_pr_request(owner: &str, name: &str, branch: &str) -> Request {
    Request::query(BRANCH_PR_QUERY, json!({ "owner": owner, "name": name, "branch": branch }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueCount {
    issue_count: u32,
}

pub(crate) fn parse_counts(data: &Value) -> Result<PrCounts> {
    let n = |key: &str| at::<IssueCount>(data, &[key]).map(|c| c.issue_count);
    Ok(PrCounts { open: n("open")?, mine: n("mine")?, review_requested: n("requested")?, draft: n("draft")?, merged: n("merged")? })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    #[serde(default)]
    issue_count: u32,
    #[serde(flatten)]
    nodes: Nodes<RawPr>,
}

fn viewer(data: &Value) -> String {
    data.pointer("/viewer/login").and_then(Value::as_str).unwrap_or_default().to_string()
}

pub(crate) fn parse_page(data: &Value, filter: PrFilter) -> Result<PrPage> {
    let viewer = viewer(data);
    let search: Search = at(data, &["search"])?;
    let next = search.nodes.next();
    let mut prs: Vec<PullRequest> = search.nodes.items().filter_map(|raw| pr_from_raw(raw, &viewer)).collect();
    if filter == PrFilter::ReviewRequested {
        // GitHub matched these on the viewer or one of their teams.
        for pr in &mut prs {
            pr.review_requested = true;
            if pr.review != ReviewSummary::YourReview {
                pr.review = ReviewSummary::YourReview;
            }
        }
    }
    Ok(PrPage { prs, total: search.issue_count, next })
}

pub(crate) fn parse_attention(data: &Value) -> Result<Vec<Attention>> {
    let viewer = viewer(data);
    let rows = |key: &str| -> Result<Vec<PullRequest>> { Ok(at::<Nodes<RawPr>>(data, &[key])?.items().filter_map(|raw| pr_from_raw(raw, &viewer)).collect()) };
    let mut prs = rows("requested")?;
    for pr in &mut prs {
        pr.review_requested = true;
    }
    prs.extend(rows("mine")?);
    Ok(attention(&prs))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawBranchPr {
    number: u32,
    state: String,
    is_draft: bool,
    head_ref_name: String,
    is_cross_repository: bool,
    head_repository: Option<RawHeadRepository>,
    updated_at: String,
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawHeadRepository {
    name: String,
    owner: Option<RawLogin>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawLogin {
    login: String,
}

/// `checkout_repos`: `owner/name` (lower case) of the checkout's remotes on
/// the host; a pull request whose head is one of them is not from a fork.
fn branch_prs_from(nodes: Nodes<RawBranchPr>, checkout_repos: &[String]) -> Vec<BranchPr> {
    let own = |r: &RawBranchPr| {
        // A deleted fork has no head repository: someone else's, then.
        r.head_repository.as_ref().and_then(|h| Some(format!("{}/{}", h.owner.as_ref()?.login, h.name).to_ascii_lowercase())).is_some_and(|key| checkout_repos.contains(&key))
    };
    nodes
        .items()
        .filter(|r| r.number != 0)
        .map(|r| BranchPr {
            from_fork: r.is_cross_repository && !own(&r),
            number: r.number,
            state: PrState::from_raw(&r.state, r.is_draft),
            branch: r.head_ref_name,
            updated_at: parse_time(&r.updated_at).unwrap_or(0),
            url: r.url,
        })
        .collect()
}

pub(crate) fn parse_branch_prs(data: &Value, checkout_repos: &[String]) -> Result<Vec<BranchPr>> {
    Ok(branch_prs_from(at(data, &["search"])?, checkout_repos))
}

/// What every screen of the panel shares from GitHub: "Needs your
/// attention" and each branch's pull request ([`GitHub::watch`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    /// The open pull requests that need you, most pressing first.
    pub attention: Vec<Attention>,
    /// The most recently updated pull requests, for [`find_branch_pr`].
    pub branches: Vec<BranchPr>,
}

pub(crate) fn parse_watch(data: &Value, checkout_repos: &[String]) -> Result<Watch> {
    Ok(Watch { attention: parse_attention(data)?, branches: parse_branch_prs(data, checkout_repos)? })
}

pub(crate) fn parse_branch_pr(data: &Value, branch: &str, checkout_repos: &[String]) -> Result<Option<BranchPr>> {
    let prs = branch_prs_from(at(data, &["repository", "pullRequests"])?, checkout_repos);
    Ok(find_branch_pr(&prs, branch).cloned())
}

impl GitHub {
    /// The counts on the five filter chips, in one request.
    pub fn pr_counts(&self) -> Result<PrCounts> {
        parse_counts(&self.graphql(&counts_request(&self.owner, &self.name))?)
    }

    /// A page of the list for `filter` in the order `sort`; `after` is the
    /// previous page's [`PrPage::next`], `None` for the first page.
    pub fn pull_requests(&self, filter: PrFilter, sort: PrSort, after: Option<&str>) -> Result<PrPage> {
        parse_page(&self.graphql(&list_request(&self.owner, &self.name, filter, sort, after))?, filter)
    }

    /// "Needs your attention" (the open pull requests waiting for your
    /// review and your own open ones with failing checks or changes
    /// requested, up to 50 of each) and the most recently updated pull
    /// requests, for showing each branch's with [`find_branch_pr`]: one
    /// gh and one round trip.
    pub fn watch(&self) -> Result<Watch> {
        parse_watch(&self.graphql(&watch_request(&self.owner, &self.name))?, &self.checkout_repos)
    }

    /// The pull request of one branch of this repository (see
    /// [`find_branch_pr`]), however old.
    pub fn branch_pull_request(&self, branch: &str) -> Result<Option<BranchPr>> {
        parse_branch_pr(&self.graphql(&branch_pr_request(&self.owner, &self.name, branch))?, branch, &self.checkout_repos)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/github/{name}", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let body: Value = serde_json::from_str(&text).unwrap();
        body["data"].clone()
    }

    fn open_page() -> PrPage {
        parse_page(&fixture("list-open.json"), PrFilter::Open).unwrap()
    }

    #[test]
    fn requests_name_the_repository_and_filter() {
        let req = list_request("nyx-term", "nyx", PrFilter::Mine, PrSort::Updated, None);
        assert!(!req.mutation);
        assert_eq!(req.variables, json!({ "q": "repo:nyx-term/nyx is:pr is:open author:@me sort:updated-desc", "first": 30, "after": null }));
        // Each order is GitHub's search sort, on the query, not the page.
        for (sort, q) in [
            (PrSort::Newest, "sort:created-desc"),
            (PrSort::Oldest, "sort:created-asc"),
            (PrSort::MostCommented, "sort:comments-desc"),
            (PrSort::LeastUpdated, "sort:updated-asc"),
        ] {
            assert_eq!(list_request("nyx-term", "nyx", PrFilter::Open, sort, None).variables["q"], format!("repo:nyx-term/nyx is:pr is:open {q}"));
        }
        assert_eq!(PrSort::ALL.map(PrSort::label), ["Recently updated", "Newest", "Oldest", "Most commented", "Least recently updated"]);
        let req = list_request("nyx-term", "nyx", PrFilter::Merged, PrSort::Updated, Some("Y3Vyc29yOjMw"));
        assert_eq!(req.variables["after"], "Y3Vyc29yOjMw");
        assert_eq!(req.variables["q"], "repo:nyx-term/nyx is:pr is:merged sort:updated-desc");
        assert!(req.query.contains("...Pr") && req.query.contains("fragment Pr on PullRequest"));
        let counts = counts_request("nyx-term", "nyx");
        assert_eq!(
            counts.variables,
            json!({
                "open": "repo:nyx-term/nyx is:pr is:open",
                "mine": "repo:nyx-term/nyx is:pr is:open author:@me",
                "requested": "repo:nyx-term/nyx is:pr is:open review-requested:@me",
                "draft": "repo:nyx-term/nyx is:pr is:open draft:true",
                "merged": "repo:nyx-term/nyx is:pr is:merged",
            })
        );
        let branch = branch_pr_request("nyx-term", "nyx", "-x");
        assert_eq!(branch.variables, json!({ "owner": "nyx-term", "name": "nyx", "branch": "-x" }));
    }

    #[test]
    fn counts() {
        assert_eq!(parse_counts(&fixture("counts.json")).unwrap(), PrCounts { open: 7, mine: 2, review_requested: 1, draft: 1, merged: 128 });
    }

    #[test]
    fn list_rows() {
        let page = open_page();
        assert_eq!(page.total, 7);
        assert_eq!(page.next.as_deref(), Some("Y3Vyc29yOjc="));
        let numbers: Vec<u32> = page.prs.iter().map(|p| p.number).collect();
        assert_eq!(numbers, [418, 412, 409, 407, 405], "the issue hit is skipped");

        let p418 = &page.prs[0];
        assert_eq!(p418.title, "Add fuzzy history palette (⌃R) with per-directory ranking");
        assert_eq!(p418.state, PrState::Open);
        assert_eq!(p418.author, Person { login: "you-dev".into(), name: Some("You Dev".into()) });
        assert_eq!(p418.branches(), "feat/history-palette → main");
        assert_eq!(p418.updated_at, parse_time("2026-12-20T22:00:00Z").unwrap());
        assert_eq!((p418.changed_files, p418.additions, p418.deletions, p418.comments), (9, 212, 31, 6));
        assert_eq!(p418.checks, ChecksSummary { passed: 1, failed: 1, pending: 0, skipped: 0, total: 2, state: Some(CheckState::Failed), failing: vec!["Build NyX.app".into()] });
        assert_eq!(p418.review, ReviewSummary::Pending);
        assert_eq!(p418.review.label(), "Review pending");
        assert!(p418.viewer_is_author && !p418.review_requested);
        assert_eq!(p418.approved_by.iter().map(Person::display_name).collect::<Vec<_>>(), ["Zoë Ångström"]);

        let p412 = &page.prs[1];
        assert_eq!(p412.review, ReviewSummary::YourReview, "requested from the viewer by login");
        assert!(p412.review_requested);
        assert_eq!(p412.checks.state, Some(CheckState::Passed));
        assert_eq!(p412.changed_files, 43);

        let p409 = &page.prs[2];
        assert_eq!(p409.review, ReviewSummary::Approved);
        assert_eq!(p409.checks, ChecksSummary { passed: 0, failed: 0, pending: 2, skipped: 0, total: 2, state: Some(CheckState::Pending), failing: vec![] });

        let p407 = &page.prs[3];
        assert_eq!(p407.state, PrState::Draft);
        assert_eq!(p407.checks.state, None, "no checks shows as —");
        assert_eq!(p407.review, ReviewSummary::None);
        assert_eq!(p407.review.label(), "No reviews");
        assert_eq!(p407.author, Person { login: "ghost".into(), name: None }, "a deleted account");
        assert!(p407.from_fork);
        assert_eq!(p407.branches(), "fork:feat/sixel-graphics → main");

        let p405 = &page.prs[4];
        assert_eq!(p405.review, ReviewSummary::ChangesRequested);
        assert_eq!(p405.changes_requested_by, [Person { login: "kenji-m".into(), name: Some("Kenji Mori".into()) }]);
        assert_eq!(p405.checks.passed, 2);
    }

    #[test]
    fn review_requested_list_marks_every_row() {
        let page = parse_page(&fixture("list-open.json"), PrFilter::ReviewRequested).unwrap();
        assert!(page.prs.iter().all(|p| p.review_requested && p.review == ReviewSummary::YourReview));
    }

    #[test]
    fn review_column() {
        use ReviewSummary as R;
        assert_eq!(review_summary(Some("APPROVED"), true, true, false, true, false), R::YourReview);
        assert_eq!(review_summary(Some("APPROVED"), false, true, false, true, false), R::Approved);
        assert_eq!(review_summary(Some("REVIEW_REQUIRED"), false, false, false, true, false), R::Pending);
        assert_eq!(review_summary(None, false, true, true, false, false), R::ChangesRequested);
        assert_eq!(review_summary(None, false, true, false, true, false), R::Pending);
        assert_eq!(review_summary(None, false, false, false, true, false), R::Approved);
        assert_eq!(review_summary(None, false, false, false, false, true), R::Pending);
        assert_eq!(review_summary(None, false, false, false, false, false), R::None);
    }

    #[test]
    fn check_states() {
        use CheckState as C;
        assert_eq!(C::from_raw("COMPLETED", Some("SUCCESS")), C::Passed);
        for failed in ["FAILURE", "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE"] {
            assert_eq!(C::from_raw("COMPLETED", Some(failed)), C::Failed);
        }
        // As GitHub shows them: grey, not failures.
        assert_eq!(C::from_raw("COMPLETED", Some("CANCELLED")), C::Cancelled);
        for neither in ["SKIPPED", "NEUTRAL", "STALE"] {
            assert_eq!(C::from_raw("COMPLETED", Some(neither)), C::Skipped);
        }
        assert!(C::Cancelled.is_neither() && C::Skipped.is_neither() && !C::Failed.is_neither());
        assert_eq!(C::from_raw("IN_PROGRESS", None), C::Pending);
        assert_eq!(C::from_raw("ERROR", None), C::Failed);
        assert_eq!(C::from_raw("EXPECTED", None), C::Pending);
    }

    /// A run cancelled by a newer run of the same check on the head commit
    /// counts for nothing: the newer run decides, as on GitHub.
    #[test]
    fn the_latest_run_of_a_check_decides() {
        let run = |name: &str, conclusion: &str, started: &str| {
            json!({ "__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": conclusion, "startedAt": started,
                "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } } })
        };
        let contexts = |nodes: Vec<Value>, counts: Value| -> RawContexts {
            serde_json::from_value(json!({ "totalCount": nodes.len(), "checkRunCountsByState": counts, "nodes": nodes })).unwrap()
        };
        // The cancelled run first, its re-run after: passed.
        let nodes = vec![run("Test", "CANCELLED", "2026-01-01T10:00:00Z"), run("Test", "SUCCESS", "2026-01-01T10:05:00Z"), run("Lint", "SUCCESS", "2026-01-01T10:00:00Z")];
        let counts = json!([{ "state": "CANCELLED", "count": 1 }, { "state": "SUCCESS", "count": 2 }]);
        let s = ChecksSummary::from_raw(Some(contexts(nodes, counts)));
        assert_eq!((s.passed, s.failed, s.skipped, s.total, s.state), (2, 0, 0, 2, Some(CheckState::Passed)));
        assert!(s.failing.is_empty());
        // The newer run is the one that failed, whatever the order.
        let nodes = vec![run("Test", "FAILURE", "2026-01-01T10:05:00Z"), run("Test", "SUCCESS", "2026-01-01T10:00:00Z")];
        let s = ChecksSummary::from_raw(Some(contexts(nodes, json!([]))));
        assert_eq!((s.failed, s.total, s.failing.clone()), (1, 1, vec!["Test".to_string()]));
        // A run cancelled on its own (nothing newer) is not a failure.
        let s = ChecksSummary::from_raw(Some(contexts(vec![run("Test", "CANCELLED", "2026-01-01T10:00:00Z")], json!([]))));
        assert_eq!((s.failed, s.skipped, s.state), (0, 1, Some(CheckState::Passed)));
        // Two checks of the same name in two workflows are two checks.
        let other = json!({ "__typename": "CheckRun", "name": "Test", "status": "COMPLETED", "conclusion": "FAILURE", "checkSuite": { "workflowRun": { "workflow": { "name": "Nightly" } } } });
        let s = ChecksSummary::from_raw(Some(contexts(vec![run("Test", "SUCCESS", "2026-01-01T10:00:00Z"), other], json!([]))));
        assert_eq!((s.passed, s.failed), (1, 1));
    }

    #[test]
    fn text_filter() {
        let page = open_page();
        let numbers = |f: &str| filter_prs(&page.prs, f).iter().map(|p| p.number).collect::<Vec<_>>();
        assert_eq!(numbers(""), [418, 412, 409, 407, 405]);
        assert_eq!(numbers("#41"), [418, 412]);
        assert_eq!(numbers("#412"), [412]);
        assert_eq!(numbers("409"), [409]);
        assert_eq!(numbers("PALETTE"), [418]);
        assert_eq!(numbers("kenji"), [409], "by display name");
        assert_eq!(numbers("zoe-a"), [412], "by login");
        assert_eq!(numbers("perf/ main"), [409, 405], "every word, branch names too");
        assert_eq!(numbers("#csv"), Vec::<u32>::new());
        assert_eq!(numbers("ångström"), [412], "case folding beyond ASCII");
    }

    #[test]
    fn needs_attention() {
        let rows = parse_attention(&fixture("attention.json")).unwrap();
        let shown: Vec<(u32, String)> = rows.iter().map(|a| (a.pr.number, a.text())).collect();
        assert_eq!(
            shown,
            [(418, "Build NyX.app failed".to_string()), (412, "Your review requested".to_string()), (405, "Changes requested by Kenji Mori".to_string())]
        );
        assert_eq!(rows[1].pr.author.display_name(), "Zoë Ångström");
    }

    #[test]
    fn attention_merges_lists_and_skips_closed() {
        let mut prs = open_page().prs;
        let mut again = prs[2].clone();
        again.review_requested = true;
        prs.push(again);
        prs[0].state = PrState::Merged;
        let numbers: Vec<u32> = attention(&prs).iter().map(|a| a.pr.number).collect();
        assert_eq!(numbers, [409, 412, 405], "a merged PR never needs attention; a duplicate merges its flags");
        let people = vec![Person { login: "kenji-m".into(), name: Some("Kenji Mori".into()) }, Person { login: "priya-n".into(), name: None }];
        assert_eq!(Attention { pr: prs[4].clone(), reason: AttentionReason::ChangesRequested(people) }.text(), "Changes requested by Kenji Mori and priya-n");
        let failed = |names: &[&str]| Attention { pr: prs[1].clone(), reason: AttentionReason::CheckFailed(names.iter().map(|s| s.to_string()).collect()) }.text();
        assert_eq!(failed(&["Test", "Lint"]), "Test and Lint failed");
        assert_eq!(failed(&["a", "b", "c"]), "3 checks failed");
        assert_eq!(join_and(&["A", "B", "C"]), "A, B and C");
    }

    /// One request carries both lists; each is read as its own request
    /// would read it, and what is kept on disk comes back the same.
    #[test]
    fn watch_is_one_request_for_both_lists() {
        let req = watch_request("nyx-term", "nyx");
        assert_eq!(req.variables["q"], "repo:nyx-term/nyx is:pr sort:updated-desc");
        assert_eq!(req.variables["first"], BRANCH_PRS);
        assert_eq!(req.variables["requested"], "repo:nyx-term/nyx is:pr is:open review-requested:@me sort:updated-desc");
        assert!(req.query.contains("requested: search") && req.query.contains("mine: search") && req.query.contains("fragment Pr on PullRequest"));
        let mut data = fixture("attention.json");
        data["search"] = fixture("branch-prs.json")["search"].clone();
        let w = parse_watch(&data, &[]).unwrap();
        assert_eq!(w.attention, parse_attention(&fixture("attention.json")).unwrap());
        assert_eq!(w.branches, parse_branch_prs(&fixture("branch-prs.json"), &[]).unwrap());
        let back: Watch = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        assert_eq!(back, w);
    }

    #[test]
    fn branch_lookup() {
        let prs = parse_branch_prs(&fixture("branch-prs.json"), &[]).unwrap();
        assert_eq!(prs.len(), 5);
        assert_eq!(find_branch_pr(&prs, "feat/history-palette").map(BranchPr::label).as_deref(), Some("#418 open"), "the open one wins over an older closed one");
        assert_eq!(find_branch_pr(&prs, "fix/scrollback-clamp").map(BranchPr::label).as_deref(), Some("#396 merged"));
        assert_eq!(find_branch_pr(&prs, "main"), None, "a fork's main is not ours");
        assert_eq!(find_branch_pr(&prs, "nope"), None);
        let one = parse_branch_pr(&json!({ "repository": { "pullRequests": { "nodes": [
            { "number": 7, "state": "CLOSED", "isDraft": false, "headRefName": "x", "isCrossRepository": false, "updatedAt": "2026-01-02T00:00:00Z", "url": "u7" },
            { "number": 9, "state": "OPEN", "isDraft": true, "headRefName": "x", "isCrossRepository": false, "updatedAt": "2026-01-01T00:00:00Z", "url": "u9" }
        ] } } }), "x", &[]).unwrap();
        assert_eq!(one.map(|p| p.label()).as_deref(), Some("#9 draft"));
    }

    #[test]
    fn pull_requests_from_the_checkouts_fork_are_its_branches() {
        // upstream = nyx-term/nyx (the handle), origin = you-dev/nyx (the fork
        // the branch is pushed to), and a stranger's fork with the same name.
        let data = json!({ "repository": { "pullRequests": { "nodes": [
            { "number": 5, "state": "OPEN", "isDraft": false, "headRefName": "feat/x", "isCrossRepository": true, "headRepository": { "name": "nyx", "owner": { "login": "stranger" } }, "updatedAt": "2026-01-03T00:00:00Z", "url": "u5" },
            { "number": 4, "state": "OPEN", "isDraft": false, "headRefName": "feat/x", "isCrossRepository": true, "headRepository": { "name": "nyx", "owner": { "login": "You-Dev" } }, "updatedAt": "2026-01-02T00:00:00Z", "url": "u4" },
            { "number": 3, "state": "CLOSED", "isDraft": false, "headRefName": "feat/x", "isCrossRepository": true, "headRepository": null, "updatedAt": "2026-01-04T00:00:00Z", "url": "u3" }
        ] } } });
        let checkout = ["nyx-term/nyx".to_string(), "you-dev/nyx".to_string()];
        assert_eq!(parse_branch_pr(&data, "feat/x", &checkout).unwrap().map(|p| p.number), Some(4));
        assert_eq!(parse_branch_pr(&data, "feat/x", &[]).unwrap(), None, "without a checkout every fork is someone else's");
        let search = json!({ "search": { "nodes": data["repository"]["pullRequests"]["nodes"].clone() } });
        let prs = parse_branch_prs(&search, &checkout).unwrap();
        assert_eq!(prs.iter().map(|p| (p.number, p.from_fork)).collect::<Vec<_>>(), [(5, true), (4, false), (3, true)]);
        assert_eq!(find_branch_pr(&prs, "feat/x").map(|p| p.number), Some(4));
    }
}
