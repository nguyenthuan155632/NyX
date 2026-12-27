//! A phone that does something to a window or a screen: how that is written, and
//! what of it reaches the app.

use std::time::{Duration, Instant};

use super::agent_wire::{both, requests};
use super::mac::{LONG, refused};
use super::sights::Gallery;
use crate::limits::{MAX_ACTS, MAX_CLICKS, MAX_DRAG};
use crate::look_hand::Pace;
use crate::wire;
use crate::{LookAct, LookButton, LookKey, LookMods, LookOffer, LookPlace, LookTarget, Request};

const SCREEN: LookTarget = LookTarget { kind: crate::LookKind::Screen, id: 2 };
const SHIFT_CMD: LookMods = LookMods { cmd: true, shift: true, ..LookMods::NONE };
const MIDDLE: LookPlace = LookPlace { x: 0.5, y: 0.5 };

#[test]
fn what_a_hand_does_is_written_as_the_document_says() {
    let place = |x, y| LookPlace { x, y };
    requests(vec![
        (
            Request::LookPress { target: SCREEN, x: 0.5, y: 0.25, button: LookButton::Right, count: 2, mods: SHIFT_CMD },
            r#"{"id":4,"t":"look_press","target":{"type":"screen","id":2},"x":0.5,"y":0.25,"button":"right","count":2,"mods":["cmd","shift"]}"#,
        ),
        (
            Request::LookDrag { target: SCREEN, from: place(0.1, 0.2), to: place(0.3, 0.4), ms: 400 },
            r#"{"id":4,"t":"look_drag","target":{"type":"screen","id":2},"from":{"x":0.1,"y":0.2},"to":{"x":0.3,"y":0.4},"ms":400}"#,
        ),
        (Request::LookMove { target: SCREEN, x: 0.5, y: 0.5 }, r#"{"id":4,"t":"look_move","target":{"type":"screen","id":2},"x":0.5,"y":0.5}"#),
        (
            Request::LookTap { target: SCREEN, x: 0.5, y: 0.5, mods: LookMods { opt: true, ctrl: true, ..LookMods::NONE } },
            r#"{"id":4,"t":"look_tap","target":{"type":"screen","id":2},"x":0.5,"y":0.5,"mods":["opt","ctrl"]}"#,
        ),
        (
            Request::LookKey { target: SCREEN, key: LookKey::Tab, mods: LookMods { cmd: true, ..LookMods::NONE } },
            r#"{"id":4,"t":"look_key","target":{"type":"screen","id":2},"key":"Tab","mods":["cmd"]}"#,
        ),
        (Request::LookKey { target: SCREEN, key: LookKey::Character('c'), mods: LookMods::NONE }, r#"{"id":4,"t":"look_key","target":{"type":"screen","id":2},"key":"c"}"#),
    ]);
    both(vec![LookButton::Left, LookButton::Right, LookButton::Middle], r#"["left","right","middle"]"#);
    use crate::TermKey::*;
    both(
        vec![Enter, Esc, Tab, Backspace, Delete, Up, Home, End, PageUp, PageDown, Function(1), Function(12)],
        r#"["Enter","Esc","Tab","Backspace","Delete","Up","Home","End","PageUp","PageDown","F1","F12"]"#,
    );
    let read = |text: &str| wire::read_call(format!(r#"{{"id":4,"t":{text}}}"#).as_bytes()).unwrap().1;
    assert_eq!(read(r#""look_key","target":{"type":"screen","id":2},"key":"Space""#), Ok(Request::LookKey { target: SCREEN, key: Character(' '), mods: LookMods::NONE }));
    // A click is with the left button, once, when nothing else is said.
    let plain = Request::LookPress { target: SCREEN, x: 0.0, y: 1.0, button: LookButton::Left, count: 1, mods: LookMods::NONE };
    assert_eq!(read(r#""look_press","target":{"type":"screen","id":2},"x":0,"y":1"#), Ok(plain));
    for odd in [r#""mods":["hyper"]"#, r#""button":"fourth""#, r#""count":-1"#] {
        let why = read(&format!(r#""look_press","target":{{"type":"screen","id":2}},"x":0,"y":1,{odd}"#)).unwrap_err();
        assert!(why.contains("is not as it should be"), "{odd}: {why}");
    }
}

#[test]
fn only_the_phone_that_may_does_something_and_only_what_is_right() {
    let mac = Gallery::new();
    let (one, other) = (mac.pair("One"), mac.pair("Other"));
    *mac.sights.lets.lock().unwrap() = Some(one.device_id);
    *mac.sights.offers.lock().unwrap() = vec![LookOffer::Screen { id: 2, name: "Desk".into(), width: 1920, height: 1080, acts: false }];
    let (mine, theirs) = (mac.session(&one), mac.session(&other));
    let acts = |session: &crate::Session| matches!(session.look_targets(LONG).unwrap()[..], [LookOffer::Screen { acts: true, .. }]);
    assert!(acts(&mine) && !acts(&theirs));

    let press = |count| mine.look_press(SCREEN, MIDDLE, LookButton::Right, count, SHIFT_CMD, LONG);
    press(MAX_CLICKS).unwrap();
    mine.look_drag(SCREEN, MIDDLE, LookPlace { x: 1.0, y: 0.0 }, Duration::from_millis(300), LONG).unwrap();
    mine.look_move(SCREEN, MIDDLE, LONG).unwrap();
    mine.look_key_with(SCREEN, LookKey::Tab, SHIFT_CMD, LONG).unwrap();
    let done = [
        LookAct::Press { x: 0.5, y: 0.5, button: LookButton::Right, count: MAX_CLICKS, mods: SHIFT_CMD },
        LookAct::Drag { from: MIDDLE, to: LookPlace { x: 1.0, y: 0.0 }, ms: 300 },
        LookAct::Move { x: 0.5, y: 0.5 },
        LookAct::Key(LookKey::Tab, SHIFT_CMD),
    ];
    assert_eq!(*mac.sights.acts.lock().unwrap(), done.clone().map(|act| (SCREEN, act)));
    assert_eq!(refused(theirs.look_move(SCREEN, MIDDLE, LONG)), "a window can only be looked at");

    for count in [0, MAX_CLICKS + 1] {
        assert!(refused(press(count)).contains("times in a row"));
    }
    let far = LookPlace { x: 0.5, y: 1.1 };
    let drag = |from, to, ms| refused(mine.look_drag(SCREEN, from, to, Duration::from_millis(ms), LONG));
    assert!(drag(far, MIDDLE, 9).contains("from 0 to 1") && drag(MIDDLE, far, 9).contains("from 0 to 1"));
    assert!(drag(MIDDLE, MIDDLE, u64::from(MAX_DRAG) + 1).contains("5000 milliseconds at most"));
    assert!(refused(mine.look_move(SCREEN, far, LONG)).contains("from 0 to 1"));
    assert_eq!(mac.sights.acts.lock().unwrap().len(), done.len(), "none of these reached the app");
}

#[test]
fn too_much_at_once_is_refused_and_a_page_is_not_counted() {
    let mac = Gallery::new();
    let phone = mac.pair("Phone");
    *mac.sights.lets.lock().unwrap() = Some(phone.device_id);
    let session = mac.session(&phone);
    // Only so many requests wait to be sent at once.
    let burst = |request: &Request| -> Vec<Option<String>> {
        let sent: Vec<_> = (0..MAX_ACTS / 2).map(|_| session.send(request.clone()).unwrap()).collect();
        sent.into_iter().map(|sent| sent.wait(LONG).unwrap().outcome().err()).collect()
    };
    let moves: Vec<_> = (0..4).flat_map(|_| burst(&Request::LookMove { target: SCREEN, x: 0.5, y: 0.5 })).collect();
    assert!(moves[..MAX_ACTS].iter().all(Option::is_none));
    assert_eq!(moves[MAX_ACTS..].iter().flatten().next().map(String::as_str), Some("that is too much at once: 60 things can be done in a second"));
    let page = Request::LookScroll { target: LookTarget::pane(7), dx: 0.0, dy: 0.1 };
    assert!((0..4).flat_map(|_| burst(&page)).all(|error| error.is_none()));
}

#[test]
fn there_is_room_again_a_second_later() {
    let (mut pace, now) = (Pace::default(), Instant::now());
    let at = |ms| now + Duration::from_millis(ms);
    assert!((0..MAX_ACTS as u64).all(|ms| pace.takes(at(ms))));
    assert!(!pace.takes(at(500)) && !pace.takes(at(999)));
    assert!(pace.takes(at(1000)) && !pace.takes(at(1000)), "the first of them is over, and no other");
}
