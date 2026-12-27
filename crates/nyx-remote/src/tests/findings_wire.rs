//! How everything about the reviews is written. The names are those of
//! `Findings.kt` in the app on the phone.

use super::agent_wire::{both, requests};
use crate::wire::{self, FromMac};
use crate::{
    AgentTarget, DiffLine, Event, Finding, FindingCheck, FindingLines, FindingRepair, FindingSide, FindingStatus, Hunk, LineKind, Loaded, Request, Review,
    ReviewState, Severity, feature,
};

/// Only what the app has no default for.
fn plain() -> Finding {
    Finding {
        id: "f1".into(),
        reviewer: "codex".into(),
        severity: Severity::High,
        title: "It can fire twice".into(),
        text: "When the tab wakes up.".into(),
        path: "src/a.rs".into(),
        start: 29,
        end: 32,
        ..Finding::default()
    }
}

const PLAIN: &str = r#"{"id":"f1","reviewer":"codex","severity":"High","title":"It can fire twice","text":"When the tab wakes up.","path":"src/a.rs","start":29,"end":32"#;

#[test]
fn a_finding_is_written_as_the_phone_reads_it() {
    both(plain(), &format!("{PLAIN}}}"));
    let full = Finding {
        side: FindingSide::Old,
        status: FindingStatus::Resolved,
        assignee: Some("claude".into()),
        stale: true,
        repair: Some(FindingRepair { by: "claude".into(), at: 1_800_000_000, note: Some("Cleared first.".into()) }),
        check: Some(FindingCheck { passed: false, by: "codex".into(), note: None }),
        ..plain()
    };
    both(
        full,
        &format!(
            r#"{PLAIN},"side":"Old","status":"Resolved","assignee":"claude","stale":true,"repair":{{"by":"claude","at":1800000000,"note":"Cleared first."}},"check":{{"passed":false,"by":"codex"}}}}"#
        ),
    );
    both(vec![Severity::Critical, Severity::High, Severity::Medium, Severity::Low], r#"["Critical","High","Medium","Low"]"#);
    both(vec![FindingSide::Old, FindingSide::New], r#"["Old","New"]"#);
    let all = vec![FindingStatus::Open, FindingStatus::Acknowledged, FindingStatus::Assigned, FindingStatus::Dismissed, FindingStatus::Resolved];
    both(all, r#"["Open","Acknowledged","Assigned","Dismissed","Resolved"]"#);
}

#[test]
fn a_review_and_its_push_are_written_as_the_phone_reads_them() {
    let short = Review { id: "r1".into(), title: "Review of main".into(), subject: "main".into(), reviewers: vec!["codex".into()], at: 5, ..Review::default() };
    let text = r#"{"id":"r1","title":"Review of main","subject":"main","reviewers":["codex"],"at":5}"#;
    both(short.clone(), text);
    let full = Review { repo: Some("shop".into()), state: ReviewState::Running, files_read: Some(2), files: Some(5), findings: vec![plain()], ..short.clone() };
    both(
        full,
        &format!(
            r#"{{"id":"r1","title":"Review of main","subject":"main","repo":"shop","reviewers":["codex"],"state":"Running","at":5,"filesRead":2,"files":5,"findings":[{PLAIN}}}]}}"#
        ),
    );
    both(vec![ReviewState::Running, ReviewState::Finished, ReviewState::Stopped], r#"["Running","Finished","Stopped"]"#);

    // A new agent has no pane, and the app has to be told so.
    let agents = vec![
        AgentTarget { pane: Some(11), name: "claude".into(), note: "In shop".into() },
        AgentTarget { pane: None, name: "New agent".into(), note: "Opens a tab".into() },
    ];
    let targets = r#"[{"pane":11,"name":"claude","note":"In shop"},{"pane":null,"name":"New agent","note":"Opens a tab"}]"#;
    both(agents.clone(), targets);
    let reviews = Loaded::Ready { value: vec![short], stale: false, read_at: Some(9) };
    let push = format!(r#"{{"t":"findings","reviews":{{"type":"ready","value":[{text}],"readAt":9}},"agents":{targets}}}"#);
    both(FromMac::Findings { reviews: reviews.clone(), agents: agents.clone() }, &push);
    both(Event::Findings { reviews, agents }, &push);
}

#[test]
fn the_lines_of_a_finding_are_written_as_the_phone_reads_them() {
    let lines = vec![DiffLine { kind: LineKind::Added, old: None, new: Some(29), text: "wake()".into() }];
    let hunk = Hunk { old_start: 28, new_start: 29, section: None, lines };
    let text = r#"{"oldStart":28,"newStart":29,"lines":[{"kind":"Added","old":null,"new":29,"text":"wake()"}]}"#;
    both(FindingLines { hunk: hunk.clone(), stale: false }, &format!(r#"{{"hunk":{text}}}"#));
    both(FindingLines { hunk, stale: true }, &format!(r#"{{"hunk":{text},"stale":true}}"#));
}

#[test]
fn requests_about_reviews_are_written_as_the_document_says() {
    let (finding, findings) = (|| "f1".to_owned(), || vec!["f1".to_owned(), "f2".to_owned()]);
    requests(vec![
        (Request::FindingsReviews, r#"{"id":4,"t":"findings_reviews"}"#),
        (Request::FindingsRefresh, r#"{"id":4,"t":"findings_refresh"}"#),
        (Request::FindingsLines { finding: finding() }, r#"{"id":4,"t":"findings_lines","finding":"f1"}"#),
        (Request::FindingsLinesNow { finding: finding() }, r#"{"id":4,"t":"findings_lines_now","finding":"f1"}"#),
        (Request::FindingsRepairDiff { finding: finding() }, r#"{"id":4,"t":"findings_repair_diff","finding":"f1"}"#),
        (Request::FindingsAcknowledge { finding: finding() }, r#"{"id":4,"t":"findings_acknowledge","finding":"f1"}"#),
        (Request::FindingsDismiss { finding: finding() }, r#"{"id":4,"t":"findings_dismiss","finding":"f1"}"#),
        (Request::FindingsReopen { finding: finding() }, r#"{"id":4,"t":"findings_reopen","finding":"f1"}"#),
        (Request::FindingsAgents, r#"{"id":4,"t":"findings_agents"}"#),
        (Request::FindingsRepairText { findings: findings() }, r#"{"id":4,"t":"findings_repair_text","findings":["f1","f2"]}"#),
        (
            Request::FindingsAskRepair { findings: findings(), pane: Some(11), note: Some("Gently".into()) },
            r#"{"id":4,"t":"findings_ask_repair","findings":["f1","f2"],"pane":11,"note":"Gently"}"#,
        ),
        (Request::FindingsAskReview { pane: None, note: None }, r#"{"id":4,"t":"findings_ask_review","pane":null,"note":null}"#),
        (Request::FindingsReviewAgain { finding: finding() }, r#"{"id":4,"t":"findings_review_again","finding":"f1"}"#),
        (Request::FindingsContinueReview { review: "r1".into() }, r#"{"id":4,"t":"findings_continue_review","review":"r1"}"#),
        (Request::FindingsWatch, r#"{"id":4,"t":"findings_watch"}"#),
        (Request::FindingsUnwatch, r#"{"id":4,"t":"findings_unwatch"}"#),
    ]);
    let short = wire::read_call(br#"{"t":"findings_ask_review","id":4}"#).unwrap().1;
    assert_eq!(short, Ok(Request::FindingsAskReview { pane: None, note: None }));
    assert_eq!(feature::FINDINGS, "findings");
}
