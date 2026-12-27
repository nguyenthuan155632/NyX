//! A review and its findings as a phone gets them.

use std::path::Path;
use std::sync::Arc;

use nyx_remote::{Finding, FindingCheck, FindingRepair, FindingSide, FindingStatus, ReviewState, Severity};
use nyx_review::source::Checked;
use nyx_review::{By, Item, Resolution, Review, Side, State, Status};

use super::{Known, name, primary};
use crate::remote::repos;

pub fn review(review: &Arc<Review>, checked: Option<&Checked>, known: &Known, repos: &[String]) -> nyx_remote::Review {
    let state = match review.state {
        State::Finished => ReviewState::Finished,
        State::Open if known.left.contains(&review.id) => ReviewState::Stopped,
        State::Open => ReviewState::Running,
    };
    let places = |at: usize| checked.and_then(|checked| checked.places.get(at)).map(Vec::as_slice);
    nyx_remote::Review {
        id: review.id.to_string(),
        title: review.title.clone(),
        subject: review.comparison.label(&review.snapshot),
        repo: Some(repos::id(Path::new(&review.root))).filter(|id| repos.contains(id)),
        reviewers: review.reviewers.iter().map(|reviewer| reviewer.name().into()).collect(),
        state,
        at: known.times.at(&review.id),
        // A review does not say what was read for it.
        files_read: None,
        files: None,
        findings: review.items.iter().enumerate().map(|(at, item)| finding(review, item, places(at), known)).collect(),
    }
}

fn finding(review: &Review, item: &Item, places: Option<&[Resolution]>, known: &Known) -> Finding {
    let at = primary(item);
    let (start, end) = at.map_or((0, 0), |(_, location)| location.range());
    let standing = &item.standing;
    Finding {
        id: name(&review.id, &item.id()),
        reviewer: review.name(By::Reviewer(item.by)).into(),
        severity: match item.finding.severity {
            nyx_review::Severity::Critical => Severity::Critical,
            nyx_review::Severity::High => Severity::High,
            nyx_review::Severity::Medium => Severity::Medium,
            nyx_review::Severity::Low => Severity::Low,
        },
        title: item.finding.title.clone(),
        text: text(&item.finding),
        path: at.map(|(_, location)| location.path().into()).unwrap_or_default(),
        start,
        end,
        side: if at.and_then(|(_, location)| location.side()) == Some(Side::Old) { FindingSide::Old } else { FindingSide::New },
        status: match standing.status {
            Status::Open => FindingStatus::Open,
            Status::Acknowledged => FindingStatus::Acknowledged,
            Status::Assigned => FindingStatus::Assigned,
            Status::Dismissed => FindingStatus::Dismissed,
            Status::Resolved => FindingStatus::Resolved,
        },
        assignee: standing.to.clone(),
        stale: at.is_some_and(|(at, _)| places.and_then(|places| places.get(at)) == Some(&Resolution::Stale)),
        repair: (standing.status == Status::Resolved).then(|| FindingRepair {
            by: standing.by.map(|by| review.name(by).into()).unwrap_or_default(),
            at: known.times.resolved(&review.id, &item.id()),
            note: standing.note.clone(),
        }),
        check: item.verification.as_ref().map(|check| FindingCheck { passed: check.passed, by: review.name(check.by).into(), note: check.note.clone() }),
    }
}

/// All that the reviewer wrote but for the title, as one text.
fn text(finding: &nyx_review::Finding) -> String {
    let mut parts = vec![finding.impact.trim().to_string(), finding.evidence.trim().to_string()];
    let steps = finding.reproduce.iter().enumerate().map(|(n, step)| format!("{}. {step}", n + 1)).collect::<Vec<_>>();
    parts.push(steps.join("\n"));
    let with = |label: &str, text: Option<&str>| text.map(str::trim).filter(|text| !text.is_empty()).map(|text| format!("{label}: {text}"));
    let result = [with("Expected", finding.expected.as_deref()), with("Actual", finding.actual.as_deref())];
    parts.push(result.into_iter().flatten().collect::<Vec<_>>().join("\n"));
    parts.extend(with("Suggestion", finding.suggestion.as_deref()));
    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
}
