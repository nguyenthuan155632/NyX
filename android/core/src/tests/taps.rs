use serde_json::{Value, json};

use crate::taps::council_taps;

fn step(kept: &Value, step: Value) -> Value {
    serde_json::from_str(&council_taps(&kept.to_string(), &step.to_string())).unwrap()
}

#[test]
fn a_tap_is_kept_as_a_string_from_one_start_of_the_app_to_the_next() {
    let tapped: Value = serde_json::from_str(&council_taps("", &json!({ "t": "tap", "council": "cn_7k", "do": "pause", "now": 5 }).to_string())).unwrap();
    assert_eq!((&tapped["ok"], &tapped["send"]["t"], &tapped["send"]["do"]), (&json!(true), &json!("council_act"), &json!("pause")));
    let op = tapped["send"]["op"].clone();
    let kept = step(&tapped["taps"], json!({ "t": "reopened" }));
    assert_eq!(kept["taps"]["taps"][0]["state"], "lost");
    let not = step(&kept["taps"], json!({ "t": "again", "op": op, "now": 6 }));
    assert_eq!((&not["not"], not.get("send")), (&json!("lost"), None));
    let seen = step(&kept["taps"], json!({ "t": "seen", "council": "cn_7k", "view": { "paused": false }, "now": 6 }));
    assert_eq!(seen["taps"]["taps"][0]["state"], "asks");
    let again = step(&seen["taps"], json!({ "t": "again", "op": op, "now": 6 }));
    assert_eq!(again["send"], tapped["send"]);
    let lost = step(&again["taps"], json!({ "t": "lost", "op": op }));
    assert_eq!(lost["taps"]["taps"][0]["state"], "lost");
    let done = step(&lost["taps"], json!({ "t": "answered", "op": op, "answer": { "ok": true, "seq": 9 } }));
    assert_eq!(done["taps"]["taps"], json!([]));
    assert_eq!(step(&lost["taps"], json!({ "t": "forget", "op": op }))["taps"]["taps"], json!([]));
}

#[test]
fn what_cannot_be_read_does_no_harm() {
    assert_eq!(step(&json!("odd"), json!({ "t": "reopened" }))["taps"], json!({ "taps": [] }));
    let odd = step(&json!({}), json!({ "t": "dance" }));
    assert_eq!((&odd["ok"], &odd["error"]["kind"]), (&json!(false), &json!("other")));
}
