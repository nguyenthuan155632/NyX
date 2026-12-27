//! Showing the workspace: when it is sent, how often the app is asked, and to
//! whom it goes.

use std::time::{Duration, Instant};

use super::mac::{LONG, Mac, PANIC, times, title, until, workspace};
use super::raw::Raw;
use crate::limits::MAX_WAITING;
use crate::timing::Timing;
use crate::{Request, RequestError, Session};

/// Longer than two times the `gap` of [`times`].
const MOMENT: Duration = Duration::from_millis(60);

fn watch(session: &Session) {
    assert!(session.request(Request::Watch, LONG).unwrap().ok);
}

#[test]
fn a_phone_that_watches_gets_the_workspace_now_and_when_it_changes() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    mac.change("zero");
    assert_eq!(session.next_event(MOMENT), None, "nobody watches");
    assert_eq!(mac.host.asked(), 0, "so nobody asks");

    watch(&session);
    assert_eq!(title(&session), "zero");
    mac.change("two");
    assert_eq!(title(&session), "two");
}

#[test]
fn the_same_workspace_is_not_sent_again() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    watch(&session);
    assert_eq!(title(&session), "one");
    let asked = mac.host.asked();
    mac.server.changed();
    until("the app is asked", || mac.host.asked() > asked);
    assert_eq!(session.next_event(MOMENT), None);
    mac.change("two");
    assert_eq!(title(&session), "two");
    // Whoever asks again gets it again.
    watch(&session);
    assert_eq!(title(&session), "two");
}

#[test]
fn many_changes_at_once_ask_the_app_a_few_times() {
    let gap = Duration::from_millis(50);
    let mac = Mac::with(Timing { gap, ..times() });
    let session = mac.session(&mac.pair("Phone"));
    let started = Instant::now();
    watch(&session);
    assert_eq!(title(&session), "one");
    for i in 0..2000 {
        mac.change(&format!("{i}"));
    }
    while title(&session) != "1999" {}
    let most = started.elapsed().as_millis() / gap.as_millis() + 2;
    let asked = mac.host.asked() as u128;
    assert!((2..=most).contains(&asked), "{asked} times, at most {most}");
}

#[test]
fn two_phones_watch_at_once() {
    let mac = Mac::new();
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    watch(&one);
    assert_eq!(title(&one), "one");
    watch(&two);
    assert_eq!(title(&two), "one");
    assert_eq!(one.next_event(MOMENT), None, "the first has it already");
    mac.change("two");
    assert_eq!((title(&one), title(&two)), ("two".into(), "two".into()));
    drop(one);
    mac.change("three");
    assert_eq!(title(&two), "three");
}

/// However long the app was not to be asked again.
#[test]
fn a_phone_that_begins_to_watch_does_not_wait_its_turn() {
    let mac = Mac::with(Timing { gap: LONG * 3, ..times() });
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    watch(&one);
    assert_eq!(title(&one), "one");
    mac.change("two");
    assert_eq!(one.next_event(MOMENT), None);
    watch(&two);
    assert_eq!((title(&two), title(&one)), ("two".into(), "two".into()));
}

#[test]
fn the_app_is_asked_again_after_an_error() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    *mac.host.workspace.lock().unwrap() = Err("busy".into());
    watch(&session);
    until("the app is asked again", || mac.host.asked() > 2);
    *mac.host.workspace.lock().unwrap() = Ok(workspace("at last"));
    assert_eq!(title(&session), "at last");
}

#[test]
fn nobody_is_asked_once_the_last_phone_is_gone() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    watch(&session);
    assert_eq!(title(&session), "one");
    drop(session);
    until("the Mac notices", || !mac.server.devices()[0].connected);
    let asked = mac.host.asked();
    for _ in 0..20 {
        mac.server.changed();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(mac.host.asked(), asked);
}

/// One that takes nothing from the network, and one beside it.
#[test]
fn a_phone_that_is_stuck_holds_up_nobody() {
    let mac = Mac::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    assert!(stuck.ask(r#"{"t":"watch","id":2}"#).ok);
    let session = mac.session(&mac.pair("Phone"));
    watch(&session);
    assert_eq!(title(&session), "one");
    // More than the system keeps for a connection that nobody reads.
    for i in 0..12 {
        let long = format!("{i}{}", "x".repeat(400_000));
        mac.change(&long);
        assert!(title(&session) == long);
    }
    assert!(session.request(Request::NewTab { window: 1 }, LONG).unwrap().ok);
    // Once it reads, it gets what was on its way, and then only the newest.
    let mut got = Vec::new();
    while !got.last().is_some_and(|title: &String| title.starts_with("11")) {
        let message: serde_json::Value = serde_json::from_slice(&stuck.receive().unwrap()).unwrap();
        got.push(message["workspace"]["windows"][0]["tabs"][0]["title"].as_str().unwrap()[..3].to_owned());
    }
    assert!(got.len() < 13, "{got:?}");
}

#[test]
fn a_phone_that_takes_no_replies_is_cut_off() {
    let mac = Mac::new();
    let mut raw = Raw::greeted(&mac, &mac.pair("Phone"));
    *mac.host.refusal.lock().unwrap() = Some("no ".repeat(100_000));
    // Far more than may wait. It is cut off while it still asks.
    let taken = (0..10 * MAX_WAITING).take_while(|_| raw.try_send(r#"{"t":"new_tab","id":2,"window":1}"#)).count();
    until("the Mac cuts it off", || !mac.server.devices()[0].connected);
    let done = mac.host.done.lock().unwrap().len();
    assert!((MAX_WAITING..5 * MAX_WAITING).contains(&done), "{done} done of {taken}");
}

/// The host has a bug, and one phone found it.
#[test]
fn a_panic_of_the_app_ends_one_connection_and_no_more() {
    let mac = Mac::new();
    let phone = mac.pair("Phone");
    let (session, other) = (mac.session(&phone), mac.session(&phone));
    let error = session.request(Request::NewTab { window: PANIC }, LONG);
    assert!(matches!(error, Err(RequestError::Closed(_))), "{error:?}");
    assert!(other.request(Request::NewTab { window: 1 }, LONG).unwrap().ok);
    drop(other);
    until("both are gone", || !mac.server.devices()[0].connected);
}
