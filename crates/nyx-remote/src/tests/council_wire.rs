//! How everything about a Council is written, and what of it is not sent.

use serde_json::{Value, json};

use super::agent_wire::{both, requests};
use crate::council::{tidy, tidy_list, tidy_turns};
use crate::limits::{MAX_COUNCIL, MAX_COUNCIL_ENTRY, MAX_COUNCIL_TURNS, MAX_COUNCIL_TURNS_BYTES, MAX_COUNCILS, MAX_LINE};
use crate::wire::FromMac;
use crate::{CouncilAnswer, Event, Loaded, Request, feature};

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

#[test]
fn the_requests_are_written_as_the_document_says() {
    let council = || "cn_7k2m9p4x".to_owned();
    requests(vec![
        (Request::CouncilWatch { council: None, branch: None }, r#"{"id":4,"t":"council_watch"}"#),
        (Request::CouncilWatch { council: Some(council()), branch: some("f1") }, r#"{"id":4,"t":"council_watch","council":"cn_7k2m9p4x","branch":"f1"}"#),
        (Request::CouncilUnwatch { council: Some(council()), branch: None }, r#"{"id":4,"t":"council_unwatch","council":"cn_7k2m9p4x"}"#),
        (
            Request::CouncilTurns { council: council(), branch: None, decision: "d3".into(), before: Some(88), count: 20 },
            r#"{"id":4,"t":"council_turns","council":"cn_7k2m9p4x","decision":"d3","before":88,"count":20}"#,
        ),
        (
            Request::CouncilThing { council: council(), branch: None, thing: "e1".into(), from: 0, max: 65536 },
            r#"{"id":4,"t":"council_thing","council":"cn_7k2m9p4x","thing":"e1","from":0,"max":65536}"#,
        ),
        (
            Request::CouncilAct { council: council(), op: "op_7".into(), made: 1_790_000_000_123, branch: None, act: json!("pause") },
            r#"{"id":4,"t":"council_act","council":"cn_7k2m9p4x","op":"op_7","made":1790000000123,"do":"pause"}"#,
        ),
    ]);
    assert_eq!(feature::COUNCIL, "council");
}

#[test]
fn an_answer_is_what_the_rules_say() {
    both(CouncilAnswer { revision: some("d3@2#9f2c41"), ..CouncilAnswer::done(89) }, r#"{"ok":true,"seq":89,"revision":"d3@2#9f2c41"}"#);
    both(CouncilAnswer { again: true, ..CouncilAnswer::done(89) }, r#"{"ok":true,"again":true,"seq":89}"#);
    let stale = json!({ "ok": false, "error": "stale", "say": "The plan is another one now.", "now": { "plan": "7be2", "n": 3, "changed": ["d3"] }, "retry": false });
    let answer = CouncilAnswer::refused(&stale);
    assert_eq!((answer.error.as_deref(), answer.retry, answer.now.as_ref().unwrap()["n"].as_u64()), (Some("stale"), false, Some(3)));
    // What is no refusal is never taken for a success.
    for other in [json!({ "ok": true }), json!("no"), Value::Null] {
        let answer = CouncilAnswer::refused(&other);
        assert!(!answer.ok && answer.say.is_some());
    }
    let long = CouncilAnswer { say: Some("é".repeat(MAX_LINE)), now: Some("x".repeat(MAX_COUNCIL).into()), ..CouncilAnswer::default() }.tidy();
    assert!(long.say.is_some_and(|say| say.len() <= MAX_LINE && say.ends_with('…')) && long.now.is_none());
}

#[test]
fn what_comes_unasked_has_the_same_form_for_the_app() {
    let view = || Loaded::Ready { value: json!({ "id": "cn_7k", "seq": 88 }), stale: false, read_at: Some(1_790_000_000) };
    let text = r#"{"t":"council","council":"cn_7k","view":{"type":"ready","value":{"id":"cn_7k","seq":88},"readAt":1790000000}}"#;
    both(FromMac::Council { council: "cn_7k".into(), branch: None, view: view() }, text);
    both(Event::Council { council: "cn_7k".into(), branch: None, view: view() }, text);
    let text = r#"{"t":"councils","councils":{"type":"failed","message":"busy"}}"#;
    both(FromMac::Councils { councils: Loaded::Failed { message: "busy".into() } }, text);
    both(Event::Councils { councils: Loaded::Failed { message: "busy".into() } }, text);
}

#[test]
fn the_one_for_which_most_waits_comes_first() {
    let entry = |id: &str, waits: Option<u64>| match waits {
        None => json!({ "id": id }),
        Some(0) => json!({ "id": id, "need": { "is": "question" } }),
        Some(waits) => json!({ "id": id, "need": { "is": "decide", "waits": waits } }),
    };
    let listed = tidy_list(vec![entry("a", None), entry("b", Some(0)), entry("c", Some(4)), entry("d", None), entry("e", Some(1))]);
    let ids: Vec<_> = listed.iter().map(|entry| entry["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["c", "e", "b", "a", "d"]);
    let many = (0..MAX_COUNCILS + 5).map(|i| entry(&i.to_string(), None)).chain([entry("last", Some(2))]).collect();
    let listed = tidy_list(many);
    assert_eq!((listed.len(), &listed[0]["id"]), (MAX_COUNCILS, &json!("last")));
    let odd = vec![json!({ "title": "without a name" }), json!(7), json!({ "id": "x", "title": "x".repeat(MAX_COUNCIL_ENTRY) })];
    assert_eq!(tidy_list(odd), Vec::<Value>::new());
}

#[test]
fn what_is_too_large_is_cut_or_refused() {
    assert!(tidy(json!({ "title": "x".repeat(MAX_COUNCIL) })).unwrap_err().contains("too large"));
    let page = |turns: Vec<Value>| tidy_turns(json!({ "decision": "d3", "turns": turns, "more": false }));
    let turn = |n: usize, text: usize| json!({ "id": format!("d3.{n}"), "text": "x".repeat(text) });
    let most = MAX_COUNCIL_TURNS as usize;
    assert_eq!(page((0..most).map(|n| turn(n, 9)).collect())["more"], false);
    let cut = page((0..most + 3).map(|n| turn(n, 9)).collect());
    assert_eq!((cut["turns"].as_array().unwrap().len(), &cut["turns"][0]["id"], &cut["more"]), (most, &json!("d3.3"), &json!(true)));
    let heavy = page((0..4).map(|n| turn(n, MAX_COUNCIL_TURNS_BYTES / 3)).collect());
    assert_eq!((heavy["turns"].as_array().unwrap().len(), &heavy["turns"][1]["id"]), (2, &json!("d3.3")));
    assert_eq!(tidy_turns(json!("odd")), "odd");
}
