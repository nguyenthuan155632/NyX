//! A phone that has terminals of the Mac open.

use super::mac::{LONG, Mac, refused, until};
use super::raw::Raw;
use super::shell::{MOMENT, Studio, ending, line};
use crate::limits::{MAX_HISTORY, MAX_PASTED, MAX_SIDE, MAX_TERMS, MAX_TYPED};
use crate::{CloseAnswer, Closing, Event, Request, Session, TermKey, TermStatus, feature};

fn open(session: &Session, pane: u64) {
    session.term_open(pane, LONG).unwrap();
}

#[test]
fn a_pane_that_is_opened_shows_what_is_there_and_what_comes() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::TERM));
    mac.print(7, "hello");
    assert_eq!(mac.shell.looked(), 0, "nobody has it open");

    let first = session.term_open(7, LONG).unwrap();
    assert!(first.looks_like(&mac.screen(7)));
    assert_eq!(first.lines, [line("hello")]);
    // It comes as an event too, for whoever only draws.
    assert_eq!(session.next_event(LONG), Some(Event::Term { pane: 7, screen: first.clone() }));
    for i in 0..25 {
        mac.print(7, &format!("line {i}"));
        mac.follow(&session, 7);
    }
    assert_eq!(mac.screen(7).top, 16);

    // Again, and all of it is there again, with a later number.
    let again = session.term_open(7, LONG).unwrap();
    assert!(again.looks_like(&mac.screen(7)) && again.revision > first.revision);
    mac.follow(&session, 7);
    mac.print(7, "more");
    mac.follow(&session, 7);
    assert_eq!(session.next_event(MOMENT), None);
}

/// On the wire: one row for one row.
#[test]
fn only_what_changed_is_on_its_way() {
    let mac = Studio::new();
    for i in 0..10 {
        mac.print(7, &format!("line {i}"));
    }
    let mut raw = Raw::greeted(&mac, &mac.pair("Phone"));
    let screen = raw.ask(r#"{"t":"term_open","id":2,"pane":7}"#).result.unwrap();
    assert_eq!((&screen["top"], screen["lines"].as_array().unwrap().len()), (&0.into(), 10));
    mac.print(7, "one more");
    let push: serde_json::Value = serde_json::from_slice(&raw.receive().unwrap()).unwrap();
    let delta = &push["delta"];
    assert_eq!((&push["t"], &push["pane"], &delta["base"], &delta["scroll"]), (&"term".into(), &7.into(), &screen["revision"], &1.into()));
    assert_eq!(delta["lines"], serde_json::json!([{"row": 9, "line": {"runs": [{"text": "one more"}]}}]));
}

#[test]
fn two_phones_with_one_pane_each_get_what_is_new_to_them() {
    let mac = Studio::new();
    let (one, two) = (mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")));
    open(&one, 7);
    for i in 0..5 {
        mac.print(7, &format!("early {i}"));
        mac.follow(&one, 7);
    }
    open(&two, 7);
    for i in 0..20 {
        mac.print(7, &format!("late {i}"));
        if i % 3 == 0 {
            mac.follow(&two, 7);
        }
    }
    mac.follow(&one, 7);
    mac.follow(&two, 7);
    // One that closes it takes it from nobody else.
    one.term_close(7, LONG).unwrap();
    mac.print(7, "after");
    mac.follow(&two, 7);
    assert_eq!(one.next_event(MOMENT), None);
}

#[test]
fn a_phone_has_several_panes_open_but_not_any_number() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    let most = MAX_TERMS as u64;
    (1..=most).for_each(|pane| open(&session, pane));
    assert!(refused(session.term_open(most + 1, LONG)).contains("8 panes"));
    open(&session, 1);
    while session.next_event(MOMENT).is_some() {}
    for pane in [3, 8] {
        mac.print(pane, "here");
        mac.follow(&session, pane);
    }
    session.term_close(3, LONG).unwrap();
    session.term_close(3, LONG).unwrap();
    open(&session, most + 1);
    mac.follow(&session, most + 1);
}

#[test]
fn history_is_read_by_the_numbers_of_the_lines() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    let printed: Vec<String> = (0..2000).map(|i| format!("line {i}")).collect();
    {
        let mut panes = mac.shell.panes.lock().unwrap();
        let pane = panes.get_mut(&7).unwrap();
        (pane.lines, pane.oldest) = (printed, 1000);
    }
    let read = |before, count| session.term_history(7, before, count, LONG).unwrap();
    let part = read(1990, 3);
    assert_eq!((part.first, part.lines), (1987, vec![line("line 1987"), line("line 1988"), line("line 1989")]));
    let end = read(1002, 100);
    assert_eq!((end.first, end.lines.len()), (1000, 2));
    assert_eq!(read(1000, 100).lines, []);
    let most = read(1990, u32::MAX);
    assert_eq!((most.first, most.lines.len()), (1990 - u64::from(MAX_HISTORY), MAX_HISTORY as usize));
    assert_eq!(refused(session.term_history(99, 5, 5, LONG)), "there is no such pane");

    // Lines too long for one reply: the last of them, with their numbers.
    mac.shell.panes.lock().unwrap().get_mut(&7).unwrap().lines[1980..1990].fill("\u{1b}".repeat(150_000));
    let long = read(1990, 100);
    assert_eq!((long.first, long.lines.len()), (1987, 3));
}

