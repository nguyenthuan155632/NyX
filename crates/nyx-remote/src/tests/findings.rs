//! A phone that has the reviews of the Mac.

use super::bench::Works;
use super::mac::{LONG, Mac, refused, until};
use super::raw::Raw;
use super::shell::MOMENT;
use crate::limits::{MAX_DIFF_LINES, MAX_FINDINGS, MAX_ID, MAX_OUTPUT, MAX_REPLY, MAX_REVIEWS, MAX_SAID, MAX_TARGETS};
use crate::wire::FromMac;
use crate::{
    AgentTarget, DiffLine, Event, FileDiff, Finding, FindingLines, Hunk, LineKind, Loaded, Request, Review, Session, feature,
};

type Told = (Result<Vec<Review>, String>, Vec<AgentTarget>);

fn told(session: &Session) -> Told {
    match session.next_event(LONG) {
        Some(Event::Findings { reviews: Loaded::Ready { value, stale: false, read_at: Some(_) }, agents }) => (Ok(value), agents),
        Some(Event::Findings { reviews: Loaded::Failed { message }, agents }) => (Err(message), agents),
        other => panic!("no reviews but {other:?}"),
    }
}

fn review(id: &str, findings: usize) -> Review {
    let findings = (0..findings).map(|i| Finding { id: format!("{id}-{i}"), text: "x".into(), ..Finding::default() }).collect();
    Review { id: id.into(), findings, ..Review::default() }
}

fn target(pane: Option<u64>) -> AgentTarget {
    AgentTarget { pane, name: "claude".into(), note: "In shop".into() }
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

#[test]
fn what_a_phone_asks_of_the_reviews_reaches_the_app() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::FINDINGS));
    *mac.bench.reviews.lock().unwrap() = Ok(vec![review("r1", 2)]);
    *mac.bench.agents.lock().unwrap() = Ok(vec![target(Some(7)), target(None)]);
    *mac.bench.lines.lock().unwrap() = FindingLines { hunk: Hunk::default(), stale: true };
    *mac.bench.diff.lock().unwrap() = FileDiff { path: "a.rs".into(), ..FileDiff::default() };
    *mac.bench.message.lock().unwrap() = "# Repair".into();
    assert_eq!(session.findings_reviews(LONG).unwrap(), [review("r1", 2)]);
    assert_eq!(session.findings_agents(LONG).unwrap(), [target(Some(7)), target(None)]);
    assert!(session.findings_lines("f1", LONG).unwrap().stale);
    session.findings_lines_now("f1", LONG).unwrap();
    assert_eq!(session.findings_repair_diff("f1", LONG).unwrap().path, "a.rs");
    assert_eq!(session.findings_repair_text(&ids(&["f1", "f2"]), LONG).unwrap(), "# Repair");
    let all = |session: &Session| {
        [
            session.findings_acknowledge("f1", LONG),
            session.findings_dismiss("f1", LONG),
            session.findings_reopen("f1", LONG),
            session.findings_ask_repair(&ids(&["f1"]), Some(7), Some("Gently"), LONG),
            session.findings_ask_repair(&ids(&["f1"]), None, None, LONG),
            session.findings_ask_review(Some(7), Some("All of it"), LONG),
            session.findings_ask_review(None, None, LONG),
            session.findings_review_again("f1", LONG),
            session.findings_continue_review("r1", LONG),
            session.findings_refresh(LONG),
        ]
    };
    assert!(all(&session).iter().all(Result::is_ok));
    let expected = [
        "lines of f1 false",
        "lines of f1 true",
        "repair of f1",
        "text for [\"f1\", \"f2\"]",
        "Acknowledge f1",
        "Dismiss f1",
        "Reopen f1",
        "repair [\"f1\"] by Some(7) Some(\"Gently\")",
        "repair [\"f1\"] by None None",
        "review by Some(7) Some(\"All of it\")",
        "review by None None",
        "again f1",
        "go on with r1",
        "refresh",
    ];
    assert_eq!(*mac.host.done.lock().unwrap(), expected);

    *mac.host.refusal.lock().unwrap() = Some("that agent is gone".into());
    assert!(all(&session).into_iter().all(|outcome| refused(outcome) == "that agent is gone"));
    assert_eq!(refused(session.findings_lines("f1", LONG)), "that agent is gone");
    assert_eq!(refused(session.findings_lines_now("f1", LONG)), "that agent is gone");
    assert_eq!(refused(session.findings_repair_diff("f1", LONG)), "that agent is gone");
    assert_eq!(refused(session.findings_repair_text(&ids(&["f1"]), LONG)), "that agent is gone");
    *mac.bench.agents.lock().unwrap() = Err("busy".into());
    assert_eq!(refused(session.findings_agents(LONG)), "busy");
}

