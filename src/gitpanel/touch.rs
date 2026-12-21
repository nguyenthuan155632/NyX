//! What each write of the panel changes, so every place that shows it is
//! read again without `r`: the seam is `Panel::deliver`, which looks up
//! the answer's tag here (`of`) and tells every screen (`Screen::touched`),
//! the one on top or not, and the GitHub store. A screen not in view marks
//! what it holds stale and reads it when it shows again.
//!
//! GitHub answers a read made right after a write from where the write has
//! not landed yet, the lists, their counts and "Needs your attention" most
//! of all (they come from its search, which lags by seconds). So a write
//! is read again at once and once more a little later (`RECHECKS`), and
//! what the write is known to have changed (`Patch`) shows at once and is
//! laid again over every read that comes before GitHub has it, for a short
//! while (`WINDOW`).

use std::time::Duration;

use nyx_git::github::{Person, PrCounts, PrFilter, PrState, PullRequest, PullRequestDetail, Review, ReviewEvent, ReviewState, ReviewSummary, Reviewer, TimelineItem};

/// What a write changes, by kind of data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touches {
    /// The pull request a page shows: its detail (the Conversation, the
    /// reviewers, the merge box, the checks) and the review's threads.
    pub pr: bool,
    /// The changed files of the pull request shown: their viewed marks.
    pub files: bool,
    /// The lists of pull requests and the filters' counts.
    pub lists: bool,
    /// What the screens share from GitHub: "Needs your attention" and each
    /// branch's pull request (the Overview's branch card, the Branches rows).
    pub hub: bool,
    /// The repository's status: HEAD, the upstream, the working tree.
    pub status: bool,
    /// Branches and tags: the Branches list, the Commits log's refs and its
    /// branch picker.
    pub refs: bool,
}

const fn t(pr: bool, files: bool, lists: bool, hub: bool, status: bool, refs: bool) -> Touches {
    Touches { pr, files, lists, hub, status, refs }
}

/// Every write the panel makes, by the tag of its job, and what it
/// touches. Reads are not here.
pub const WRITES: &[(&str, Touches)] = &[
    // A pull request's review.
    ("rv-submit", t(true, false, true, true, false, false)),
    ("rv-discard", t(true, false, false, false, false, false)),
    ("rv-comment", t(true, false, false, false, false, false)),
    ("rv-reply", t(true, false, true, false, false, false)),
    ("rv-resolve", t(true, false, false, false, false, false)),
    ("rv-viewed", t(false, true, false, false, false, false)),
    // A pull request's page.
    ("pr-comment", t(true, false, true, false, false, false)),
    ("pr-reply", t(true, false, true, false, false, false)),
    ("pr-edit", t(true, false, true, true, false, false)),
    ("pr-delete", t(true, false, true, false, false, false)),
    ("pr-react", t(true, false, false, false, false, false)),
    ("pr-resolve", t(true, false, false, false, false, false)),
    ("pr-request", t(true, false, true, true, false, false)),
    ("pr-rerun", t(true, false, true, true, false, false)),
    ("pr-state", t(true, false, true, true, false, false)),
    ("pr-merge", t(true, false, true, true, true, true)),
    ("pr-auto", t(true, false, true, false, false, false)),
    ("pr-checkout", t(false, false, false, true, true, true)),
    // A new pull request.
    ("pr-new-create", t(false, false, true, true, false, false)),
    ("pr-new-push", t(true, false, true, true, true, true)),
    // The working tree, the index, HEAD.
    ("stage", t(false, false, false, false, true, false)),
    ("unstage", t(false, false, false, false, true, false)),
    ("stage_all", t(false, false, false, false, true, false)),
    ("commit", t(false, false, false, false, true, true)),
    ("checkout", t(false, false, false, false, true, true)),
    // The remote: what a pull request's head is, and the branch chips.
    ("fetch", t(false, false, false, false, true, true)),
    ("pull", t(false, false, false, false, true, true)),
    ("push", t(true, false, true, true, true, true)),
    ("force_push", t(true, false, true, true, true, true)),
    ("delete_remote", t(true, false, true, true, true, true)),
    // Branches and tags.
    ("create", t(false, false, false, false, true, true)),
    ("rename", t(false, false, false, true, true, true)),
    ("delete", t(false, false, false, true, true, true)),
    ("branch_here", t(false, false, false, false, true, true)),
    ("tag_here", t(false, false, false, false, false, true)),
];