#[test]
fn what_a_phone_does_reaches_the_app() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    session.term_type(7, "ls -l é", LONG).unwrap();
    session.term_key(7, TermKey::Enter, false, false, false, LONG).unwrap();
    session.term_key(7, TermKey::Character('c'), true, false, true, LONG).unwrap();
    session.term_paste(7, "a\nb", LONG).unwrap();
    session.pane_split(7, true, LONG).unwrap();
    session.pane_split(7, false, LONG).unwrap();
    session.term_resize(7, 50, 20, LONG).unwrap();
    let vim = CloseAnswer::Running { command: Some("vim".into()) };
    *mac.shell.runs.lock().unwrap() = Some(vim.clone());
    assert_eq!(session.pane_close(7, false, LONG), Ok(vim));
    assert_eq!(session.pane_close(7, true, LONG), Ok(CloseAnswer::Closed));
    let now = Closing { answer: CloseAnswer::Running { command: Some("vim".into()) }, listed: Some("now".into()) };
    assert_eq!(session.pane_close_listed(7, None, LONG), Ok(now.clone()));
    assert_eq!(session.pane_close_listed(7, Some("before"), LONG), Ok(now));
    assert_eq!(session.pane_close_listed(7, Some("now"), LONG), Ok(CloseAnswer::Closed.into()));
    let expected = [
        "Type(\"ls -l é\") into 7",
        "Key { key: Enter, ctrl: false, alt: false, shift: false } into 7",
        "Key { key: Character('c'), ctrl: true, alt: false, shift: true } into 7",
        "Paste(\"a\\nb\") into 7",
        "split 7 right",
        "split 7 below",
        "7 is 50 by 20",
        "close 7 false",
        "close 7 true",
        "close 7 false",
        "close 7 true as before",
        "close 7 true as now",
    ];
    assert_eq!(*mac.host.done.lock().unwrap(), expected);

    *mac.host.refusal.lock().unwrap() = Some("not now".into());
    assert_eq!(refused(session.term_type(7, "x", LONG)), "not now");
    assert_eq!(refused(session.term_key(7, TermKey::Up, false, false, false, LONG)), "not now");
    assert_eq!(refused(session.term_paste(7, "x", LONG)), "not now");
    assert_eq!(refused(session.term_resize(7, 1, 1, LONG)), "not now");
    assert_eq!(refused(session.pane_split(7, true, LONG)), "not now");
    assert_eq!(refused(session.pane_close(7, true, LONG)), "not now");
}

