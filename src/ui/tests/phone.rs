//! The panel that pairs a phone.

use std::sync::Arc;

use super::*;
use crate::remote::panel::{Code, Deed, Panel, Phone, Shown, Sights, Status, Talk};
use crate::remote::qr::Qr;
use crate::remote::tests::phone as device;

fn phones(n: usize) -> Vec<Phone> {
    let of = |i: usize| Phone { id: device(&format!("a{i:x}"), "").id, name: format!("Phone {i} with a rather long name for a phone"), connected: i == 0, seen: "Last here 2h ago".into() };
    (0..n).map(of).collect()
}

fn on(n: usize) -> Shown {
    let qr = Qr::of("nyx://pair?h=studio.tail1234.ts.net,100.101.102.103&p=47600&c=ABC234&n=Studio").map(Arc::new);
    let code = Some(Code { text: "ABC 234".into(), left: 102, qr });
    Shown { status: Status::On, code, paused: None, place: "studio.tail1234.ts.net".into(), phones: phones(n), talk: Some(Talk { pane: 7, name: Some("Claude"), kept: false }), sights: Sights { pages: true, screen: false, pictures: true, control: false }, controls: None, said: None }
}

fn drawn(panel: Panel, shown: Shown, (w, h, s): (f32, f32, f32)) -> Layout {
    let (t, status) = (tabs(3), StatusInfo::default());
    let mut st = state(w * s, h * s, &t, &status);
    st.scale = s;
    let both = (panel, shown);
    st.phone = Some(&both);
    build(&st, &mut Fake)
}

fn texts(l: &Layout) -> Vec<String> {
    labels(&l.over).iter().map(|l| l.text.clone()).collect()
}

fn has(l: &Layout, deed: Deed) -> bool {
    l.hits.iter().any(|(_, hit)| *hit == Hit::PhoneDo(deed))
}

#[test]
fn it_shows_the_code_its_time_and_the_phones() {
    let l = drawn(Panel::open(), on(2), (1200.0, 800.0, 2.0));
    let texts = texts(&l);
    for text in ["ABC 234", "Good for 1:42", "Address: studio.tail1234.ts.net", "PAIRED PHONES", "Last here 2h ago"] {
        assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
    }
    assert!(phones(2).iter().all(|phone| has(&l, Deed::Remove(phone.id))) && has(&l, Deed::TurnOff) && has(&l, Deed::CopyLink));
    let none = drawn(Panel::open(), on(0), (1200.0, 800.0, 2.0));
    assert!(self::texts(&none).iter().any(|t| t == "No phone is paired yet."));
}

#[test]
fn a_pairing_that_is_paused_says_so_and_offers_no_code() {
    let paused = crate::remote::panel::paused(std::time::Duration::from_secs(500));
    for size in [(1200.0, 800.0, 2.0), (360.0, 300.0, 2.0)] {
        let l = drawn(Panel::open(), Shown { code: None, paused: Some(paused.clone()), ..on(1) }, size);
        let texts = texts(&l);
        assert!(texts.join(" ").contains("paused for about 9 minutes after too many wrong codes"), "{texts:?}");
        assert!(!texts.iter().any(|t| t.starts_with("Good for")) && !has(&l, Deed::CopyLink));
        assert!(has(&l, Deed::Remove(phones(1)[0].id)));
    }
}

#[test]
fn the_squares_of_the_qr_code_are_whole_pixels_on_white() {
    for scale in [1.0, 2.0] {
        let shown = on(0);
        let qr = shown.code.as_ref().and_then(|code| code.qr.clone()).unwrap();
        let l = drawn(Panel::open(), shown, (1200.0, 800.0, scale));
        let quads = || l.over.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None });
        let white = quads().find(|q| q.fill == [1.0; 4]).unwrap().rect;
        let dark: Vec<Rect> = quads().filter(|q| q.fill == rgb(0x000000, 1.0)).map(|q| q.rect).collect();
        assert_eq!(dark.len(), qr.runs.len());
        let one = dark[0].h;
        assert!(one >= 3.0 * scale, "{one} is too small to scan");
        for r in dark {
            assert!([r.x, r.y, r.w, r.h].iter().all(|v| v.fract() == 0.0), "{r:?}");
            assert!(r.x - white.x >= 4.0 * one && r.y - white.y >= 4.0 * one, "no white around it: {r:?}");
            assert!(white.x + white.w - r.x - r.w >= 4.0 * one - 1.0 && white.y + white.h - r.y - r.h >= 4.0 * one - 1.0, "{r:?}");
        }
    }
}

#[test]
fn the_pane_of_an_agent_can_be_kept_on_the_mac() {
    let with = |talk| drawn(Panel::open(), Shown { talk, ..on(1) }, (1200.0, 800.0, 2.0));
    let talk = |kept| Some(Talk { pane: 7, name: Some("Codex"), kept });
    let shared = with(talk(false));
    assert!(has(&shared, Deed::Hide(7)) && texts(&shared).iter().any(|t| t == "Codex in this pane"));
    let kept = with(talk(true));
    assert!(has(&kept, Deed::Show(7)) && !has(&kept, Deed::Hide(7)));
    assert!(texts(&kept).iter().any(|t| t == "Kept on the Mac: phones do not see it"));
    // Its agent ended: it can still be undone.
    let left = with(Some(Talk { pane: 7, name: None, kept: true }));
    assert!(has(&left, Deed::Show(7)) && texts(&left).iter().any(|t| t == "This pane"));
    assert!(!has(&with(None), Deed::Hide(7)));
}