#[test]
fn reviews_that_are_watched_come_now_and_when_they_change() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    let becomes = |reviews: Result<Vec<Review>, String>| {
        *mac.bench.reviews.lock().unwrap() = reviews;
        mac.server.findings_changed();
    };
    becomes(Ok(vec![review("r1", 1)]));
    assert_eq!((session.next_event(MOMENT), mac.bench.looked()), (None, 0), "nobody watches, so nobody asks");
    session.findings_watch(LONG).unwrap();
    assert_eq!(told(&session), (Ok(vec![review("r1", 1)]), vec![]));
    becomes(Ok(vec![review("r2", 1), review("r1", 1)]));
    assert_eq!(told(&session).0, Ok(vec![review("r2", 1), review("r1", 1)]));
    // Who can be asked is a part of it.
    *mac.bench.agents.lock().unwrap() = Ok(vec![target(None)]);
    mac.server.findings_changed();
    assert_eq!(told(&session).1, [target(None)]);

    let looked = mac.bench.looked();
    mac.clock.forward(60);
    mac.server.findings_changed();
    until("they are looked at", || mac.bench.looked() > looked);
    // What changes in git is no news here.
    mac.server.git_changed("r1");
    assert_eq!(session.next_event(MOMENT), None);
    session.findings_watch(LONG).unwrap();
    told(&session).0.unwrap();
    becomes(Err("the file is broken".into()));
    assert_eq!(told(&session), (Err("the file is broken".into()), vec![]));
    *mac.bench.reviews.lock().unwrap() = Ok(vec![]);
    session.findings_refresh(LONG).unwrap();
    assert_eq!(told(&session), (Ok(vec![]), vec![target(None)]));

    session.findings_unwatch(LONG).unwrap();
    becomes(Ok(vec![review("r3", 1)]));
    assert_eq!(session.next_event(MOMENT), None);
    becomes(Err("no".into()));
    assert_eq!(refused(session.findings_watch(LONG)), "no");
}

