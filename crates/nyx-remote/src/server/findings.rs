//! What a phone does with the reviews, checked before the host is asked.

use serde_json::Value;

use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::{self, check};
use crate::findings::{tidy_reviews, tidy_targets};
use crate::limits::{MAX_FINDINGS, MAX_ID, MAX_OUTPUT, MAX_REPLY};
use crate::topic::Topic;

/// What the person says of a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingMark {
    /// It is so, and stays.
    Acknowledge,
    /// It is not so, or does not matter.
    Dismiss,
    /// It is open again.
    Reopen,
}

pub(crate) const NO_FINDINGS: &str = "this NyX does not show reviews";

pub(crate) fn reviews(shared: &Shared) -> Outcome {
    shared.host.findings_reviews().map(tidy_reviews).and_then(value)
}

/// As for a repository: who watches is sent what is different.
pub(crate) fn refresh(shared: &Shared) -> Outcome {
    shared.host.findings_refresh()?;
    shared.findings.changed(&Topic::Findings);
    Ok(Value::Null)
}

fn known(id: &str) -> Result<(), String> {
    check("id", id, MAX_ID)
}

pub(crate) fn lines(shared: &Shared, finding: &str, now: bool) -> Outcome {
    known(finding)?;
    value(shared.host.finding_lines(finding, now)?.tidy())
}

pub(crate) fn repair_diff(shared: &Shared, finding: &str) -> Outcome {
    known(finding)?;
    value(shared.host.finding_repair_diff(finding)?.tidy())
}

pub(crate) fn mark(shared: &Shared, finding: &str, mark: FindingMark) -> Outcome {
    known(finding)?;
    shared.host.finding_mark(finding, mark).map(Value::from)
}

pub(crate) fn agents(shared: &Shared) -> Outcome {
    shared.host.findings_agents().map(tidy_targets).and_then(value)
}

fn all_known(findings: &[String]) -> Result<(), String> {
    if findings.is_empty() || findings.len() > MAX_FINDINGS {
        return Err(format!("from 1 to {MAX_FINDINGS} findings can be named at once, not {}", findings.len()));
    }
    findings.iter().try_for_each(|finding| known(finding))
}

fn short(note: Option<&str>) -> Result<(), String> {
    check("note", note.unwrap_or_default(), MAX_REPLY)
}

pub(crate) fn repair_text(shared: &Shared, findings: &[String]) -> Outcome {
    all_known(findings)?;
    let mut text = shared.host.findings_repair_text(findings)?;
    clip::text(&mut text, MAX_OUTPUT);
    value(text)
}

pub(crate) fn ask_repair(shared: &Shared, findings: &[String], pane: Option<u64>, note: Option<&str>) -> Outcome {
    all_known(findings)?;
    short(note)?;
    shared.host.findings_ask_repair(findings, pane, note).map(Value::from)
}

pub(crate) fn ask_review(shared: &Shared, pane: Option<u64>, note: Option<&str>) -> Outcome {
    short(note)?;
    shared.host.findings_ask_review(pane, note).map(Value::from)
}

pub(crate) fn review_again(shared: &Shared, finding: &str) -> Outcome {
    known(finding)?;
    shared.host.finding_review_again(finding).map(Value::from)
}

pub(crate) fn continue_review(shared: &Shared, review: &str) -> Outcome {
    known(review)?;
    shared.host.findings_continue_review(review).map(Value::from)
}