#[test]
fn what_phones_may_look_at_and_send_is_switched_there() {
    let with = |sights| drawn(Panel::open(), Shown { sights, ..on(1) }, (1200.0, 900.0, 2.0));
    let l = with(Sights { pages: true, screen: false, pictures: true, control: false });
    assert!(has(&l, Deed::Pages(false)) && has(&l, Deed::Screen(true)) && has(&l, Deed::Pictures(false)));
    assert!(texts(&l).iter().any(|t| t == "Let phones see the whole screen"));
    let l = with(Sights { pages: false, screen: true, pictures: false, control: false });
    assert!(has(&l, Deed::Pages(true)) && has(&l, Deed::Screen(false)) && has(&l, Deed::Pictures(true)));
    // Nothing to say of it while no phone can come.
    let off = drawn(Panel::open(), Shown::default(), (1200.0, 900.0, 2.0));
    assert!(!has(&off, Deed::Screen(true)));
}

#[test]
fn control_has_a_switch_of_its_own_and_says_who_has_it() {
    let sights = |control| Sights { pages: true, screen: true, pictures: true, control };
    let with = |control, controls: Option<&str>| drawn(Panel::open(), Shown { sights: sights(control), controls: controls.map(String::from), ..on(1) }, (1200.0, 900.0, 2.0));
    let off = with(false, None);
    assert!(has(&off, Deed::Control(true)) && texts(&off).iter().any(|t| t == "Let phones control the whole screen"));
    // On, with nobody who looks: the switch is still called what it is.
    let on = with(true, None);
    assert!(has(&on, Deed::Control(false)) && texts(&on).iter().any(|t| t == "Let phones control the whole screen"));
    let used = with(true, Some("Nothing Phone can control this Mac"));
    let texts = texts(&used);
    assert!(has(&used, Deed::Control(false)) && texts.iter().any(|t| t == "Nothing Phone can control this Mac") && texts.iter().any(|t| t == "Stop"), "{texts:?}");
}

#[test]
fn it_asks_in_the_row_before_it_removes_a_phone() {
    let id = phones(2)[1].id;
    let mut panel = Panel::open();
    panel.asks = Some(id);
    let l = drawn(panel, on(2), (1200.0, 800.0, 2.0));
    assert!(has(&l, Deed::Confirm(id)) && has(&l, Deed::Keep) && !has(&l, Deed::Remove(id)));
    assert!(has(&l, Deed::Remove(phones(2)[0].id)));
}

#[test]
fn off_or_failed_says_so_and_offers_to_turn_it_on() {
    let with = |status| drawn(Panel::open(), Shown { status, ..Shown::default() }, (1200.0, 800.0, 2.0));
    assert!(has(&with(Status::Off), Deed::TurnOn) && !has(&with(Status::Off), Deed::TurnOff));
    let failed = with(Status::Failed("Port 47600 is in use".into()));
    assert!(has(&failed, Deed::TurnOn) && texts(&failed).iter().any(|t| t.contains("Port 47600 is in use")));
    assert!(!has(&with(Status::Elsewhere), Deed::TurnOn));
    let waits = with(Status::Waiting(crate::remote::route::OFF.into()));
    assert!(has(&waits, Deed::TurnOff) && !has(&waits, Deed::TurnOn) && !has(&waits, Deed::CopyLink));
    assert!(texts(&waits).join(" ").contains("Turn on Tailscale on this Mac"));
}

/// Whatever the window and however many phones: all of it is inside, no button
/// lies on another, and the lit phone shows.
#[test]
fn it_fits_every_window() {
    for (w, h) in [(360.0, 300.0), (420.0, 480.0), (700.0, 420.0), (1400.0, 900.0)] {
        for n in [0, 1, 3, 12] {
            let mut panel = Panel::open();
            panel.step(&phones(n), -1);
            let l = drawn(panel, on(n), (w, h, 2.0));
            let frame = rect_of(&l, Hit::Phone);
            assert!(frame.x >= 0.0 && frame.x + frame.w <= w * 2.0 && frame.y + frame.h <= h * 2.0, "{w} {h} {n}: {frame:?}");
            let buttons: Vec<Rect> = l.hits.iter().filter(|(_, hit)| matches!(hit, Hit::PhoneDo(_))).map(|(r, _)| *r).collect();
            for (i, r) in buttons.iter().enumerate() {
                assert!(r.x >= frame.x && r.x + r.w <= frame.x + frame.w && r.y >= frame.y && r.y + r.h <= frame.y + frame.h, "{w} {h} {n}: {r:?} in {frame:?}");
                assert!(buttons[i + 1..].iter().all(|b| b.y >= r.y + r.h || r.y >= b.y + b.h || b.x >= r.x + r.w || r.x >= b.x + b.w), "{w} {h} {n}");
            }
            if let Some(last) = phones(n).last() {
                assert!(has(&l, Deed::Remove(last.id)), "{w} {h} {n}: the lit one is out of sight");
            }
        }
    }
}
