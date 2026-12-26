//! How the strip says that voice is on, laid out without a window.

use super::super::tests::{built, texts};
use super::*;
use crate::pilot::AgentKind;

fn rect_of(l: &Layout, hit: Hit) -> Option<Rect> {
    l.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r)
}

fn view(mic: Mic) -> PilotView {
    let chip = |label: &str| Some(Chip { label: label.into(), lines: 1, around: Some(false), gone: false });
    let goes = Goes::To(AgentKind::Claude, "Claude · api".into());
    PilotView { mic, keys: true, full: true, goes, chips: [chip("test_login … failed"), chip("fn login()")], ..PilotView::default() }
}

#[test]
fn the_pilot_strip_says_how_to_talk_while_fn_is_for_it() {
    let l = built(1200.0, &view(Mic::Off), Hit::None);
    assert!(texts(&l.under).contains(&"Hold Fn"));
    let r = rect_of(&l, Hit::PilotTalk).unwrap();
    assert_eq!(l.hit(r.x + r.w / 2.0, r.y + r.h / 2.0), Hit::PilotTalk);
    assert_eq!(rect_of(&l, Hit::PilotHush), None);
    // It says where the sound goes, and nothing else does.
    assert!(crate::commands::has_tip(Hit::PilotTalk) && crate::commands::has_tip(Hit::PilotHush));
    // Not while Fn would talk to something else, or a pick is to be answered.
    let given = Goes::Given(AgentKind::Claude, "Claude · api".into());
    for v in [PilotView { keys: false, ..view(Mic::Off) }, PilotView { asks: true, ..view(Mic::Off) }, PilotView { goes: given, keys: false, ..view(Mic::Off) }] {
        assert_eq!(rect_of(&built(1200.0, &v, Hit::None), Hit::PilotTalk), None);
    }
}

#[test]
fn the_pilot_strip_never_hides_that_it_listens() {
    for (mic, says) in [(Mic::Listening, "● Listening"), (Mic::Starting, "Voice…"), (Mic::Ending, "Voice…")] {
        for asks in [false, true] {
            let v = PilotView { asks, ..view(mic) };
            assert!(texts(&built(1200.0, &v, Hit::None).under).contains(&says), "{mic:?}");
            for w in 240..1600 {
                let l = built(w as f32, &v, Hit::None);
                let (talk, hush) = (rect_of(&l, Hit::PilotTalk), rect_of(&l, Hit::PilotHush));
                let (Some(talk), Some(hush)) = (talk, hush) else { panic!("{w} {mic:?}") };
                // Cut, it is still its mark.
                assert!(texts(&l.under).iter().any(|t| *t == says || *t == mark(says)), "{w} {mic:?}");
                // What drops it is on it, and works.
                assert!(hush.x > talk.x && hush.x + hush.w <= talk.x + talk.w, "{w}");
                assert_eq!(l.hit(hush.x + hush.w / 2.0, hush.y + hush.h / 2.0), Hit::PilotHush);
                assert_eq!(l.hit(talk.x + 3.0, talk.y + 3.0), Hit::PilotTalk);
            }
        }
    }
}

#[test]
fn voice_in_the_pilot_strip_leaves_the_rest_its_room() {
    for mic in [Mic::Off, Mic::Starting, Mic::Listening, Mic::Ending] {
        let v = view(mic);
        for w in (60..1600).step_by(3) {
            let l = built(w as f32, &v, Hit::None);
            let bar = rect_of(&l, Hit::Pilot).unwrap();
            let on_strip = |h: &Hit| matches!(h, Hit::PilotField | Hit::PilotChip(_) | Hit::PilotCancel | Hit::PilotButton(_) | Hit::PilotTalk);
            let mut pieces: Vec<Rect> = l.hits.iter().filter(|(_, h)| on_strip(h)).map(|(r, _)| *r).collect();
            pieces.sort_by(|a, b| a.x.total_cmp(&b.x));
            for pair in pieces.windows(2) {
                assert!(pair[0].x + pair[0].w <= pair[1].x + 0.01, "{mic:?} {w}: {pair:?}");
            }
            assert!(pieces.iter().all(|r| r.w > 0.0 && r.x >= bar.x && r.x + r.w <= bar.x + bar.w), "{mic:?} {w}: {pieces:?}");
            assert!(w < 240 || (rect_of(&l, Hit::PilotCancel).is_some() && rect_of(&l, Hit::PilotField).is_some()), "{mic:?} {w}");
        }
    }
}

#[test]
fn an_empty_pilot_field_says_what_is_sent_while_it_listens() {
    let says = |v: &PilotView| texts(&built(1200.0, v, Hit::None).under).iter().any(|t| t.contains("only the sound goes to ElevenLabs"));
    assert!(says(&view(Mic::Listening)));
    assert!(!says(&view(Mic::Off)));
    let draft = TabEdit { text: "vì sao".into(), caret: 7, selected: false, preedit: Some((0, 7)) };
    let v = PilotView { draft, ..view(Mic::Listening) };
    assert!(!says(&v), "the words are there instead");
    assert!(texts(&built(1200.0, &v, Hit::None).under).contains(&"vì sao"));
}
