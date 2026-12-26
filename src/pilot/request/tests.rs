//! A request to repair findings in a draft, with nothing that runs: what
//! `send` is given stands for the bytes.

use std::time::{Duration, Instant};

use nyx_vt::{Config, Point, Terminal};

use super::*;
use crate::pilot::destination::Job;
use crate::pilot::{Agent, AgentKind, Dest, Edit, Next, Refused};

const REQUEST: &str = "# Repair 1 finding\n\nMake the smallest change.\n\n## 1. A second click submits twice\n\n> Two orders\n";
const LATER: Duration = Duration::from_secs(1);

fn dest(pane: u64) -> Dest {
    Dest { agent: Agent { pane, job: Job::stand_in(AgentKind::Claude, pane as i32) }, label: format!("Claude · {pane}") }
}

fn request() -> Request {
    Request::new("A second click submits twice", REQUEST)
}

/// "why?" about two lines of a terminal, for the agent in pane 1.
fn draft() -> (Pilot, Instant) {
    let mut term = Terminal::new(60, 8, Config::default());
    term.advance(b"first error\r\nsecond error\r\n");
    let (mut pilot, now) = (Pilot::new(), Instant::now());
    pilot.edit(Edit::Insert("why?".into()));
    for line in 0..2 {
        pilot.pick(7, &mut term, Point::new(line, 0));
    }
    pilot.agents_are(vec![dest(1)], now);
    (pilot, now)
}

fn labels(pilot: &Pilot) -> Vec<(Slot, String)> {
    pilot.targets().map(|(slot, target)| (slot, target.label.clone())).collect()
}

#[test]
fn a_request_goes_beside_what_is_typed_and_pinned() {
    let (mut pilot, now) = draft();
    let (before, pinned) = (pilot.payload(), labels(&pilot));
    assert!(pilot.ask_for(request()));
    assert_eq!((pilot.draft().text.as_str(), labels(&pilot)), ("why?", pinned));
    let text = pilot.payload().text().to_string();
    let rest = before.text().strip_prefix("why?\n\n").unwrap();
    assert_eq!(text, format!("why?\n\n{}\n\n{rest}", REQUEST.trim_end()));
    // It goes as it was shown, and only when the person says so again.
    let mut sent = Vec::new();
    let mut enter = |pilot: &mut Pilot, at| {
        pilot.next(at, true, |to, text| {
            sent.push((to.agent.pane, text.text().to_string()));
            Ok::<_, Refused>(())
        })
    };
    assert_eq!(enter(&mut pilot, now), Next::Review);
    let shown = pilot.reviewed().unwrap().text().text().to_string();
    assert!(shown.starts_with(&format!("why?\n\n{}\n\nTarget A", REQUEST.trim_end())), "{shown}");
    assert_eq!(enter(&mut pilot, now + LATER), Next::Given);
    assert_eq!(sent, [(1, shown)]);
    // With an agent, it is what that was asked, and no other comes in.
    assert!(!pilot.ask_for(Request::new("another", "another")));
    pilot.drop_request();
    assert_eq!(pilot.request().map(Request::label), Some("A second click submits twice"));
}

#[test]
fn a_request_alone_is_enough_to_send_and_can_be_taken_out() {
    let mut pilot = Pilot::new();
    pilot.agents_are(vec![dest(1)], Instant::now());
    let next = |pilot: &mut Pilot| pilot.next(Instant::now(), true, |_, _| Err::<(), _>(Refused::Closed));
    assert_eq!(next(&mut pilot), Next::Nothing);
    pilot.ask_for(request());
    assert_eq!(next(&mut pilot), Next::Review);
    // Another one is not what was shown.
    pilot.ask_for(Request::new("Two", "# Repair 2 findings"));
    assert!(pilot.reviewed().is_none());
    assert_eq!(pilot.payload().text(), "# Repair 2 findings");
    pilot.drop_request();
    assert!(pilot.payload().is_empty() && pilot.request().is_none());
}

#[test]
fn what_the_person_makes_of_a_request_is_what_goes() {
    let (mut pilot, _) = draft();
    pilot.ask_for(request());
    pilot.change(Part::Request);
    assert_eq!(pilot.changing().map(|(part, field)| (part, field.text.as_str())), Some((Part::Request, REQUEST)));
    pilot.put_caret(0);
    pilot.insert_text("Keep the button.\n\u{1b}[201~\r");
    assert!(pilot.request().unwrap().changed());
    assert!(pilot.payload().text().starts_with("why?\n\nKeep the button.\n"), "{}", pilot.payload().text());
    // Asked for once more, the same findings are as the person has them.
    assert!(pilot.ask_for(request()) && pilot.changing().is_none());
    assert!(pilot.payload().text().contains("Keep the button."));
    // And as they were made, when that is wanted.
    pilot.change(Part::Request);
    pilot.restore();
    assert_eq!(pilot.changing().unwrap().1.text, REQUEST);
    assert!(!pilot.request().unwrap().changed() && !pilot.payload().text().contains("Keep"));
    assert_eq!(labels(&pilot).len(), 2);
}

#[test]
fn a_request_has_a_bound_and_nothing_that_is_not_text() {
    let long = Request::new("a\nb \u{1b}[31mc", &format!("{}\u{1b}[201~\r", "x".repeat(MAX_REQUEST + 10)));
    assert_eq!(long.label(), "a b c");
    let shared = long.shared();
    assert!(shared.ends_with("x\n[cut here: 10 more characters are not shared]"), "{}", &shared[shared.len() - 80..]);
    assert!(!shared.contains('\u{1b}') && !shared.contains('\r'));
    // A log has only how long it is.
    assert_eq!(format!("{:?}", request()), format!("Request({} bytes)", REQUEST.len()));
}