#[test]
fn what_is_too_much_is_refused_and_the_connection_stays() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    session.term_type(7, &"x".repeat(MAX_TYPED), LONG).unwrap();
    session.term_paste(7, &"x".repeat(MAX_PASTED), LONG).unwrap();
    let done = mac.host.done.lock().unwrap().len();
    assert!(refused(session.term_type(7, &"x".repeat(MAX_TYPED + 1), LONG)).contains("too long"));
    assert!(refused(session.term_paste(7, &"x".repeat(MAX_PASTED + 1), LONG)).contains("too long"));
    for (cols, rows) in [(0, 24), (80, 0), (MAX_SIDE + 1, 24), (80, u32::MAX)] {
        assert!(refused(session.term_resize(7, cols, rows, LONG)).contains("columns"));
    }
    assert_eq!(mac.host.done.lock().unwrap().len(), done, "the app hears of none");
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn another_size_shows() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    (0..15).for_each(|i| mac.print(7, &format!("line {i}")));
    open(&session, 7);
    for (cols, rows) in [(30, 12), (30, 5), (90, 5)] {
        session.term_resize(7, cols, rows, LONG).unwrap();
        mac.server.term_changed(7);
        mac.follow(&session, 7);
    }
}

#[test]
fn a_pane_that_is_over_says_so_after_its_last_screen() {
    let mac = Studio::new();
    let sessions = [mac.session(&mac.pair("One")), mac.session(&mac.pair("Two"))];
    for session in &sessions {
        open(session, 7);
        open(session, 8);
    }
    // One whose last words can still be read.
    mac.print(7, "bye");
    let status = TermStatus::Failed { message: "zsh: exit 1".into() };
    mac.server.term_gone(7, status.clone());
    for session in &sessions {
        let (screens, pane, why) = ending(session);
        assert_eq!((pane, why), (7, status.clone()));
        assert!(screens.iter().any(|screen| screen.looks_like(&mac.screen(7))));
    }
    // One that is gone, as the server hears of it, or finds out.
    mac.shell.panes.lock().unwrap().remove(&8);
    mac.server.term_changed(8);
    mac.server.term_gone(8, TermStatus::Closed);
    for session in &sessions {
        let (_, pane, why) = ending(session);
        assert_eq!((pane, why), (8, TermStatus::Closed));
        assert_eq!(session.next_event(MOMENT), None);
    }
    let looked = mac.shell.looked();
    mac.server.term_changed(7);
    mac.server.term_changed(8);
    mac.server.term_gone(7, TermStatus::Closed);
    assert_eq!(sessions[0].next_event(MOMENT), None);
    assert_eq!(mac.shell.looked(), looked, "nobody has it open");
    assert_eq!(refused(sessions[0].term_open(8, LONG)), "there is no such pane");
    open(&sessions[0], 7);
}

#[test]
fn nobody_is_asked_once_the_phone_is_gone() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    open(&session, 7);
    open(&session, 8);
    drop(session);
    until("the Mac notices", || !mac.server.devices()[0].connected);
    until("no look is under way", || {
        let looked = mac.shell.looked();
        std::thread::sleep(MOMENT / 3);
        mac.shell.looked() == looked
    });
    let looked = mac.shell.looked();
    for i in 0..20 {
        mac.print(7, &format!("{i}"));
        std::thread::sleep(MOMENT / 30);
    }
    assert_eq!(mac.shell.looked(), looked);
}

#[test]
fn an_app_without_terminals_says_that_it_has_none() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(!session.welcome().has(feature::TERM));
    let no = "this NyX does not show terminals";
    assert_eq!(refused(session.term_open(7, LONG)), no);
    assert_eq!(refused(session.term_history(7, 1, 1, LONG)), no);
    assert_eq!(refused(session.term_type(7, "x", LONG)), no);
    assert_eq!(refused(session.term_resize(7, 80, 24, LONG)), no);
    assert_eq!(refused(session.pane_split(7, true, LONG)), no);
    assert_eq!(refused(session.pane_close(7, true, LONG)), no);
    mac.server.term_changed(7);
    assert_eq!(session.next_event(MOMENT), None);
}
