//! How everything about the terminals is written. The names are those of the
//! app on the phone, which reads most of it without any other step.

use serde_json::json;

use crate::delta::{Delta, News, Row};
use crate::wire::{self, Call, FromMac};
use crate::{
    CloseAnswer, Event, Request, RequestError, TermColor, TermCursor, TermHistory, TermKey, TermLine, TermRun, TermScreen, TermShape, TermStatus, Welcome,
    feature,
};

fn run(text: &str) -> TermRun {
    TermRun { text: text.into(), ..TermRun::default() }
}

fn screen() -> TermScreen {
    let prompt = TermRun { fg: TermColor::Ansi { index: 10 }, bold: true, ..run("~/shop") };
    let all = TermRun {
        fg: TermColor::Rgb { value: 0xff8800 },
        bg: TermColor::Ansi { index: 0 },
        bold: true,
        italic: true,
        underline: true,
        dim: true,
        inverse: true,
        strike: true,
        wide: true,
        ..run("日本")
    };
    TermScreen {
        cols: 80,
        rows: 24,
        top: 1200,
        lines: vec![TermLine { runs: vec![prompt, run(" $ ls")], wrapped: true }, TermLine::default(), TermLine { runs: vec![all], wrapped: false }],
        cursor: TermCursor { row: 2, col: 4, shape: TermShape::Bar, blinking: false, visible: false },
        history_size: 1000,
        revision: 42,
        ..TermScreen::default()
    }
}

const SCREEN: &str = r#"{"cols":80,"rows":24,"top":1200,"lines":[
    {"runs":[{"text":"~/shop","fg":{"type":"ansi","index":10},"bold":true},{"text":" $ ls"}],"wrapped":true},
    {"runs":[]},
    {"runs":[{"text":"日本","fg":{"type":"rgb","value":16746496},"bg":{"type":"ansi","index":0},
        "bold":true,"italic":true,"underline":true,"dim":true,"inverse":true,"strike":true,"wide":true}]}],
    "cursor":{"row":2,"col":4,"shape":"Bar","blinking":false,"visible":false},"historySize":1000,"revision":42}"#;

fn written(fixture: &str) -> String {
    fixture.lines().map(str::trim_start).collect()
}

#[test]
fn a_screen_is_written_as_the_phone_reads_it() {
    let text = written(SCREEN);
    assert_eq!(serde_json::to_string(&screen()).unwrap(), text);
    assert_eq!(serde_json::from_str::<TermScreen>(&text).unwrap(), screen());

    let push = format!(r#"{{"t":"term","pane":7,"screen":{text}}}"#);
    let message = FromMac::Term { pane: 7, news: News::Screen(screen()) };
    assert_eq!(String::from_utf8(wire::bytes(&message)).unwrap(), push);
    assert_eq!(serde_json::from_str::<FromMac>(&push).unwrap(), message);
    // The app gets the same from the client.
    assert_eq!(serde_json::to_string(&Event::Term { pane: 7, screen: screen() }).unwrap(), push);

    assert_eq!(json!(TermColor::Default), json!({"type": "default"}));
    assert_eq!(json!([TermShape::Block, TermShape::Bar, TermShape::Underline]), json!(["Block", "Bar", "Underline"]));
    // What the phone takes a screen without a cursor to have.
    assert_eq!(json!(TermCursor::default()), json!({"row": 0, "col": 0, "shape": "Block", "blinking": true, "visible": true}));
}

#[test]
fn what_changed_is_written_as_the_document_says() {
    let delta = Delta {
        base: 41,
        revision: 42,
        cols: 80,
        rows: 24,
        top: 1203,
        history_size: 1000,
        cursor: TermCursor::default(),
        scroll: 3,
        lines: vec![Row { row: 23, line: TermLine { runs: vec![run("done")], wrapped: false } }],
        pictures: None,
        pictures_left_out: None,
    };
    let fixture = written(
        r#"{"t":"term","pane":7,"delta":{"base":41,"revision":42,"cols":80,"rows":24,"top":1203,"historySize":1000,
        "cursor":{"row":0,"col":0,"shape":"Block","blinking":true,"visible":true},"scroll":3,
        "lines":[{"row":23,"line":{"runs":[{"text":"done"}]}}]}}"#,
    );
    let message = FromMac::Term { pane: 7, news: News::Delta(delta.clone()) };
    assert_eq!(String::from_utf8(wire::bytes(&message)).unwrap(), fixture);
    assert_eq!(serde_json::from_str::<FromMac>(&fixture).unwrap(), message);
    let still = serde_json::to_value(Delta { scroll: 0, ..delta }).unwrap();
    assert!(still.get("scroll").is_none());

    for (status, written) in [(TermStatus::Closed, json!({"type": "closed"})), (TermStatus::Failed { message: "exit 1".into() }, json!({"type": "failed", "message": "exit 1"}))] {
        let written = json!({"t": "term_status", "pane": 7, "status": written});
        assert_eq!(json!(FromMac::TermStatus { pane: 7, status: status.clone() }), written);
        assert_eq!(json!(Event::TermStatus { pane: 7, status }), written);
    }
}