/// What the write of job `tag` touches; `None` for a read.
pub fn of(tag: &str) -> Option<Touches> {
    WRITES.iter().find(|(w, _)| *w == tag).map(|(_, t)| *t)
}

/// When a write is read again after its answer, besides at once: GitHub's
/// search has it after a few seconds, rarely after more.
pub const RECHECKS: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(16)];

/// How long what a write changed is laid over reads that do not have it
/// yet. The last recheck comes after it: what GitHub says then stands.
pub const WINDOW: Duration = Duration::from_secs(14);

/// What a write is known to have changed on a pull request, before GitHub
/// says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Patch {
    /// The viewer (`viewer`, their login) submitted a review, at `at`
    /// (seconds since the epoch): their pending review `pending`, if it
    /// was one (a pending review of another id is one started since).
    Reviewed { viewer: String, event: ReviewEvent, body: String, pending: Option<String>, at: i64 },
    /// Closed, reopened, made a draft or ready, merged.
    State(PrState),
    /// A new title.
    Title(String),
    /// A new description.
    Body(String),
}

fn review_state(event: ReviewEvent) -> ReviewState {
    match event {
        ReviewEvent::Approve => ReviewState::Approved,
        ReviewEvent::RequestChanges => ReviewState::ChangesRequested,
        ReviewEvent::Comment => ReviewState::Commented,
    }
}

impl Patch {
    /// The detail already says so.
    pub fn reflected(&self, d: &PullRequestDetail) -> bool {
        match self {
            Patch::Reviewed { viewer, event, pending, at, .. } => {
                let want = review_state(*event);
                let gone = pending.as_ref().is_none_or(|id| d.pending_review.as_ref().is_none_or(|p| p.id != *id));
                // The author is never one of the reviewers: their review is
                // in the Conversation only.
                let stands = if d.summary.author.login == *viewer {
                    d.timeline.iter().any(|i| matches!(i, TimelineItem::Review(r) if r.author.login == *viewer && r.submitted_at >= at - 60))
                } else {
                    d.reviewers.iter().find(|r| !r.team && r.who.login == *viewer).is_some_and(|r| !r.requested && (r.state == want || (want == ReviewState::Commented && r.state != ReviewState::Pending)))
                };
                stands && gone
            }
            Patch::State(s) => d.summary.state == *s,
            Patch::Title(t) => d.summary.title == *t,
            Patch::Body(b) => d.body == *b,
        }
    }

    /// Lay it over `d`.
    pub fn detail(&self, d: &mut PullRequestDetail) {
        match self {
            Patch::Reviewed { viewer, event, body, pending, at } => {
                let state = review_state(*event);
                let author = d.summary.author.login == *viewer;
                let who = if author { Some(&d.summary.author) } else { d.reviewers.iter().find(|r| !r.team && r.who.login == *viewer).map(|r| &r.who) };
                let who = who.cloned().unwrap_or_else(|| Person { login: viewer.clone(), name: None });
                match d.reviewers.iter_mut().find(|r| !r.team && r.who.login == *viewer) {
                    _ if author => {}
                    // A comment leaves an approval or a change request as it
                    // was, as GitHub does.
                    Some(r) if state == ReviewState::Commented && matches!(r.state, ReviewState::Approved | ReviewState::ChangesRequested) && !r.requested => {}
                    Some(r) => {
                        r.state = state;
                        r.requested = false;
                    }
                    None => d.reviewers.insert(0, Reviewer { who: who.clone(), team: false, state, requested: false, handle: viewer.clone() }),
                }
                // The pending review submitted is not pending any more, nor
                // its comments; one started since stays.
                let submitted = pending.as_ref().is_none_or(|id| d.pending_review.as_ref().is_none_or(|p| p.id == *id));
                if submitted {
                    d.pending_review = None;
                    for th in &mut d.threads {
                        for c in &mut th.comments {
                            c.pending = false;
                        }
                    }
                }
                let shown = d.timeline.iter().any(|i| matches!(i, TimelineItem::Review(r) if r.author.login == *viewer && r.state == state && r.submitted_at >= at - 60));
                if !shown {
                    d.timeline.push(TimelineItem::Review(Review {
                        id: String::new(),
                        author: who.clone(),
                        state,
                        body: body.clone(),
                        submitted_at: *at,
                        bot: false,
                        minimized: None,
                        meta: Default::default(),
                        url: String::new(),
                    }));
                }
                if author {
                    return;
                }
                reviewed_row(&mut d.summary, &who, state);
                if d.summary.state != PrState::Draft {
                    let any = |s: ReviewState| d.reviewers.iter().any(|r| r.state == s);
                    d.summary.review = if any(ReviewState::ChangesRequested) {
                        ReviewSummary::ChangesRequested
                    } else if d.reviewers.iter().any(|r| r.requested) || d.required_approvals.is_some_and(|n| d.reviewers.iter().filter(|r| r.state == ReviewState::Approved).count() < n as usize) {
                        ReviewSummary::Pending
                    } else if any(ReviewState::Approved) {
                        ReviewSummary::Approved
                    } else {
                        ReviewSummary::Pending
                    };
                }
            }
            Patch::State(s) => d.summary.state = *s,
            Patch::Title(t) => d.summary.title = t.clone(),
            Patch::Body(b) => d.body = b.clone(),
        }
    }

