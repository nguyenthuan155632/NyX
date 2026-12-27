//! Notes from the Mac: sent, kept, shown again, and their pictures.

use std::time::Duration;

use super::agent_wire::{both, requests};
use super::mac::{LONG, Mac, refused};
use super::pictures::PNG;
use super::raw::Raw;
use super::sights::{Gallery, shot};
use crate::limits::{MAX_LINE, MAX_NOTE_BYTES, MAX_NOTE_PICTURE, MAX_NOTES, MAX_PICTURE, MAX_SAID};
use crate::wire::FromMac;
use crate::{Event, Mime, Note, PhoneNote, Request, Session, Shot, Size};

const MOMENT: Duration = Duration::from_millis(60);

fn note(title: &str) -> Note {
    Note { title: title.into(), ..Note::default() }
}

/// A picture of 3 by 2 pixels in so many bytes.
fn png(bytes: usize) -> Option<Vec<u8>> {
    let mut data = PNG.to_vec();
    data.resize(bytes, 0);
    Some(data)
}

fn next(session: &Session) -> PhoneNote {
    match session.next_event(LONG) {
        Some(Event::Note { note }) => note,
        other => panic!("no note but {other:?}"),
    }
}

fn titles(session: &Session, count: usize) -> Vec<String> {
    (0..count).map(|_| next(session).title).collect()
}