/// One that takes nothing from the network for a while, and one beside it.
#[test]
fn a_phone_that_falls_behind_skips_what_is_old() {
    let mac = Works::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    assert!(stuck.ask(r#"{"t":"findings_watch","id":2}"#).ok);
    let session = mac.session(&mac.pair("Phone"));
    session.findings_watch(LONG).unwrap();
    told(&session).0.unwrap();
    let long = |i: usize| {
        let mut review = review(&i.to_string(), 20);
        review.findings.iter_mut().for_each(|finding| finding.text = "x".repeat(MAX_SAID));
        vec![review]
    };
    const CHANGES: usize = 14;
    for i in 1..=CHANGES {
        *mac.bench.reviews.lock().unwrap() = Ok(long(i));
        mac.server.findings_changed();
        assert_eq!(told(&session).0, Ok(long(i)));
    }
    let mut taken = 0;
    loop {
        taken += 1;
        let FromMac::Findings { reviews: Loaded::Ready { value, .. }, .. } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
        if value == long(CHANGES) {
            break;
        }
    }
    assert!(taken < CHANGES, "{taken} pushes");
}

#[test]
fn what_is_too_much_from_a_phone_never_reaches_the_reviews() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    let (long, note) = ("x".repeat(MAX_ID + 1), "x".repeat(MAX_REPLY + 1));
    let refusals = [
        refused(session.findings_lines(&long, LONG)),
        refused(session.findings_lines_now(&long, LONG)),
        refused(session.findings_repair_diff(&long, LONG)),
        refused(session.findings_acknowledge(&long, LONG)),
        refused(session.findings_review_again(&long, LONG)),
        refused(session.findings_continue_review(&long, LONG)),
        refused(session.findings_repair_text(std::slice::from_ref(&long), LONG)),
        refused(session.findings_ask_repair(&ids(&["f1"]), None, Some(&note), LONG)),
        refused(session.findings_ask_review(None, Some(&note), LONG)),
    ];
    assert!(refusals.iter().all(|why| why.contains("too long")), "{refusals:?}");
    assert!(refused(session.findings_repair_text(&[], LONG)).contains("from 1 to"));
    assert!(refused(session.findings_ask_repair(&vec!["f".into(); MAX_FINDINGS + 1], None, None, LONG)).contains("from 1 to"));
    assert_eq!(mac.host.done.lock().unwrap().len(), 0);
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn what_is_too_much_for_a_phone_is_cut() {
    let mac = Works::new();
    let session = mac.session(&mac.pair("Phone"));
    let sent = |reviews| {
        *mac.bench.reviews.lock().unwrap() = Ok(reviews);
        session.findings_reviews(LONG).unwrap()
    };
    let small = |count: usize| (0..count).map(|i| review(&i.to_string(), 1)).collect::<Vec<_>>();
    assert_eq!(sent(small(MAX_REVIEWS + 1)), small(MAX_REVIEWS));
    // One that is too long leaves the next as it is.
    let two = sent(vec![review("a", MAX_FINDINGS + 1), review("b", 1)]);
    assert_eq!(two, [review("a", MAX_FINDINGS), review("b", 1)]);
    assert_eq!(sent(vec![review(&"x".repeat(MAX_ID + 1), 1), review("b", 1)]), [review("b", 1)]);
    // Together too long: the newest, as far as they go.
    let mut long = review("a", 60);
    long.findings.iter_mut().for_each(|finding| finding.text = "\u{1b}".repeat(MAX_SAID + 1));
    let left = sent(vec![review("n", 1), long, review("b", 1)]);
    assert!(left.len() == 2 && left[0] == review("n", 1) && (5..20).contains(&left[1].findings.len()), "{}", left[1].findings.len());
    assert!(left[1].findings[0].text.ends_with('…'));

    *mac.bench.agents.lock().unwrap() = Ok(vec![target(None); MAX_TARGETS + 1]);
    assert_eq!(session.findings_agents(LONG).unwrap().len(), MAX_TARGETS);
    let line = DiffLine { kind: LineKind::Context, old: Some(1), new: Some(1), text: "x".into() };
    *mac.bench.lines.lock().unwrap() = FindingLines { hunk: Hunk { lines: vec![line; MAX_DIFF_LINES + 1], ..Hunk::default() }, stale: false };
    assert_eq!(session.findings_lines("f1", LONG).unwrap().hunk.lines.len(), MAX_DIFF_LINES);
    *mac.bench.message.lock().unwrap() = "x".repeat(MAX_OUTPUT + 1);
    assert_eq!(session.findings_repair_text(&ids(&["f1"]), LONG).unwrap().len(), MAX_OUTPUT);
}

#[test]
fn an_app_without_reviews_says_that_it_has_none() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().features.is_empty());
    let one = ids(&["f1"]);
    let refusals = [
        refused(session.findings_reviews(LONG)),
        refused(session.findings_refresh(LONG)),
        refused(session.findings_lines("f1", LONG)),
        refused(session.findings_lines_now("f1", LONG)),
        refused(session.findings_repair_diff("f1", LONG)),
        refused(session.findings_acknowledge("f1", LONG)),
        refused(session.findings_dismiss("f1", LONG)),
        refused(session.findings_reopen("f1", LONG)),
        refused(session.findings_agents(LONG)),
        refused(session.findings_repair_text(&one, LONG)),
        refused(session.findings_ask_repair(&one, None, None, LONG)),
        refused(session.findings_ask_review(None, None, LONG)),
        refused(session.findings_review_again("f1", LONG)),
        refused(session.findings_continue_review("r1", LONG)),
        refused(session.findings_watch(LONG)),
    ];
    assert!(refusals.iter().all(|why| why == "this NyX does not show reviews"), "{refusals:?}");
    mac.server.findings_changed();
    assert_eq!(session.next_event(MOMENT), None);
}