#[test]
fn requests_about_terminals_are_written_as_the_document_says() {
    let key = |key, ctrl, alt, shift| Request::TermKey { pane: 7, key, ctrl, alt, shift };
    let all = [
        (Request::TermOpen { pane: 7 }, json!({"t": "term_open", "id": 4, "pane": 7})),
        (Request::TermClose { pane: 7 }, json!({"t": "term_close", "id": 4, "pane": 7})),
        (Request::TermHistory { pane: 7, before: 1200, count: 100 }, json!({"t": "term_history", "id": 4, "pane": 7, "before": 1200, "count": 100})),
        (Request::TermType { pane: 7, text: "ls".into() }, json!({"t": "term_type", "id": 4, "pane": 7, "text": "ls"})),
        (key(TermKey::Character('c'), true, false, false), json!({"t": "term_key", "id": 4, "pane": 7, "key": "c", "ctrl": true, "alt": false, "shift": false})),
        (Request::TermPaste { pane: 7, text: "a\nb".into() }, json!({"t": "term_paste", "id": 4, "pane": 7, "text": "a\nb"})),
        (Request::TermResize { pane: 7, cols: 50, rows: 20 }, json!({"t": "term_resize", "id": 4, "pane": 7, "cols": 50, "rows": 20})),
        (Request::PaneSplit { pane: 7, right: true }, json!({"t": "pane_split", "id": 4, "pane": 7, "right": true})),
        (Request::PaneClose { pane: 7, force: false, listed: None }, json!({"t": "pane_close", "id": 4, "pane": 7, "force": false})),
        (Request::PaneClose { pane: 7, force: true, listed: Some("5f0c".into()) }, json!({"t": "pane_close", "id": 4, "pane": 7, "force": true, "listed": "5f0c"})),
    ];
    for (request, written) in all {
        assert_eq!(serde_json::to_value(Call { id: 4, request: &request }).unwrap(), written);
        assert_eq!(wire::read_call(written.to_string().as_bytes()), Some((4, Ok(request))));
    }
    let plain = wire::read_call(br#"{"t":"term_key","id":4,"pane":7,"key":"Up"}"#).unwrap().1;
    assert_eq!(plain, Ok(key(TermKey::Up, false, false, false)));
    let unknown = wire::read_call(br#"{"t":"term_key","id":4,"pane":7,"key":"Hyper"}"#).unwrap().1;
    assert!(unknown.unwrap_err().contains("no key"));

    assert_eq!(json!(TermHistory { first: 3, lines: vec![TermLine::default()], ..TermHistory::default() }), json!({"first": 3, "lines": [{"runs": []}]}));
    assert_eq!(json!(CloseAnswer::Closed), json!({"type": "closed"}));
    assert_eq!(json!(CloseAnswer::Running { command: Some("vim".into()) }), json!({"type": "running", "command": "vim"}));
    assert_eq!(json!(CloseAnswer::Running { command: None }), json!({"type": "running", "command": null}));
    assert_eq!(json!(RequestError::Refused("no".into())), json!({"kind": "refused", "text": "no"}));
}

#[test]
fn a_key_has_the_name_the_phone_gives_it() {
    let named = ["Enter", "Tab", "Esc", "Backspace", "Delete", "Insert", "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown"];
    let functions = (1..=12).map(|number| format!("F{number}"));
    for name in named.into_iter().map(String::from).chain(functions).chain(["c", "F", "é", "あ", " ", "\""].map(String::from)) {
        let key: TermKey = serde_json::from_value(json!(name)).unwrap();
        assert_eq!(matches!(key, TermKey::Character(_)), name.chars().count() == 1, "{name}");
        assert_eq!(json!(key), json!(name));
    }
    for bad in ["", "enter", "F0", "F13", "F01", "cc", "\n", "\u{1b}", "\u{7f}"] {
        assert!(serde_json::from_value::<TermKey>(json!(bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn a_mac_from_before_has_no_features() {
    let old: Welcome = serde_json::from_str(r#"{"mac":"Studio","nyx":"0.1.0","proto":1}"#).unwrap();
    assert!(old.features.is_empty() && !old.has(feature::TERM));
    let new: Welcome = serde_json::from_str(r#"{"mac":"Studio","nyx":"0.3.0","proto":1,"features":["later","term"]}"#).unwrap();
    assert!(new.has(feature::TERM));
}

#[test]
fn history_is_clipped_to_what_is_kept() {
    let range = |before, count| TermHistory::range(before, count, 100..150);
    assert_eq!(range(140, 10), 130..140);
    assert_eq!(range(140, 100), 100..140);
    assert_eq!(range(u64::MAX, 20), 130..150);
    assert_eq!(range(101, 5), 100..101);
    for (before, count) in [(100, 5), (40, 5), (0, 5), (0, u32::MAX)] {
        assert_eq!(range(before, count), 100..100, "{before} {count}");
    }
    assert_eq!(range(120, 0), 120..120);
    assert_eq!(TermHistory::range(5, u32::MAX, 0..0), 0..0);
}
