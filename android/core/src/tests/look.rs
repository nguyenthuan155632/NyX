//! Pictures of what is on the Mac, what is done to a page, and notes.

use nyx_remote::{LookAct, LookKey, LookMods, LookNav, Note};
use serde_json::{Value, json};

use super::{LONG, Mac, event_where, kind, read, result};
use crate::calls;

/// The beginning of a PNG of 3 by 2 pixels.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02\x08\x02\0\0\0";

fn page() -> Value {
    json!({ "type": "pane", "id": 7 })
}

#[test]
fn what_can_be_looked_at_is_listed_and_shot() {
    let mac = Mac::new();
    let session = mac.session();
    let offers = result(session, json!({ "t": "look_targets" }));
    assert_eq!(offers[0], json!({ "type": "pane", "id": 7, "title": "Shop", "kind": "web" }));
    assert_eq!(offers[1], json!({ "type": "screen", "id": 1, "name": "Built-in", "width": 3024, "height": 1964 }));

    let shot = result(session, json!({ "t": "look_shot", "target": page(), "max": 1200 }));
    assert_eq!((&shot["mime"], &shot["data"], &shot["width"]), (&json!("image/jpeg"), &json!("AQIA"), &json!(1200)));
    assert_eq!(shot["of"], json!({ "width": 3024, "height": 1964 }));

    *mac.host.dark.lock().unwrap() = Some("NyX needs Screen Recording permission on this Mac".into());
    let refused = read(&calls::request(session, &json!({ "t": "look_shot", "target": page(), "max": 1200 }).to_string(), LONG));
    assert_eq!(kind(&refused), "refused");
    assert_eq!(refused["error"]["text"], "NyX needs Screen Recording permission on this Mac");
    calls::close(session);
}

#[test]
fn a_page_is_watched_and_shows_what_is_done_to_it() {
    let mac = Mac::new();
    let session = mac.session();
    result(session, json!({ "t": "look_watch", "target": page(), "max": 1200, "every": 500 }));
    let first = event_where(session, |event| event["t"] == "look");
    assert_eq!((&first["target"], &first["shot"]["data"]), (&page(), &json!("AQIA")));

    // The numbers are as Kotlin writes them.
    let acts = [
        r#"{"t":"look_tap","target":{"type":"pane","id":7},"x":0.5,"y":1.0}"#,
        r#"{"t":"look_scroll","target":{"type":"pane","id":7},"dx":0.0,"dy":-0.5}"#,
        r#"{"t":"look_text","target":{"type":"pane","id":7},"text":"Tiếng Việt 🚀"}"#,
        r#"{"t":"look_key","target":{"type":"pane","id":7},"key":"Backspace"}"#,
        r#"{"t":"look_nav","target":{"type":"pane","id":7},"do":"reload"}"#,
    ];
    for act in acts {
        assert_eq!(read(&calls::request(session, act, LONG))["ok"], true, "{act}");
    }
    let done = [
        LookAct::Tap { x: 0.5, y: 1.0, mods: LookMods::NONE },
        LookAct::Scroll { dx: 0.0, dy: -0.5 },
        LookAct::Text("Tiếng Việt 🚀".into()),
        LookAct::Key(LookKey::Backspace, LookMods::NONE),
        LookAct::Nav(LookNav::Reload),
    ];
    assert_eq!(*mac.host.done.lock().unwrap(), done.map(|act| format!("{act:?}")));
    let changed = event_where(session, |event| event["t"] == "look" && event["shot"]["data"] == "AQIF");
    assert_eq!(changed["target"], page());

    *mac.host.dark.lock().unwrap() = Some("the page is gone".into());
    let failed = event_where(session, |event| event["t"] == "look_failed");
    assert_eq!(failed, json!({ "t": "look_failed", "target": page(), "error": "the page is gone" }));
    result(session, json!({ "t": "look_unwatch", "target": page() }));

    let screen = r#"{"t":"look_tap","target":{"type":"screen","id":1},"x":0.5,"y":0.5}"#;
    assert_eq!(read(&calls::request(session, screen, LONG))["error"]["text"], "a screen can only be looked at");
    calls::close(session);
}

#[test]
fn no_more_than_two_are_watched_at_a_time() {
    let mac = Mac::new();
    let session = mac.session();
    let watch = |id: u64| json!({ "t": "look_watch", "target": { "type": "window", "id": id }, "max": 100 }).to_string();
    for id in [1, 2] {
        assert_eq!(read(&calls::request(session, &watch(id), LONG))["ok"], true);
    }
    assert_eq!(kind(&read(&calls::request(session, &watch(3), LONG))), "refused");
    calls::close(session);
}

#[test]
fn notes_come_with_their_pictures_until_they_are_cleared() {
    let mac = Mac::new();
    let session = mac.session();
    let first = mac.server.show(Note { title: "Login page".into(), pane: Some(7), picture: Some(PNG.into()), ..Note::default() }).unwrap();
    result(session, json!({ "t": "notes_watch" }));
    let note = event_where(session, |event| event["t"] == "note")["note"].take();
    assert_eq!((&note["id"], &note["title"], &note["pane"]), (&json!(first), &json!("Login page"), &json!(7)));
    assert_eq!(note["picture"], json!({ "width": 3, "height": 2 }));

    let second = mac.server.show(Note { title: "Done".into(), ..Note::default() }).unwrap();
    assert_eq!(event_where(session, |event| event["t"] == "note")["note"]["id"], second);
    assert!(second > first);

    let picture = result(session, json!({ "t": "note_picture", "note": first, "max": 512 }));
    assert_eq!((&picture["mime"], &picture["width"]), (&json!("image/png"), &json!(3)));
    result(session, json!({ "t": "notes_clear" }));
    let gone = calls::request(session, &json!({ "t": "note_picture", "note": first, "max": 512 }).to_string(), LONG);
    assert_eq!(kind(&read(&gone)), "refused");
    calls::close(session);
}