#[test]
fn notes_are_written_as_the_document_says() {
    let full = PhoneNote { id: 5, title: "Login page".into(), text: Some("The button is blue now".into()), pane: Some(7), at: 1_800_000_000, picture: Some(Size { width: 1280, height: 800 }) };
    let text = r#"{"id":5,"title":"Login page","text":"The button is blue now","pane":7,"at":1800000000,"picture":{"width":1280,"height":800}}"#;
    both(FromMac::Note { note: full.clone() }, &format!(r#"{{"t":"note","note":{text}}}"#));
    both(Event::Note { note: full.clone() }, &format!(r#"{{"t":"note","note":{text}}}"#));
    both(PhoneNote { text: None, pane: None, picture: None, ..full }, r#"{"id":5,"title":"Login page","text":null,"pane":null,"at":1800000000,"picture":null}"#);
    requests(vec![
        (Request::NotesWatch, r#"{"id":4,"t":"notes_watch"}"#),
        (Request::NotePicture { note: 5, max: 1600 }, r#"{"id":4,"t":"note_picture","note":5,"max":1600}"#),
        (Request::NotesClear, r#"{"id":4,"t":"notes_clear"}"#),
    ]);
}

#[test]
fn a_note_reaches_who_watches_and_who_comes_later() {
    let mac = Gallery::new();
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    let first = mac.server.show(Note { text: Some("It fails".into()), pane: Some(7), picture: png(100), ..note("first") }).unwrap();
    assert_eq!(one.next_event(MOMENT), None, "nobody watches");
    one.notes_watch(LONG).unwrap();
    let got = next(&one);
    assert_eq!(got, PhoneNote { id: first, title: "first".into(), text: Some("It fails".into()), pane: Some(7), at: 1_800_000_000, picture: Some(Size { width: 3, height: 2 }) });
    let second = mac.server.show(note("second")).unwrap();
    assert!(second > first, "also within the same moment");
    assert_eq!((next(&one).id, one.next_event(MOMENT)), (second, None), "each comes once");
    two.notes_watch(LONG).unwrap();
    assert_eq!(titles(&two, 2), ["first", "second"]);
    // Whoever asks again gets them again.
    one.notes_watch(LONG).unwrap();
    assert_eq!(titles(&one, 2), ["first", "second"]);
    assert_eq!(two.next_event(MOMENT), None);

    one.notes_clear(LONG).unwrap();
    assert!(refused(one.note_picture(first, 800, LONG)).contains("not kept any more"));
    two.notes_watch(LONG).unwrap();
    assert_eq!(two.next_event(MOMENT), None);
    mac.clock.forward(5);
    assert!(mac.server.show(note("third")).unwrap() > second);
    assert_eq!((titles(&one, 1), next(&two).at), (vec!["third".to_string()], 1_800_000_005));
}

#[test]
fn the_notes_of_a_pane_can_be_taken_back() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let shown = |title: &str, pane| mac.server.show(Note { pane, picture: png(100), ..note(title) }).unwrap();
    let (one, _, other) = (shown("one", Some(7)), shown("none", None), shown("other", Some(8)));
    mac.server.forget_notes(7);
    session.notes_watch(LONG).unwrap();
    assert_eq!((titles(&session, 2), session.next_event(MOMENT)), (vec!["none".to_string(), "other".into()], None));
    assert!(refused(session.note_picture(one, 800, LONG)).contains("not kept any more"));
    session.note_picture(other, 800, LONG).unwrap();
}

#[test]
fn the_picture_of_a_note_is_what_the_app_makes_of_it() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let id = mac.server.show(Note { picture: png(100), ..note("page") }).unwrap();
    let of = Size { width: 3, height: 2 };
    // Left to the crate, it is as it was given.
    let whole = Shot { mime: Mime::Png, data: png(100).unwrap(), width: 3, height: 2, taken: 1_800_000_000_000, of };
    assert_eq!(session.note_picture(id, 800, LONG).unwrap(), whole);
    *mac.sights.scaled.lock().unwrap() = Some(Ok(shot("small")));
    assert_eq!(session.note_picture(id, 400, LONG).unwrap(), Shot { of, taken: whole.taken, ..shot("small") });
    assert_eq!(*mac.host.done.lock().unwrap(), ["scale 100 bytes to 800", "scale 100 bytes to 400"]);
    *mac.sights.scaled.lock().unwrap() = Some(Ok(shot(vec![7; MAX_PICTURE + 1])));
    assert!(refused(session.note_picture(id, 800, LONG)).contains("2359296 at most"));
    *mac.sights.scaled.lock().unwrap() = Some(Err("it is broken".into()));
    assert_eq!(refused(session.note_picture(id, 800, LONG)), "it is broken");
    assert!(refused(session.note_picture(id, 0, LONG)).contains("from 1 to"));

    *mac.sights.scaled.lock().unwrap() = None;
    let large = mac.server.show(Note { picture: png(MAX_PICTURE + 1), ..note("large") }).unwrap();
    assert!(refused(session.note_picture(large, 800, LONG)).contains("too large to send"));
    let plain = mac.server.show(note("no picture")).unwrap();
    assert!(refused(session.note_picture(plain, 800, LONG)).contains("not kept"));
}

#[test]
fn what_is_no_note_is_not_sent() {
    let mac = Gallery::new();
    let error = |note| mac.server.show(note).unwrap_err();
    assert_eq!(error(note(" \n")), "a note needs a title");
    assert_eq!(error(Note { picture: Some(b"root:x:0:0".to_vec()), ..note("a file") }), "this is no PNG, JPEG, WebP or GIF picture");
    assert!(error(Note { picture: png(MAX_NOTE_PICTURE + 1), ..note("huge") }).contains("too large for a note"));
    let session = mac.session(&mac.pair("Phone"));
    mac.server.show(Note { text: Some("x".repeat(MAX_SAID + 1)), ..note(&"t".repeat(MAX_LINE + 1)) }).unwrap();
    session.notes_watch(LONG).unwrap();
    let got = next(&session);
    assert!(got.title.len() == MAX_LINE && got.title.ends_with('…') && got.text.is_some_and(|text| text.len() == MAX_SAID && text.ends_with('…')));
}

#[test]
fn only_the_last_notes_are_kept() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let first = mac.server.show(Note { picture: png(100), ..note("first") }).unwrap();
    for i in 0..MAX_NOTES {
        mac.server.show(note(&i.to_string())).unwrap();
    }
    session.notes_watch(LONG).unwrap();
    assert_eq!(titles(&session, MAX_NOTES), (0..MAX_NOTES).map(|i| i.to_string()).collect::<Vec<_>>());
    assert!(refused(session.note_picture(first, 800, LONG)).contains("not kept any more"));

    // Fewer of them when they are large.
    let fit = MAX_NOTE_BYTES / MAX_NOTE_PICTURE;
    for i in 0..=fit {
        mac.server.show(Note { picture: png(MAX_NOTE_PICTURE), ..note(&format!("large {i}")) }).unwrap();
    }
    let later = mac.session(&mac.pair("Later"));
    later.notes_watch(LONG).unwrap();
    assert_eq!(titles(&later, fit), (1..=fit).map(|i| format!("large {i}")).collect::<Vec<_>>());
    assert_eq!(later.next_event(MOMENT), None);
}

/// One that takes nothing from the network for a while.
#[test]
fn a_slow_phone_misses_old_notes_and_stays() {
    let mac = Gallery::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    assert!(stuck.ask(r#"{"t":"notes_watch","id":2}"#).ok);
    const COUNT: usize = 600;
    for i in 0..COUNT {
        mac.server.show(Note { text: Some("x".repeat(MAX_SAID)), ..note(&i.to_string()) }).unwrap();
    }
    let mut got = Vec::new();
    while got.last() != Some(&(COUNT - 1)) {
        let FromMac::Note { note } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
        got.push(note.title.parse::<usize>().unwrap());
    }
    assert!(got.is_sorted() && got.len() < COUNT, "{} notes", got.len());
    assert!(got.ends_with(&(COUNT - MAX_NOTES..COUNT).collect::<Vec<_>>()), "the last of them are all there");
}

#[test]
fn notes_that_the_app_does_not_take_do_not_pile_up() {
    let events = crate::client::Events::default();
    let note = |id| PhoneNote { id, title: "x".into(), text: None, pane: None, at: 0, picture: None };
    (0..100).for_each(|id| events.add_note(note(id)));
    events.add_note(note(99));
    let mut ids = Vec::new();
    while let Some(Event::Note { note }) = events.next(Duration::ZERO) {
        ids.push(note.id);
    }
    assert_eq!(ids, (80..100).collect::<Vec<_>>());
}

#[test]
fn an_app_that_cannot_be_looked_at_has_no_notes() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    mac.server.show(Note { picture: png(100), ..note("first") }).unwrap();
    let refusals = [refused(session.notes_watch(LONG)), refused(session.note_picture(1, 800, LONG)), refused(session.notes_clear(LONG))];
    assert!(refusals.iter().all(|why| why == "this NyX does not show pictures of the Mac"), "{refusals:?}");
    assert_eq!(session.next_event(MOMENT), None);
}