    /// Lay it over a list's row (or "Needs your attention"'s).
    pub fn row(&self, pr: &mut PullRequest) {
        match self {
            Patch::Reviewed { viewer, event, .. } => {
                let who = Person { login: viewer.clone(), name: None };
                reviewed_row(pr, &who, review_state(*event));
                if pr.state != PrState::Draft {
                    pr.review = if !pr.changes_requested_by.is_empty() {
                        ReviewSummary::ChangesRequested
                    } else if !pr.approved_by.is_empty() {
                        ReviewSummary::Approved
                    } else {
                        ReviewSummary::Pending
                    };
                }
            }
            Patch::State(s) => pr.state = *s,
            Patch::Title(t) => pr.title = t.clone(),
            Patch::Body(_) => {}
        }
    }

    /// Whether `pr`, patched, is still one of filter `f`'s rows; `None`
    /// when that is not known here (it stays as GitHub listed it).
    pub fn belongs(&self, f: PrFilter, pr: &PullRequest) -> Option<bool> {
        match (self, f) {
            (Patch::Reviewed { .. }, PrFilter::ReviewRequested) => Some(false),
            (Patch::State(s), PrFilter::Open | PrFilter::Mine | PrFilter::ReviewRequested) => (!s.is_open()).then_some(false),
            (Patch::State(s), PrFilter::Draft) => (*s != PrState::Draft).then_some(false),
            (Patch::State(s), PrFilter::Merged) => (*s != PrState::Merged && pr.state == PrState::Merged).then_some(false),
            _ => None,
        }
    }

    /// The counts after it, from the counts before and the row as it was
    /// (`was`, when a list has it).
    pub fn counts(&self, c: PrCounts, was: Option<&PullRequest>, listed_for_review: bool) -> PrCounts {
        let mut c = c;
        let dec = |n: &mut u32| *n = n.saturating_sub(1);
        match self {
            Patch::Reviewed { .. } => {
                if listed_for_review || was.is_some_and(|p| p.review_requested) {
                    dec(&mut c.review_requested);
                }
            }
            Patch::State(s) => {
                let Some(was) = was else {
                    return c;
                };
                let (from, to) = (was.state, *s);
                if from == to {
                    return c;
                }
                if from.is_open() && !to.is_open() {
                    dec(&mut c.open);
                    if was.viewer_is_author {
                        dec(&mut c.mine);
                    }
                    if listed_for_review {
                        dec(&mut c.review_requested);
                    }
                } else if !from.is_open() && to.is_open() {
                    c.open += 1;
                    if was.viewer_is_author {
                        c.mine += 1;
                    }
                }
                if from == PrState::Draft {
                    dec(&mut c.draft);
                }
                if to == PrState::Draft {
                    c.draft += 1;
                }
                if to == PrState::Merged {
                    c.merged += 1;
                }
            }
            Patch::Title(_) | Patch::Body(_) => {}
        }
        c
    }
}

/// `who` reviewed `pr` with `state`: no longer asked, and among those who
/// approved or asked for changes as it says.
fn reviewed_row(pr: &mut PullRequest, who: &Person, state: ReviewState) {
    pr.review_requested = false;
    match state {
        ReviewState::Approved => {
            pr.changes_requested_by.retain(|p| p.login != who.login);
            if !pr.approved_by.iter().any(|p| p.login == who.login) {
                pr.approved_by.push(who.clone());
            }
        }
        ReviewState::ChangesRequested => {
            pr.approved_by.retain(|p| p.login != who.login);
            if !pr.changes_requested_by.iter().any(|p| p.login == who.login) {
                pr.changes_requested_by.push(who.clone());
            }
        }
        _ => {}
    }
}
