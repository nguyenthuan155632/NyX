//! How everything about looking at the Mac is written.

use super::agent_wire::{both, requests};
use super::sights::shot;
use crate::wire::{self, FromMac};
use crate::{Event, LookKey, LookKind, LookNav, LookOffer, LookTarget, Mime, Request, Shot, feature};

const SHOT: &str = r#"{"mime":"image/jpeg","data":"Zm9vYg==","width":800,"height":600,"taken":1800000000123,"of":{"width":1600,"height":1200}}"#;

#[test]
fn what_can_be_looked_at_is_written_as_the_document_says() {
    both(
        vec![
            LookOffer::Pane { id: 7, title: "Shop".into(), kind: "web".into(), url: Some("https://shop.test/cart".into()) },
            LookOffer::Pane { id: 8, title: "Shell".into(), kind: "terminal".into(), url: None },
            LookOffer::Window { id: 1, title: "shop".into() },
            LookOffer::Screen { id: 2, name: "Built-in".into(), width: 3024, height: 1964 },
        ],
        r#"[{"type":"pane","id":7,"title":"Shop","kind":"web","url":"https://shop.test/cart"},
        {"type":"pane","id":8,"title":"Shell","kind":"terminal"},{"type":"window","id":1,"title":"shop"},
        {"type":"screen","id":2,"name":"Built-in","width":3024,"height":1964}]"#,
    );
    both(vec![LookKind::Pane, LookKind::Window, LookKind::Screen], r#"["pane","window","screen"]"#);
    assert_eq!(feature::LOOK, "look");
}

#[test]
fn a_shot_is_written_as_the_document_says() {
    let target = LookTarget::pane(7);
    both(shot("foob"), SHOT);
    both(Shot { mime: Mime::Webp, ..shot("") }, &SHOT.replace("jpeg", "webp").replace("Zm9vYg==", ""));
    both(FromMac::Look { target, shot: shot("foob") }, &format!(r#"{{"t":"look","target":{{"type":"pane","id":7}},"shot":{SHOT}}}"#));
    both(Event::Look { target, shot: shot("foob") }, &format!(r#"{{"t":"look","target":{{"type":"pane","id":7}},"shot":{SHOT}}}"#));
    let failed = r#"{"t":"look_failed","target":{"type":"screen","id":2},"error":"NyX needs Screen Recording permission on this Mac"}"#;
    let error = || "NyX needs Screen Recording permission on this Mac".to_owned();
    both(FromMac::LookFailed { target: LookTarget::screen(2), error: error() }, failed);
    both(Event::LookFailed { target: LookTarget::screen(2), error: error() }, failed);
}

#[test]
fn requests_to_look_are_written_as_the_document_says() {
    let target = LookTarget::pane(7);
    requests(vec![
        (Request::LookTargets, r#"{"id":4,"t":"look_targets"}"#),
        (Request::LookShot { target: LookTarget::window(1), max: 1600 }, r#"{"id":4,"t":"look_shot","target":{"type":"window","id":1},"max":1600}"#),
        (Request::LookWatch { target, max: 1200, every: Some(1000) }, r#"{"id":4,"t":"look_watch","target":{"type":"pane","id":7},"max":1200,"every":1000}"#),
        (Request::LookWatch { target, max: 1200, every: None }, r#"{"id":4,"t":"look_watch","target":{"type":"pane","id":7},"max":1200}"#),
        (Request::LookUnwatch { target }, r#"{"id":4,"t":"look_unwatch","target":{"type":"pane","id":7}}"#),
        (Request::LookTap { target, x: 0.5, y: 0.25 }, r#"{"id":4,"t":"look_tap","target":{"type":"pane","id":7},"x":0.5,"y":0.25}"#),
        (Request::LookScroll { target, dx: 0.0, dy: -0.5 }, r#"{"id":4,"t":"look_scroll","target":{"type":"pane","id":7},"dx":0.0,"dy":-0.5}"#),
        (Request::LookText { target, text: "sam".into() }, r#"{"id":4,"t":"look_text","target":{"type":"pane","id":7},"text":"sam"}"#),
        (Request::LookKey { target, key: LookKey::Enter }, r#"{"id":4,"t":"look_key","target":{"type":"pane","id":7},"key":"Enter"}"#),
        (Request::LookNav { target, nav: LookNav::Back }, r#"{"id":4,"t":"look_nav","target":{"type":"pane","id":7},"do":"back"}"#),
    ]);
    use LookKey::*;
    both(vec![Enter, Backspace, Tab, Esc, Up, Down, Left, Right], r#"["Enter","Backspace","Tab","Esc","Up","Down","Left","Right"]"#);
    both(vec![LookNav::Back, LookNav::Forward, LookNav::Reload], r#"["back","forward","reload"]"#);
    // Whole numbers will do for a place.
    let read = |text: &str| wire::read_call(text.as_bytes()).unwrap().1;
    assert_eq!(read(r#"{"id":4,"t":"look_tap","target":{"type":"pane","id":7},"x":0,"y":1}"#), Ok(Request::LookTap { target, x: 0.0, y: 1.0 }));
    // What some phones ask for that could control a Mac once.
    for gone in [r#""look_press","target":{"type":"screen","id":1},"x":0,"y":1"#, r#""look_move","target":{"type":"screen","id":1},"x":0,"y":1"#] {
        assert!(read(&format!(r#"{{"id":4,"t":{gone}}}"#)).unwrap_err().contains("does not know the request"), "{gone}");
    }
    for odd in [r#""look_tap","target":{"type":"pane","id":7},"x":0"#, r#""look_key","target":{"type":"pane","id":7},"key":"F1""#, r#""look_shot","target":{"type":"disk","id":7},"max":9"#] {
        assert!(read(&format!(r#"{{"id":4,"t":{odd}}}"#)).unwrap_err().contains("is not as it should be"), "{odd}");
    }
}
