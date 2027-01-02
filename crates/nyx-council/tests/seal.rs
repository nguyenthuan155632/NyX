//! A random word is put where only one may read it: in a sealed proposal, in a
//! whisper, and in the result of a blind round. Then everybody else asks for
//! everything in every way the parser knows, and the word must be in no answer,
//! no notice and no refusal. The verbs come from the parser, so that a new one
//! is tried as well.

mod common;

use common::*;
use nyx_council::*;
use serde_json::{Value, json};

fn word(seed: u64) -> String {
    format!("zq{:x}", Dice::new(seed).next())
}

/// Every verb, with each thing there could be in every field it may have.
fn bodies() -> Vec<Value> {
    let mut ids: Vec<String> = ["plan", "objective", "checks", "a", "b", "a.1", "b.1", "a.2", "m1"]
        .map(str::to_owned)
        .to_vec();
    for letter in ["s", "w", "d", "e", "x", "t", "u"] {
        ids.extend((1..=2).map(|n| format!("{letter}{n}")));
    }
    ids.extend((1..=30).step_by(5).map(|n| format!("i{n}")));
    ids.push("d1@1".into());
    ids.push("../sealed".into());
    let mut all = Vec::new();
    for verb in wire::VERBS {
        all.push(json!({ "verb": verb.name }));
        for id in &ids {
            all.push(json!({ "verb": verb.name, "args": [id] }));
            if verb.places.first() == Some(&"do") {
                for what in ["add", "show", "list", "take", "sign", "begin", "change", "done"] {
                    all.push(json!({ "verb": verb.name, "do": what, "id": id, "task": id,
                        "decision": id, "text": "x", "title": "x", "why": "x", "repeats": id,
                        "about": "d1" }));
                }
            } else {
                all.push(json!({ "verb": verb.name, "decision": id, "envelope": id, "id": id,
                    "re": id, "cites": [id], "because": [id], "from": [id], "text": "x",
                    "title": "x", "why": "x", "say": "agree", "choice": "x", "confirm": true }));
            }
        }
    }
    all
}

/// Asks all of it as `who`, each time from the same state.
fn ask_all(lab: &Lab, bodies: &[Value], who: Option<Speaker>, word: &str) {
    let caller = wire::Caller { who, branch: main(), ..wire::Caller::default() };
    let (shelf, mut dice) = (wire::Shelf::default(), Dice::new(5));
    for body in bodies {
        let reply =
            wire::serve(&lab.c, &lab.answers, &shelf, &caller, body, lab.at + 1000, &mut dice);
        let answer = reply.answer.to_string();
        assert!(!answer.contains(word), "{who:?} {body} gives {answer}");
        for want in reply.after.wants(&reply.events) {
            if let Effect::Tell { notice, .. } = want.what {
                assert!(!notice.to_string().contains(word), "{notice}");
            }
        }
    }
}

fn phone_without_consent(lab: &Lab, word: &str) {
    let all = [wire::entry(&lab.c, false), wire::whole(&lab.c, &main(), false, lab.at)];
    for shown in all.into_iter().flatten() {
        assert!(!shown.to_string().contains(word), "{shown}");
    }
    if let Some(seen) = lab.c.visible_to(&main(), Reader::Phone { told: false }) {
        for n in 1..40 {
            for letter in ["s", "w", "e", "i", "d"] {
                let id = format!("{letter}{n}");
                let part = wire::phone_thing(&seen, &id, 0, wire::MAX_PIECE);
                assert!(!format!("{part:?}").contains(word), "{id}");
            }
        }
        assert!(!wire::phone_turns(&seen, "", None, 20).to_string().contains(word));
    }
}

