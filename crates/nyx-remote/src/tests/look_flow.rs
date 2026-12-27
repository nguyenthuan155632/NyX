//! Something that is watched: when it is sent, how often the app is asked, and
//! what a slow phone gets.

use std::time::{Duration, Instant};

use super::mac::{LONG, refused, times, until};
use super::raw::Raw;
use super::sights::{BROKEN, Gallery, seen, shot};
use crate::limits::MAX_LOOKS;
use crate::timing::Timing;
use crate::wire::FromMac;
use crate::{Event, LookTarget, Request, Session};

const PAGE: LookTarget = LookTarget { kind: crate::LookKind::Pane, id: 7 };

/// The next picture of the page.
fn next(session: &Session) -> Vec<u8> {
    let (target, data) = seen(session);
    assert_eq!(target, PAGE);
    data.unwrap()
}

#[test]
fn a_picture_comes_now_and_only_when_it_is_another() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let every = mac.timing.look;
    std::thread::sleep(every * 3);
    assert_eq!(mac.sights.looked(), 0, "nobody looks, so nobody asks");
    session.look_watch(PAGE, 800, every, LONG).unwrap();
    assert_eq!(next(&session), b"one");
    let looked = mac.sights.looked();
    until("it is looked at again", || mac.sights.looked() > looked + 3);
    assert_eq!(session.next_event(Duration::ZERO), None, "it looks the same");
    mac.becomes(Ok(shot("two")));
    assert_eq!(next(&session), b"two");
    // Whoever asks again gets it again, in the size that is asked for now.
    session.look_watch(PAGE, 400, every, LONG).unwrap();
    assert_eq!(next(&session), b"two");
    assert_eq!(mac.sights.shots.lock().unwrap().last(), Some(&(PAGE, 400)));
}

#[test]
fn nobody_is_asked_more_often_than_a_phone_may_say() {
    let look = Duration::from_millis(60);
    let mac = Gallery::with(Timing { look, ..times() });
    let session = mac.session(&mac.pair("Phone"));
    let started = Instant::now();
    session.look_watch(PAGE, 800, Duration::ZERO, LONG).unwrap();
    for i in 0..5 {
        mac.becomes(Ok(shot(format!("{i}"))));
        while next(&session) != format!("{i}").as_bytes() {}
        (0..1000).for_each(|_| mac.server.look_changed(PAGE));
    }
    let most = started.elapsed().as_millis() / look.as_millis() + 1;
    let looked = mac.sights.looked() as u128;
    assert!((5..=most).contains(&looked), "{looked} times, at most {most}");
}

#[test]
fn what_the_app_says_changed_does_not_wait_for_its_time() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    session.look_watch(PAGE, 800, LONG * 10, LONG).unwrap();
    assert_eq!(next(&session), b"one");
    mac.becomes(Ok(shot("two")));
    assert_eq!(session.next_event(mac.timing.look * 3), None, "it is not its time yet");
    mac.server.look_changed(LookTarget::pane(8));
    assert_eq!(session.next_event(mac.timing.look * 3), None, "and that is another one");
    mac.server.look_changed(PAGE);
    assert_eq!(next(&session), b"two");
    // Without a word of how often, it is every two seconds.
    let request = Request::LookWatch { target: PAGE, max: 800, every: None };
    assert!(session.request(request, LONG).unwrap().ok);
    assert_eq!(next(&session), b"two");
    assert_eq!(session.next_event(Duration::from_millis(100)), None);
}

#[test]
fn nobody_is_asked_once_nobody_looks() {
    let mac = Gallery::new();
    let phone = mac.pair("Phone");
    let session = mac.session(&phone);
    let every = mac.timing.look;
    let still = || {
        // One may be under way.
        std::thread::sleep(every);
        let looked = mac.sights.looked();
        mac.server.look_changed(PAGE);
        std::thread::sleep(every * 4);
        assert_eq!(mac.sights.looked(), looked);
    };
    session.look_watch(PAGE, 800, every, LONG).unwrap();
    next(&session);
    session.look_unwatch(PAGE, LONG).unwrap();
    still();
    mac.becomes(Ok(shot("two")));
    assert_eq!(session.next_event(every * 3), None);

    session.look_watch(PAGE, 800, every, LONG).unwrap();
    assert_eq!(next(&session), b"two");
    drop(session);
    until("the Mac notices", || !mac.server.devices()[0].connected);
    still();
}

#[test]
fn the_mac_knows_who_looks_at_what() {
    let mac = Gallery::new();
    let (one, two) = (mac.pair("One"), mac.pair("Two"));
    let (first, second) = (mac.session(&one), mac.session(&two));
    assert_eq!(mac.server.looks(), []);
    let screen = LookTarget::screen(1);
    first.look_watch(PAGE, 800, LONG, LONG).unwrap();
    first.look_shot(PAGE, 800, LONG).unwrap();
    next(&first);
    second.look_shot(screen, 800, LONG).unwrap();
    let mut both = [(one.device_id, PAGE), (two.device_id, screen)];
    both.sort();
    assert_eq!(mac.server.looks(), both, "once each");
    // Who went looks no more, and one picture counts for a while.
    drop(second);
    until("the Mac notices", || mac.server.looks() == [(one.device_id, PAGE)]);
    first.look_unwatch(PAGE, LONG).unwrap();
    assert_eq!(mac.server.looks(), [(one.device_id, PAGE)]);
}

