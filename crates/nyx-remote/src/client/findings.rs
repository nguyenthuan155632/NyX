//! What a phone does with the reviews, each a request and its reply.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::findings::{AgentTarget, FindingLines, Review};
use crate::git::FileDiff;
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`]. `finding` is the id of one. A
/// `pane` is one of [`findings_agents`](Self::findings_agents), and `None` a new
/// agent.
impl Session {
    /// The reviews there are, the newest first.
    pub fn findings_reviews(&self, timeout: Duration) -> Result<Vec<Review>, RequestError> {
        self.ask(Request::FindingsReviews, timeout)
    }

    /// Have the Mac read them again, and wait until it has. Who watches is sent
    /// what is different, and nothing when it is the same.
    pub fn findings_refresh(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsRefresh, timeout)
    }

    /// The lines that a finding is about; as they were reviewed when it is
    /// stale.
    pub fn findings_lines(&self, finding: &str, timeout: Duration) -> Result<FindingLines, RequestError> {
        self.ask(Request::FindingsLines { finding: finding.into() }, timeout)
    }

    /// What is in the place of a stale finding now.
    pub fn findings_lines_now(&self, finding: &str, timeout: Duration) -> Result<FindingLines, RequestError> {
        self.ask(Request::FindingsLinesNow { finding: finding.into() }, timeout)
    }

    /// What a repair changed.
    pub fn findings_repair_diff(&self, finding: &str, timeout: Duration) -> Result<FileDiff, RequestError> {
        self.ask(Request::FindingsRepairDiff { finding: finding.into() }, timeout)
    }

    pub fn findings_acknowledge(&self, finding: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsAcknowledge { finding: finding.into() }, timeout)
    }

    pub fn findings_dismiss(&self, finding: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsDismiss { finding: finding.into() }, timeout)
    }

    pub fn findings_reopen(&self, finding: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsReopen { finding: finding.into() }, timeout)
    }

    /// Who can take a request, the best choice first. They are in every
    /// [`Event::Findings`](crate::Event::Findings) too.
    pub fn findings_agents(&self, timeout: Duration) -> Result<Vec<AgentTarget>, RequestError> {
        self.ask(Request::FindingsAgents, timeout)
    }

    /// The request to repair `findings`, as an agent would get it.
    pub fn findings_repair_text(&self, findings: &[String], timeout: Duration) -> Result<String, RequestError> {
        self.ask(Request::FindingsRepairText { findings: findings.into() }, timeout)
    }

    /// Send that request, with a `note` of the person.
    pub fn findings_ask_repair(&self, findings: &[String], pane: Option<u64>, note: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsAskRepair { findings: findings.into(), pane, note: note.map(Into::into) }, timeout)
    }

    /// Ask for a review of the changes.
    pub fn findings_ask_review(&self, pane: Option<u64>, note: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsAskReview { pane, note: note.map(Into::into) }, timeout)
    }

    /// Have the reviewer look at the lines of a stale finding again.
    pub fn findings_review_again(&self, finding: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsReviewAgain { finding: finding.into() }, timeout)
    }

    /// Go on with the review with this id, which stopped early.
    pub fn findings_continue_review(&self, review: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsContinueReview { review: review.into() }, timeout)
    }

    /// Hear of the reviews now and whenever they change, with an
    /// [`Event::Findings`](crate::Event::Findings). After an error they are not
    /// watched.
    pub fn findings_watch(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsWatch, timeout)
    }

    /// Hear no more of them, from now on and whatever comes of this.
    pub fn findings_unwatch(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::FindingsUnwatch, timeout)
    }
}
