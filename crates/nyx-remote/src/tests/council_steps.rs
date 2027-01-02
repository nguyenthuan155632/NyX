//! The taps as an app keeps them, which is as JSON.

use serde_json::{Value, json};

use crate::limits::MAX_COUNCIL_TAPS;
use crate::{CouncilStep, CouncilStepped, CouncilTaps};

/// Both as the app has them: what is kept, and what happened.
fn step(kept: &Value, step: Value) -> Value {
    let taps: CouncilTaps = serde_json::from_value(kept.clone()).unwrap();
    let step: CouncilStep = serde_json::from_value(step).unwrap();
    let stepped = taps.step(step).unwrap();
    let text = serde_json::to_value(&stepped).unwrap();
    assert_eq!(serde_json::from_value::<CouncilStepped>(text.clone()).unwrap(), stepped);
    text
}

#[test]
fn a_tap_is_kept_from_one_start_of_the_app_to_the_next() {
    let tapped = step(&json!({}), json!({ "t": "tap", "council": "cn_7k", "branch": null, "do": "pause", "now": 5 }));
    let op = tapped["send"]["op"].clone();
    assert_eq!(tapped["send"], json!({ "t": "council_act", "council": "cn_7k", "op": op, "made": 5, "do": "pause" }));
    assert_eq!(tapped["taps"], json!({ "taps": [{ "op": op, "council": "cn_7k", "do": "pause", "made": 5, "state": "sent" }] }));
    let kept = step(&tapped["taps"], json!({ "t": "reopened" }));
    assert_eq!((&kept["taps"]["taps"][0]["state"], kept.get("send")), (&json!("lost"), None));
    let not = step(&kept["taps"], json!({ "t": "again", "op": op, "now": 6 }));
    assert_eq!((&not["not"], not.get("send")), (&json!("lost"), None));
    let seen = step(&kept["taps"], json!({ "t": "seen", "council": "cn_7k", "view": { "paused": false }, "now": 6 }));
    assert_eq!(seen["taps"]["taps"][0]["state"], "asks");
    let again = step(&seen["taps"], json!({ "t": "again", "op": op, "now": 6 }));
    assert_eq!(again["send"], tapped["send"]);
    let lost = step(&again["taps"], json!({ "t": "lost", "op": op }));
    assert_eq!(lost["taps"]["taps"][0]["state"], "lost");
    for end in [json!({ "t": "answered", "op": op, "answer": { "ok": true, "seq": 9 } }), json!({ "t": "forget", "op": op })] {
        assert_eq!(step(&lost["taps"], end)["taps"], json!({ "taps": [] }));
    }
}

#[test]
fn one_too_many_is_refused_and_the_others_stay() {
    let mut taps = CouncilTaps::default();
    let tap = || CouncilStep::Tap { council: "cn_7k".into(), branch: None, act: json!("pause"), now: 5 };
    for _ in 0..MAX_COUNCIL_TAPS {
        taps = taps.step(tap()).unwrap().taps;
    }
    assert!(taps.step(tap()).unwrap_err().contains("no answer yet"));
}
