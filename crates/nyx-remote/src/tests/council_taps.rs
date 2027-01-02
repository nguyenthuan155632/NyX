//! What becomes of a tap when the link goes, without any link.

use serde_json::{Value, json};

use crate::limits::{COUNCIL_TAP_LASTS, MAX_COUNCIL_TAPS};
use crate::{CouncilAnswer, CouncilTaps, Request, TapState};

const NOW: u64 = 1_790_000_000_000;
const PLAN: &str = "7be2000000000000000000000000000000000000000000000000000000000000";
const WORDING: &str = "9f2c410000000000000000000000000000000000000000000000000000000000";

fn view() -> Value {
    json!({
        "id": "cn_7k", "seq": 88, "plan": { "name": "plan 3 · 7be2", "hash": PLAN, "holds": false },
        "rows": [{ "id": "d3", "hash": WORDING, "sign": "<>" }, { "id": "d4", "sign": "?" }],
        "wakes": { "allowed": true }, "joined": { "commit": "c1", "target": "main", "tip": "t1" },
    })
}

fn rule(hash: &str) -> Value {
    json!({ "rule": { "decision": "d3", "revision": { "n": 2, "hash": hash }, "yes": true, "why": null } })
}

fn op(request: &Request) -> String {
    let Request::CouncilAct { op, .. } = request else { panic!("no act but {request:?}") };
    op.clone()
}

/// What is known of `act` once it was lost and the Council was seen as `view`.
fn after(act: Value, view: &Value) -> Option<TapState> {
    let mut taps = CouncilTaps::default();
    let op = op(&taps.tap("cn_7k", None, act, NOW).unwrap());
    taps.lost(&op);
    taps.seen("cn_7k", None, view, NOW + 1000);
    taps.all().first().map(|tap| tap.state)
}

#[test]
fn a_tap_has_a_name_of_its_own_and_goes_with_its_answer() {
    let mut taps = CouncilTaps::default();
    let first = taps.tap("cn_7k", Some("main"), json!("pause"), NOW).unwrap();
    let second = taps.tap("cn_7k", Some("f1"), json!("pause"), NOW).unwrap();
    assert_ne!(op(&first), op(&second));
    assert!(op(&first).strip_prefix("op_").is_some_and(|op| op.len() == 26 && op.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())));
    assert_eq!(first, Request::CouncilAct { council: "cn_7k".into(), op: op(&first), made: NOW, branch: None, act: json!("pause") });
    taps.answered(&op(&first), &CouncilAnswer::done(89));
    assert_eq!((taps.all().len(), taps.all()[0].branch.as_deref()), (1, Some("f1")));
    taps.answered(&op(&second), &CouncilAnswer { error: Some("stale".into()), ..CouncilAnswer::default() });
    assert!(taps.all().is_empty());
}

#[test]
fn nothing_is_sent_again_before_the_council_was_seen_and_the_person_asked() {
    let mut taps = CouncilTaps::default();
    let first = taps.tap("cn_7k", None, rule(WORDING), NOW).unwrap();
    let op = op(&first);
    assert_eq!(taps.again(&op, NOW), Err(TapState::Sent));
    taps.lost(&op);
    assert_eq!(taps.again(&op, NOW), Err(TapState::Lost));
    // Another Council, or another branch of it, says nothing of this one.
    taps.seen("cn_8k", None, &view(), NOW);
    taps.seen("cn_7k", Some("f1"), &view(), NOW);
    assert_eq!(taps.all()[0].state, TapState::Lost);
    taps.seen("cn_7k", Some("main"), &view(), NOW);
    assert_eq!(taps.all()[0].state, TapState::Asks);
    // The very same, under the same name.
    assert_eq!(taps.again(&op, NOW + 5000), Ok(first));
    assert_eq!(taps.again(&op, NOW + 5000), Err(TapState::Sent));
    // While it is on its way, a new state is no answer to it.
    taps.seen("cn_7k", None, &view(), NOW);
    assert_eq!(taps.all()[0].state, TapState::Sent);
    taps.forget(&op);
    assert_eq!(taps.again(&op, NOW), Err(TapState::Stale));
}

