//! A phone that looks at the Mac, and does something to a page.

use super::mac::{LONG, Mac, refused};
use super::pictures::PNG;
use super::sights::{Gallery, seen, shot};
use crate::limits::{MAX_LINE, MAX_OFFERS, MAX_PICTURE, MAX_PICTURE_SIDE, MAX_SCROLL, MAX_TYPED};
use crate::{LookAct, LookKey, LookMods, LookNav, LookOffer, LookTarget, Request, feature};

const PERMISSION: &str = "NyX needs Screen Recording permission on this Mac";
const PAGE: LookTarget = LookTarget { kind: crate::LookKind::Pane, id: 7 };

#[test]
fn a_phone_sees_what_there_is_and_takes_a_shot() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(session.welcome().has(feature::LOOK));
    let offers = vec![LookOffer::Pane { id: 7, title: "Shop".into(), kind: "web".into(), url: Some("https://shop.test/".into()) }, LookOffer::Screen { id: 1, name: "Built-in".into(), width: 3024, height: 1964, acts: false }];
    *mac.sights.offers.lock().unwrap() = offers.clone();
    assert_eq!(session.look_targets(LONG).unwrap(), offers);
    mac.becomes(Ok(shot(PNG)));
    let got = session.look_shot(LookTarget::screen(1), 1600, LONG).unwrap();
    assert!(got.shows(&shot(PNG)) && got.taken > shot(PNG).taken);
    assert_eq!(*mac.sights.shots.lock().unwrap(), [(LookTarget::screen(1), 1600)]);

    mac.becomes(Err(PERMISSION.into()));
    assert_eq!(refused(session.look_shot(LookTarget::screen(1), 1600, LONG)), PERMISSION);
    mac.becomes(Ok(shot(vec![7; MAX_PICTURE])));
    assert_eq!(session.look_shot(PAGE, 1600, LONG).unwrap().data.len(), MAX_PICTURE);
    mac.becomes(Ok(shot(vec![7; MAX_PICTURE + 1])));
    assert!(refused(session.look_shot(PAGE, 1600, LONG)).contains("2359296 at most"));
    let looked = mac.sights.looked();
    for max in [0, MAX_PICTURE_SIDE + 1] {
        assert!(refused(session.look_shot(PAGE, max, LONG)).contains("from 1 to"));
    }
    assert_eq!(mac.sights.looked(), looked);

    let long = LookOffer::Window { id: 1, title: "x".repeat(MAX_LINE + 1), acts: false };
    *mac.sights.offers.lock().unwrap() = vec![long; MAX_OFFERS + 1];
    let offers = session.look_targets(LONG).unwrap();
    assert!(offers.len() == MAX_OFFERS && matches!(&offers[0], LookOffer::Window { title, .. } if title.len() <= MAX_LINE));
    let far = LookOffer::Pane { id: 7, title: "Shop".into(), kind: "web".into(), url: Some("x".repeat(MAX_LINE + 1)) };
    *mac.sights.offers.lock().unwrap() = vec![far];
    assert!(matches!(&session.look_targets(LONG).unwrap()[..], [LookOffer::Pane { url: Some(url), .. }] if url.len() <= MAX_LINE));
}

#[test]
fn what_a_phone_does_to_a_page_reaches_the_app() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    let all = |target| {
        [
            session.look_tap(target, 0.0, 1.0, LONG),
            session.look_scroll(target, 0.0, -0.5, LONG),
            session.look_text(target, "sam", LONG),
            session.look_key(target, LookKey::Enter, LONG),
            session.look_nav(target, LookNav::Reload, LONG),
        ]
    };
    assert!(all(PAGE).iter().all(Result::is_ok));
    let acts = [LookAct::Tap { x: 0.0, y: 1.0, mods: LookMods::NONE }, LookAct::Scroll { dx: 0.0, dy: -0.5 }, LookAct::Text("sam".into()), LookAct::Key(LookKey::Enter, LookMods::NONE), LookAct::Nav(LookNav::Reload)];
    assert_eq!(*mac.sights.acts.lock().unwrap(), acts.map(|act| (PAGE, act)));
    // The app says what is only to look at.
    assert!(all(LookTarget::window(1)).into_iter().all(|outcome| refused(outcome) == "a window can only be looked at"));

    let done = mac.host.done.lock().unwrap().len();
    for (x, y) in [(-0.01, 0.5), (0.5, 1.01), (1e300, 0.0)] {
        assert!(refused(session.look_tap(PAGE, x, y, LONG)).contains("from 0 to 1"));
    }
    for (dx, dy) in [(MAX_SCROLL + 0.1, 0.0), (0.0, -1e300)] {
        assert!(refused(session.look_scroll(PAGE, dx, dy, LONG)).contains("scrolled"));
    }
    assert!(refused(session.look_text(PAGE, &"x".repeat(MAX_TYPED + 1), LONG)).contains("too long"));
    // No number at all, which JSON has no way to write.
    assert!(refused(session.look_tap(PAGE, f64::NAN, 0.5, LONG)).contains("not as it should be"));
    assert_eq!(mac.host.done.lock().unwrap().len(), done, "none of these reached the app");
    assert!(session.request(Request::Ping, LONG).unwrap().ok);
}

#[test]
fn why_nothing_can_be_seen_reaches_who_watches() {
    let mac = Gallery::new();
    let session = mac.session(&mac.pair("Phone"));
    mac.becomes(Err(PERMISSION.into()));
    let every = mac.timing.look;
    session.look_watch(LookTarget::screen(1), 800, every, LONG).unwrap();
    assert_eq!(seen(&session), (LookTarget::screen(1), Err(PERMISSION.into())));
    // Said once, tried again, and good again when it is.
    assert_eq!(session.next_event(every * 4), None);
    mac.becomes(Ok(shot("one")));
    assert_eq!(seen(&session), (LookTarget::screen(1), Ok(b"one".into())));
    mac.becomes(Ok(shot(vec![7; MAX_PICTURE + 1])));
    assert!(seen(&session).1.unwrap_err().contains("too large"));
    mac.becomes(Ok(shot("one")));
    assert_eq!(seen(&session).1, Ok(b"one".into()), "the phone has the error, so it needs it again");
}

#[test]
fn an_app_that_cannot_be_looked_at_says_so() {
    let mac = Mac::new();
    let session = mac.session(&mac.pair("Phone"));
    assert!(!session.welcome().has(feature::LOOK));
    let refusals = [
        refused(session.look_targets(LONG)),
        refused(session.look_shot(PAGE, 800, LONG)),
        refused(session.look_watch(PAGE, 800, mac.timing.look, LONG)),
        refused(session.look_tap(PAGE, 0.5, 0.5, LONG)),
        refused(session.look_scroll(PAGE, 0.0, 0.5, LONG)),
        refused(session.look_text(PAGE, "x", LONG)),
        refused(session.look_key(PAGE, LookKey::Tab, LONG)),
        refused(session.look_nav(PAGE, LookNav::Back, LONG)),
    ];
    assert!(refusals.iter().all(|why| why == "this NyX does not show pictures of the Mac"), "{refusals:?}");
    mac.server.look_changed(PAGE);
    assert_eq!(session.next_event(mac.timing.look * 3), None);
}