#[test]
fn a_phone_that_gets_no_picture_does_not_look() {
    let mac = Gallery::new();
    let phone = mac.pair("One");
    let session = mac.session(&phone);
    mac.becomes(Err("NyX needs Screen Recording permission on this Mac".into()));
    session.look_watch(PAGE, 800, Duration::from_millis(500), LONG).unwrap();
    session.next_event(LONG).unwrap();
    until("it counts no more", || mac.server.looks().is_empty());
    mac.becomes(Ok(shot("two")));
    assert_eq!(next(&session), b"two");
    assert_eq!(mac.server.looks(), [(phone.device_id, PAGE)]);
}

#[test]
fn only_so_much_is_looked_at_at_once() {
    let mac = Gallery::new();
    let phones = [mac.session(&mac.pair("One")), mac.session(&mac.pair("Two")), mac.session(&mac.pair("Three"))];
    let watch = |phone: usize, id: usize| phones[phone].look_watch(LookTarget::pane(id as u64), 800, LONG, LONG);
    (0..MAX_LOOKS).for_each(|id| watch(0, id).unwrap());
    assert!(refused(watch(0, 9)).contains("only 2 things"));
    (0..MAX_LOOKS).for_each(|id| watch(1, 2 + id).unwrap());
    assert!(refused(watch(2, 9)).contains("4 things already"));
    watch(2, 0).unwrap();
    phones[1].look_unwatch(LookTarget::pane(2), LONG).unwrap();
    watch(2, 9).unwrap();
}

/// One that takes nothing from the network for a while, and one beside it.
#[test]
fn a_slow_phone_gets_the_newest_and_no_line_of_old_ones() {
    let mac = Gallery::new();
    let mut stuck = Raw::greeted(&mac, &mac.pair("Stuck"));
    assert!(stuck.ask(r#"{"t":"look_watch","id":2,"target":{"type":"pane","id":7},"max":800,"every":1}"#).ok);
    let session = mac.session(&mac.pair("Phone"));
    session.look_watch(PAGE, 800, Duration::ZERO, LONG).unwrap();
    next(&session);
    const CHANGES: u8 = 14;
    for i in 1..=CHANGES {
        mac.becomes(Ok(shot(vec![i; 1_000_000])));
        while next(&session) != [i; 1_000_000] {}
    }
    let mut taken = 0;
    loop {
        taken += 1;
        let FromMac::Look { target: PAGE, shot } = serde_json::from_slice(&stuck.receive().unwrap()).unwrap() else { panic!("something else") };
        if shot.data[0] == CHANGES {
            break;
        }
    }
    assert!(taken < CHANGES, "{taken} pictures");
}

/// The host has a bug, and one target found it.
#[test]
fn a_panic_of_the_app_is_a_picture_that_failed() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let broken = LookTarget::pane(BROKEN);
    session.look_watch(broken, 800, LONG, LONG).unwrap();
    assert_eq!(seen(&session), (broken, Err("NyX could not take the picture".into())));
    assert!(refused(session.look_shot(broken, 800, LONG)).contains("went wrong"));
    session.look_watch(PAGE, 800, LONG, LONG).unwrap();
    assert_eq!(next(&session), b"one");
}

#[test]
fn an_app_that_hangs_in_a_shot_holds_up_nothing_else() {
    let mac = Gallery::with(Timing { stop: Duration::from_millis(80), ..times() });
    let session = mac.session(&mac.pair("Phone"));
    let hold = mac.sights.hold.lock().unwrap();
    session.look_watch(PAGE, 800, mac.timing.look, LONG).unwrap();
    until("the app is asked", || mac.sights.looked() == 1);
    let shot = session.send(Request::LookShot { target: PAGE, max: 800 }).unwrap();
    until("the app is asked", || mac.sights.looked() == 2);
    assert!(session.request(Request::NewTab { window: 1 }, LONG).unwrap().ok);
    // What was under way when it was closed is not shown.
    session.look_unwatch(PAGE, LONG).unwrap();
    drop(hold);
    assert!(shot.wait(LONG).unwrap().ok);
    assert_eq!(session.next_event(mac.timing.look * 3), None);

    let hold = mac.sights.hold.lock().unwrap();
    session.look_watch(PAGE, 800, mac.timing.look, LONG).unwrap();
    until("the app is asked", || mac.sights.looked() == 3);
    mac.server.stop();
    until("the others end", || mac.server.shared.threads.running() == 1);
    drop(hold);
    until("its thread ends too", || mac.server.shared.threads.running() == 0);
    mac.server.look_changed(PAGE);
    assert!(matches!(session.next_event(LONG), Some(Event::Closed { .. })));
}