#[test]
fn what_names_something_that_is_not_in_force_any_more_cannot_be_sent() {
    let mut other = view();
    other["plan"]["hash"] = json!("aaaa");
    other["rows"][0]["hash"] = json!("bbbbbbbb");
    other["joined"]["tip"] = json!("t2");
    let approve = json!({ "approve": { "plan": PLAN, "without": [] } });
    let land = json!({ "land": { "commit": "c1", "target": "main", "tip": "t1", "how": "merge" } });
    let confirm = json!({ "confirm": { "decision": "d3", "revision": { "n": 2, "hash": WORDING } } });
    let reword = json!({ "reword": { "decision": "d4", "revision": {}, "wording": { "text": "x" } } });
    for act in [approve.clone(), land.clone(), confirm, rule(WORDING), rule(&WORDING[..6])] {
        assert_eq!(after(act.clone(), &view()), Some(TapState::Asks), "{act}");
        assert_eq!(after(act.clone(), &other), Some(TapState::Stale), "{act}");
    }
    assert_eq!(after(reword, &view()), Some(TapState::Asks));
    assert_eq!(after(rule("9f2c"), &view()), Some(TapState::Stale), "too short to mean one");
    let gone = json!({ "rule": { "decision": "d9", "revision": { "hash": WORDING }, "yes": true } });
    assert_eq!(after(gone, &view()), Some(TapState::Stale));
    for odd in [json!(null), json!({}), json!(7)] {
        assert_eq!(after(odd, &view()), Some(TapState::Stale));
    }
    // And what has arrived after all asks nobody.
    let mut done = view();
    done["plan"]["holds"] = json!(true);
    done["rows"][0]["sign"] = json!("+");
    done["paused"] = json!(true);
    done["frozen"] = json!(true);
    done["wakes"]["allowed"] = json!(false);
    done["landed"] = json!({ "commit": "c1" });
    let freeze = json!({ "freeze": { "decision": null, "on": true } });
    let wakes = json!({ "wakes": { "allowed": false, "limit": null, "seats": null } });
    for act in [approve, land, rule(WORDING), json!("pause"), freeze, wakes] {
        assert_eq!(after(act.clone(), &done), None, "{act}");
        assert_eq!(after(act.clone(), &view()), Some(TapState::Asks), "{act}");
    }
    assert_eq!(after(json!("resume"), &view()), None);
    // Words name nothing. They are asked for each time.
    assert_eq!(after(json!({ "say": { "text": "Go on" } }), &done), Some(TapState::Asks));
}

#[test]
fn they_outlive_the_app() {
    let mut taps = CouncilTaps::default();
    taps.tap("cn_7k", None, rule(WORDING), NOW).unwrap();
    let saved = serde_json::to_string(&taps).unwrap();
    let mut taps: CouncilTaps = serde_json::from_str(&saved).unwrap();
    assert_eq!(taps.all()[0].state, TapState::Sent);
    taps.reopened();
    assert_eq!(taps.all()[0].state, TapState::Lost);
    assert_eq!(serde_json::from_str::<CouncilTaps>("{}").unwrap(), CouncilTaps::default());
}

#[test]
fn one_from_yesterday_is_asked_for_and_then_made_anew() {
    let mut taps = CouncilTaps::default();
    let first = op(&taps.tap("cn_7k", None, rule(WORDING), NOW).unwrap());
    taps.lost(&first);
    taps.seen("cn_7k", None, &view(), NOW + 1);
    let late = NOW + COUNCIL_TAP_LASTS + 1;
    assert_eq!(taps.again(&first, late), Err(TapState::Old), "it got old while the person thought");
    let again = taps.again(&first, late).unwrap();
    assert!(matches!(&again, Request::CouncilAct { made, .. } if *made == late) && op(&again) != first);
    // The clock of the Mac counts, if it says so.
    taps.answered(&op(&again), &CouncilAnswer { error: Some("old".into()), ..CouncilAnswer::default() });
    taps.seen("cn_7k", None, &view(), late);
    assert_eq!(taps.all()[0].state, TapState::Old);
    assert!(taps.again(&op(&again), late).is_ok());
}

#[test]
fn there_are_only_so_many() {
    let mut taps = CouncilTaps::default();
    assert!((0..MAX_COUNCIL_TAPS).all(|_| taps.tap("cn_7k", None, json!("pause"), NOW).is_ok()));
    assert!(taps.tap("cn_7k", None, json!("pause"), NOW).is_err());
    assert_eq!(taps.all().len(), MAX_COUNCIL_TAPS);
}