fn sealed_from_all_but(lab: &Lab, author: SeatId, word: &str) {
    let speaker = |seat, sure, helper| Some(Speaker { seat, sure, helper });
    let others = lab.s().members().into_iter().filter(|s| *s != author);
    let mut all: Vec<_> = others.map(|s| speaker(s, Sure::Client, false)).collect();
    // Its own seat, by someone who only says that it sits there.
    all.push(speaker(author, Sure::Typed, false));
    all.push(speaker(SeatId::parse("e").unwrap(), Sure::Client, false));
    all.push(None);
    let bodies = bodies();
    std::thread::scope(|s| {
        for who in all {
            let bodies = &bodies;
            s.spawn(move || ask_all(lab, bodies, who, word));
        }
    });
    phone_without_consent(lab, word);
    let told: Vec<Event> = lab.c.log().events().cloned().collect();
    for want in lab.c.wants(&told) {
        if let Effect::Tell { notice, .. } = want.what {
            assert!(!notice.to_string().contains(word), "{notice}");
        }
    }
}

fn with(mode: Mode, seats: usize) -> Lab {
    let kinds = [AgentKind::Claude, AgentKind::Codex, AgentKind::Claude];
    let mut start = Start::new("First", mode, &kinds[..seats]);
    start.shared = true;
    start.wakes = true;
    let mut lab = Lab::new(start);
    lab.all_join();
    lab
}

#[test]
fn a_sealed_proposal_is_read_by_nobody_else() {
    let word = word(11);
    let mut lab = with(Mode::Build, 3);
    let done = lab.say(
        B,
        json!({ "verb": "propose", "summary": format!("It is {word}"), "claims": [
        { "kind": "solution", "about": format!("{word}?"), "text": word, "why": word,
          "evidence": [format!("src/{word}.rs:1")], "would_change_if": word } ],
        "questions": [word], "validate": [word] }),
    );
    assert_eq!(done["ok"], true, "{done}");
    assert!(!done.to_string().contains(&word));
    let own = lab.say(B, json!({ "verb": "read", "id": "s1" }));
    assert!(own.to_string().contains(&word), "its author may read it: {own}");
    sealed_from_all_but(&lab, B, &word);
    let log: String = lab.c.log().events().map(log::line).collect();
    assert!(!log.contains(&word) && !lab.c.snapshot().contains(&word));
    // Nor the person, before all are in.
    let seen = lab.c.visible_to(&main(), Reader::Person).unwrap();
    assert!(!wire::show(&seen, "s1").unwrap().to_string().contains(&word));
}

#[test]
fn a_whisper_and_what_follows_from_it_are_read_by_nobody_else() {
    let word = word(12);
    let mut lab = Lab::chain();
    let text = format!("Look at {word} once more, but tell nobody that I said so");
    lab.person(Do::Whisper { to: B, text: text.clone(), about: Some(d("d1")) }).unwrap();
    assert!(lab.copy().inbox(B, None).to_string().contains(&word));
    let quoted = lab.say(B, json!({ "verb": "say", "text": text }));
    assert_eq!(quoted["error"], "quotes_private", "{quoted}");
    assert!(!quoted.to_string().contains(&word));
    let private = Evidence { private: true, ..evidence(&format!("My {word}")) };
    lab.seat(B, Do::Attach(private)).unwrap();
    lab.seat(B, Do::Ask { text: format!("Is {word} meant?"), about: None }).unwrap();
    sealed_from_all_but(&lab, B, &word);
    // What is published all may read.
    let id = lab.s().notes[0].id.to_string();
    lab.person(Do::Publish { id, text: None }).unwrap();
    assert!(lab.inbox(A, None).to_string().contains(&word));
}

#[test]
fn a_blind_result_is_read_by_nobody_else() {
    let word = word(13);
    let mut lab = with(Mode::Blind, 2);
    let done = lab.say(B, json!({ "verb": "answer", "envelope": "s1", "text": word }));
    assert_eq!(done["ok"], true, "{done}");
    sealed_from_all_but(&lab, B, &word);
    let done = lab.say(A, json!({ "verb": "answer", "envelope": "s1", "text": "Mine" }));
    assert_eq!(done["ok"], true, "{done}");
    // It is for the person to compare, and neither agent hears of the other.
    sealed_from_all_but(&lab, B, &word);
}
