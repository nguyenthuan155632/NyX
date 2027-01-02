use std::time::{Duration, Instant};

use super::*;
use crate::gitpanel::Key;

fn c(c: &str) -> Key {
    Key::Char(c.into())
}

/// What keys that follow each other do, without modifiers.
fn typed(v: &CouncilView, keys: &[Key]) -> Option<CouncilAct> {
    let mut k = Keys::default();
    keys.iter().fold(None, |_, key| k.act(v, key, (false, false), Instant::now()))
}

#[test]
fn the_keys_of_the_design() {
    let mut v = CouncilView { topic: None, needs: None, ..rich() };
    v.talk.turns.iter_mut().for_each(|t| t.selected = false);
    for (keys, act) in [
        (vec![c("j")], CouncilAct::Move(1)),
        (vec![c("k")], CouncilAct::Move(-1)),
        (vec![Key::Down], CouncilAct::Move(1)),
        (vec![c("n")], CouncilAct::MoveOpen(1)),
        (vec![c("p")], CouncilAct::MoveOpen(-1)),
        (vec![Key::Enter], CouncilAct::Enter),
        (vec![Key::Escape], CouncilAct::Back),
        (vec![c("r")], CouncilAct::Write(FieldId::Say, None)),
        (vec![c("g"), c("c")], CouncilAct::Show(View::Talk)),
        (vec![c("g"), c("p")], CouncilAct::Show(View::Plan)),
        (vec![c("g"), c("e")], CouncilAct::Show(View::Evidence)),
        (vec![c("g"), c("h")], CouncilAct::Past),
        (vec![c("g"), c("m")], CouncilAct::Panel(PanelId::Memory)),
        (vec![c("?")], CouncilAct::Panel(PanelId::Keys)),
        (vec![c("t")], CouncilAct::TurningPoints),
        (vec![c("m")], CouncilAct::NextMode),
    ] {
        assert_eq!(typed(&v, &keys), Some(act), "{keys:?}");
    }
    // `g` is for one key only, and another one ends it.
    assert_eq!(typed(&v, &[c("g")]), None);
    assert_eq!(typed(&v, &[c("g"), c("x"), c("c")]), None);
    // What is not offered does nothing.
    for key in ["c", "s", "x", "i", "D", "1", "v"] {
        assert_eq!(typed(&v, &[c(key)]), None, "{key}");
    }
}

#[test]
fn a_letter_does_what_its_button_does() {
    let v = rich();
    assert_eq!(typed(&v, &[c("s")]), Some(CouncilAct::AskSealed("d4".into())));
    assert_eq!(typed(&v, &[c("1")]), Some(CouncilAct::Later("d4".into())), "the first way out");
    assert_eq!(typed(&v, &[c("D")]), Some(CouncilAct::MakePoint("m4".into())), "of the turn that is chosen");
    assert_eq!(typed(&v, &[c("x")]), None, "it was done once already");
    // Behind a panel nothing of it can be reached.
    let v = CouncilView { panel: Some(PanelView::Keys), ..v };
    assert_eq!((typed(&v, &[c("s")]), typed(&v, &[c("D")])), (None, None));
}

#[test]
fn in_a_field_letters_are_text() {
    let v = CouncilView { writes: Some((FieldId::Say, Some(CouncilAct::Send))), ..rich() };
    for key in [c("j"), c("g"), c("?"), c(" "), Key::Backspace, Key::Left] {
        assert_eq!(typed(&v, std::slice::from_ref(&key)), None, "{key:?}");
    }
    assert_eq!(typed(&v, &[Key::Enter]), Some(CouncilAct::Send));
    assert_eq!(typed(&v, &[Key::Tab]), Some(CouncilAct::NextReceiver));
    assert_eq!(typed(&v, &[Key::Escape]), Some(CouncilAct::Back));
}

#[test]
fn nothing_is_approved_before_it_was_in_view_for_half_a_second() {
    let approve = CouncilAct::Approve(nyx_council::Hash("7be2".repeat(16)));
    let mut v = CouncilView { main: Some(approve.clone()), ..samples().into_iter().find(|(n, _)| *n == "approve").unwrap().1 };
    let (mut k, now) = (Keys::default(), Instant::now());
    let ms = |n| now + Duration::from_millis(n);
    let yes = |k: &mut Keys, v: &CouncilView, at| k.act(v, &Key::Enter, (true, false), at);
    assert_eq!(yes(&mut k, &v, ms(9000)), None, "it was never drawn");
    // Further down than the window goes.
    drawn(&mut v, Rect::new(0.0, 46.0, 520.0, 300.0), 1.0);
    k.saw(&v, now);
    assert_eq!(yes(&mut k, &v, ms(9000)), None, "its button is not in view");
    drawn(&mut v, Rect::new(0.0, 46.0, 520.0, 830.0), 1.0);
    k.saw(&v, now);
    k.saw(&v, ms(300));
    assert_eq!(yes(&mut k, &v, ms(499)), None);
    assert_eq!(k.act(&v, &Key::Backspace, (true, false), ms(499)), None);
    assert_eq!(yes(&mut k, &v, ms(500)), Some(approve));
    assert_eq!(k.act(&v, &Key::Backspace, (true, false), ms(500)), Some(CouncilAct::Reject));
    // Another plan begins anew.
    v.main = Some(CouncilAct::Approve(nyx_council::Hash("91ac".repeat(16))));
    assert_eq!(yes(&mut k, &v, ms(9000)), None);
    assert_eq!(k.act(&v, &Key::Enter, (true, true), now), Some(CouncilAct::Bigger));
}

#[test]
fn the_arrows_go_through_the_past() {
    let v = samples().into_iter().find(|(n, _)| *n == "past").unwrap().1;
    let mut k = Keys::default();
    let mut go = |key, shift| k.act(&v, &key, (false, shift), Instant::now());
    assert_eq!((go(Key::Left, false), go(Key::Right, true)), (Some(CouncilAct::Step(-1)), Some(CouncilAct::StepOne(1))));
    assert_eq!(typed(&v, &[c("m")]), Some(CouncilAct::MarkMoment));
    assert_eq!(typed(&v, &[c("=")]), Some(CouncilAct::Compare));
    assert_eq!(typed(&v, &[c("r")]), None, "there is nothing to write");
    assert_eq!(rich().replay, None);
    assert_eq!(typed(&rich(), &[Key::Left]), None);
}
