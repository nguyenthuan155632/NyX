//! The reviews on the Mac and what they found, as a phone shows them.
//!
//! The names of the fields are the protocol, those of `Findings.kt` in the app.

use serde::{Deserialize, Serialize};

use crate::agent::is_false;
use crate::clip;
use crate::git::Hunk;
use crate::limits::{MAX_DIFF_BYTES, MAX_DIFF_LINES, MAX_FINDINGS, MAX_ID, MAX_LINE, MAX_LIST_BYTES, MAX_PATH, MAX_REVIEWS, MAX_SAID, MAX_TARGETS};

/// One review, by one agent or several.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub id: String,
    /// Such as "Review of fix/login".
    pub title: String,
    /// What is reviewed, such as a branch.
    pub subject: String,
    /// The id of its [`Repo`](crate::Repo), when that is open in a tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub reviewers: Vec<String>,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub state: ReviewState,
    /// When the last thing came in, in seconds since 1970.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_read: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewState {
    Running,
    #[default]
    Finished,
    /// It ended before it had read everything.
    Stopped,
}

/// What a reviewer found in the lines from `start` to `end` of one side of a
/// diff.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// No other finding has it, of whichever review.
    pub id: String,
    pub reviewer: String,
    pub severity: Severity,
    pub title: String,
    pub text: String,
    pub path: String,
    pub start: u32,
    pub end: u32,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub side: FindingSide,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub status: FindingStatus,
    /// Who has it, when it is assigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    /// The lines are not what was reviewed any more.
    #[serde(default, skip_serializing_if = "is_false")]
    pub stale: bool,
    /// What was said as it was resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair: Option<FindingRepair>,
    /// What came of looking again after a repair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<FindingCheck>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Critical,
    High,
    #[default]
    Medium,
    Low,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingSide {
    Old,
    #[default]
    New,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingStatus {
    #[default]
    Open,
    Acknowledged,
    Assigned,
    Dismissed,
    /// Somebody says so who changed the code.
    Resolved,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingRepair {
    pub by: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingCheck {
    pub passed: bool,
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The lines of a finding and a few around them. `stale` means that they are
/// shown as they were reviewed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingLines {
    pub hunk: Hunk,
    #[serde(default, skip_serializing_if = "is_false")]
    pub stale: bool,
}

/// Who can take a request: a pane that runs an agent, or a new agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTarget {
    /// `None` for a new agent.
    pub pane: Option<u64>,
    pub name: String,
    /// Such as "In shop, knows this change".
    pub note: String,
}

fn is_usual<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Finding {
    fn tidy(&mut self) {
        clip::text(&mut self.reviewer, MAX_LINE);
        clip::text(&mut self.title, MAX_LINE);
        clip::text(&mut self.text, MAX_SAID);
        clip::text(&mut self.path, MAX_PATH);
        clip::maybe(&mut self.assignee, MAX_LINE);
        if let Some(repair) = &mut self.repair {
            clip::text(&mut repair.by, MAX_LINE);
            clip::maybe(&mut repair.note, MAX_SAID);
        }
        if let Some(check) = &mut self.check {
            clip::text(&mut check.by, MAX_LINE);
            clip::maybe(&mut check.note, MAX_SAID);
        }
    }
}

/// As they are sent: the first ones, so the newest, and of the last of these
/// the first findings. What has an id that is too long is left out.
pub(crate) fn tidy_reviews(reviews: Vec<Review>) -> Vec<Review> {
    let mut bytes = MAX_LIST_BYTES;
    let mut fit = Vec::new();
    for mut review in reviews.into_iter().filter(|review| review.id.len() <= MAX_ID).take(MAX_REVIEWS) {
        clip::text(&mut review.title, MAX_LINE);
        clip::text(&mut review.subject, MAX_LINE);
        review.repo = review.repo.filter(|repo| repo.len() <= MAX_PATH);
        review.reviewers.truncate(MAX_TARGETS);
        review.reviewers.iter_mut().for_each(|reviewer| _ = clip::text(reviewer, MAX_ID));
        let mut findings = std::mem::take(&mut review.findings);
        // With a comma, and the name of the list that is left out now.
        let around = clip::size(&review) + r#","findings":[]"#.len() + 1;
        if around > bytes {
            break;
        }
        findings.retain(|finding| finding.id.len() <= MAX_ID);
        findings.iter_mut().for_each(Finding::tidy);
        // More than there may be is no reason to leave out the next review.
        findings.truncate(MAX_FINDINGS);
        let full = clip::first(&mut findings, MAX_FINDINGS, bytes - around);
        bytes = bytes.saturating_sub(around + clip::size(&findings));
        review.findings = findings;
        fit.push(review);
        if full {
            break;
        }
    }
    fit
}

pub(crate) fn tidy_targets(mut targets: Vec<AgentTarget>) -> Vec<AgentTarget> {
    targets.truncate(MAX_TARGETS);
    for target in &mut targets {
        clip::text(&mut target.name, MAX_LINE);
        clip::text(&mut target.note, MAX_LINE);
    }
    targets
}

impl FindingLines {
    pub(crate) fn tidy(mut self) -> Self {
        self.hunk.cut(MAX_DIFF_LINES, MAX_DIFF_BYTES);
        self
    }
}
