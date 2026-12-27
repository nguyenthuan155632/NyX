//! Terminals that change faster than anybody looks, and phones that are slower
//! than that.

use std::time::{Duration, Instant};

use super::mac::{LONG, times, title, until};
use super::raw::Raw;
use super::shell::{BROKEN, MOMENT, Studio, ending, line};
use crate::client::{Held, Outcome};
use crate::delta::{News, news};
use crate::timing::Timing;
use crate::wire::{self, FromMac, Reply};
use crate::{Request, TermScreen, TermStatus};

/// Less than any time that a connection may take, and than `stop` waits.
const PROMPT: Duration = Duration::from_secs(5);

#[test]
fn a_burst_is_looked_at_a_few_times_and_its_end_always_arrives() {
    let frame = Duration::from_millis(40);
    let mac = Studio::with(Timing { frame, ..times() });
    let session = mac.session(&mac.pair("Phone"));
    let started = Instant::now();
    session.term_open(7, LONG).unwrap();
    for i in 0..3000 {
        mac.print(7, &format!("line {i}"));
    }
    mac.follow(&session, 7);
    let most = started.elapsed().as_millis() / frame.as_millis() + 3;
    let looked = mac.shell.looked() as u128;
    assert!((2..=most).contains(&looked), "{looked} times, at most {most}");
    assert_eq!(session.next_event(frame * 3), None);
    assert!(mac.shell.looked() as u128 <= looked + 1);
}

#[test]
fn a_change_that_nobody_sees_costs_nothing() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    let million = |pane| {
        let started = Instant::now();
        (0..1_000_000).for_each(|_| mac.server.term_changed(pane));
        started.elapsed()
    };
    let unseen = million(7);
    session.term_open(8, LONG).unwrap();
    mac.follow(&session, 8);
    until("it was looked at again", || mac.shell.looked() == 2);
    let beside = million(7);
    println!("a million changes: {unseen:?} with no pane open, {beside:?} with another one");
    // A few microseconds each, for a build without optimization on a machine
    // that has other things to do.
    assert!(unseen < PROMPT && beside < PROMPT, "{unseen:?} {beside:?}");
    assert_eq!(mac.shell.looked(), 2);
    // And of one that is seen, the host is asked no more than it should be.
    let seen = million(8);
    assert!((mac.shell.looked() as u128) < seen.as_millis() / 10 + 5);
}

/// Take from `raw` what the Mac sends of pane 7 until it shows `last`.
fn catch_up(raw: &mut Raw, held: &mut Held, last: &TermScreen) -> Vec<bool> {
    let mut whole = Vec::new();
    loop {
        let FromMac::Term { pane: 7, news } = serde_json::from_slice(&raw.receive().unwrap()).unwrap() else { panic!("something else") };
        whole.push(matches!(news, News::Screen(_)));
        let Outcome::Shows(screen) = held.news(7, news) else { panic!("it does not follow") };
        if screen.looks_like(last) {
            return whole;
        }
    }
}

/// It cannot come to this while both ends do as they should.
#[test]
fn a_phone_that_lost_its_place_asks_for_the_whole_screen_by_itself() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.request(Request::Watch, LONG).unwrap().ok);
    title(&session);
    session.term_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    let old = TermScreen { cols: 40, rows: 10, revision: u64::MAX - 1, ..TermScreen::default() };
    let stray = FromMac::Term { pane: 7, news: news(&old, &TermScreen { revision: u64::MAX, ..old.clone() }) };
    assert!(mac.server.shared.peers.watchers()[0].send(wire::bytes(&stray)));
    // Nothing was printed, and still it is shown again.
    mac.follow(&session, 7);
    mac.print(7, "on");
    mac.follow(&session, 7);
}

/// One that takes nothing from the network for a while, and one beside it.
#[test]
fn a_phone_that_falls_behind_goes_on_with_the_newest_screen() {
    let mac = Studio::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    let first: Reply = stuck.ask(r#"{"t":"term_open","id":2,"pane":7}"#);
    let mut held = Held::default();
    held.open(2, 7);
    held.reply(2, &first);
    let session = mac.session(&mac.pair("Phone"));
    session.term_open(7, LONG).unwrap();
    // More than the system keeps for a connection that nobody reads.
    let follow = |rounds: std::ops::Range<usize>| {
        for i in rounds {
            mac.print(7, &format!("{i}{}", "x".repeat(300_000)));
            mac.follow(&session, 7);
        }
    };
    follow(0..25);
    let whole = catch_up(&mut stuck, &mut held, &mac.screen(7));
    assert!(whole.len() < 25, "{} screens", whole.len());
    // It missed more than a screen, so nothing of what it had is left.
    assert_eq!(whole.last(), Some(&true));
    // From there on it is sent only what is new.
    follow(25..26);
    assert_eq!(catch_up(&mut stuck, &mut held, &mac.screen(7)), [false]);
}

#[test]
fn a_screen_too_large_to_send_ends_the_view_and_not_the_connection() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    session.term_open(7, LONG).unwrap();
    mac.print(7, &"x".repeat(5_000_000));
    let (_, pane, status) = ending(&session);
    assert!(pane == 7 && matches!(status, TermStatus::Failed { message } if message.contains("too large")));
    assert!(session.term_open(7, LONG).is_err());
    session.term_open(8, LONG).unwrap();
}

/// The host has a bug, and one pane found it.
#[test]
fn a_panic_of_the_app_ends_one_view_and_no_more() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    session.term_open(BROKEN, LONG).unwrap();
    session.term_open(7, LONG).unwrap();
    mac.print(BROKEN, "boom");
    let (_, pane, status) = ending(&session);
    assert!(pane == BROKEN && matches!(status, TermStatus::Failed { .. }));
    mac.print(7, "fine");
    mac.follow(&session, 7);
}

#[test]
fn an_app_that_hangs_in_a_look_holds_up_no_typing_and_no_stop() {
    let mac = Studio::with(Timing { stop: Duration::from_millis(80), ..times() });
    let session = mac.session(&mac.pair("Phone"));
    session.term_open(7, LONG).unwrap();
    mac.follow(&session, 7);
    until("it was looked at again", || mac.shell.looked() == 2);
    let hold = mac.shell.hold.lock().unwrap();
    mac.print(7, "late");
    until("the app is asked", || mac.shell.looked() == 3);
    session.term_type(7, "x", LONG).unwrap();
    session.term_close(7, LONG).unwrap();
    let started = Instant::now();
    mac.server.stop();
    assert!(started.elapsed() < PROMPT);
    until("the others end", || mac.server.shared.threads.running() == 1);
    drop(hold);
    until("its thread ends too", || mac.server.shared.threads.running() == 0);
    // What the app may still call does no harm.
    mac.server.term_changed(7);
    mac.server.term_gone(7, TermStatus::Closed);
}

/// Opening and closing while the pane goes on: nothing of one view is ever
/// taken for the next.
#[test]
fn a_pane_can_be_opened_and_closed_while_it_changes() {
    let mac = Studio::new();
    let session = mac.session(&mac.pair("Phone"));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..40 {
                session.term_open(7, LONG).unwrap();
                session.next_event(MOMENT);
                session.term_close(7, LONG).unwrap();
                assert_eq!(session.next_event(Duration::ZERO), None);
            }
            session.term_open(7, LONG).unwrap();
        });
        for i in 0..400 {
            mac.print(7, &format!("line {i}"));
            std::thread::sleep(Duration::from_micros(300));
        }
    });
    mac.follow(&session, 7);
    assert_eq!(mac.screen(7).lines.last(), Some(&line("line 399")));
}
