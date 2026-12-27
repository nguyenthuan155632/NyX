use nyx_remote::LookKey;

use super::*;

const NONE: LookMods = LookMods::NONE;
const CMD: LookMods = LookMods { cmd: true, ..NONE };
/// The screen of a laptop, and one to the left of it that stands higher.
const MAIN: Frame = Frame { x: 0.0, y: 0.0, w: 1512.0, h: 982.0 };
const LEFT: Frame = Frame { x: -2560.0, y: -458.0, w: 2560.0, h: 1440.0 };

fn place(x: f64, y: f64) -> LookPlace {
    LookPlace { x, y }
}

/// Some keys of an American and of a French keyboard.
fn american() -> Keyboard {
    Keyboard(vec![('a', 0, false), ('q', 12, false), ('c', 8, false), ('/', 44, false), ('A', 0, true), ('?', 44, true)])
}

fn french() -> Keyboard {
    Keyboard(vec![('q', 0, false), ('a', 12, false), ('/', 47, true), ('A', 12, true)])
}

fn done(act: LookAct) -> Vec<Step> {
    steps(&act, MAIN, (10.0, 10.0), &american()).unwrap()
}

#[test]
fn a_place_of_the_picture_is_a_point_of_its_screen() {
    // The picture of the laptop has two pixels for each point, which changes nothing.
    assert_eq!(MAIN.point(place(0.5, 0.5)), (756.0, 491.0));
    assert_eq!((MAIN.point(place(0.0, 0.0)), MAIN.point(place(1.0, 1.0))), ((0.0, 0.0), (1511.0, 981.0)));
    assert_eq!(LEFT.point(place(0.0, 0.0)), (-2560.0, -458.0));
    assert_eq!(LEFT.point(place(0.5, 0.25)), (-1280.0, -98.0));
    // The last one is still on this screen, and not on the one beside it.
    let last = LEFT.point(place(1.0, 1.0));
    assert!(last == (-1.0, 981.0) && LEFT.has(last) && !MAIN.has(last));
    // A screen that went has no size.
    assert_eq!(Frame { x: 5.0, y: 5.0, w: 0.0, h: 0.0 }.point(place(0.7, 0.7)), (5.0, 5.0));
}

#[test]
fn a_click_goes_there_first_and_counts() {
    let at = (756.0, 491.0);
    let press = LookAct::Press { x: 0.5, y: 0.5, button: LookButton::Right, count: 2, mods: CMD };
    let down = |click| Step::Down { at, button: LookButton::Right, click, mods: CMD };
    let up = |click| Step::Up { at, button: LookButton::Right, click, mods: CMD };
    let rest = Step::Rest(SETTLES);
    let to = Step::To { at, holds: None, mods: CMD };
    assert_eq!(done(press), [to, rest.clone(), down(1), rest.clone(), up(1), down(2), rest, up(2)]);
    let tap = done(LookAct::Tap { x: 0.5, y: 0.5, mods: NONE });
    assert_eq!(tap, done(LookAct::Press { x: 0.5, y: 0.5, button: LookButton::Left, count: 1, mods: NONE }));
    assert_eq!(done(LookAct::Move { x: 0.5, y: 0.5 }), [Step::To { at, holds: None, mods: NONE }]);
}

#[test]
fn a_drag_goes_over_what_is_between_and_takes_its_time() {
    for ms in [0, 400, 5000] {
        let steps = done(LookAct::Drag { from: place(0.0, 0.0), to: place(0.5, 0.5), ms });
        let way: Vec<Point> = steps.iter().filter_map(|step| if let Step::To { at, holds: Some(LookButton::Left), .. } = step { Some(*at) } else { None }).collect();
        assert!(way.len() >= 8 && way.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1), "{ms}");
        assert_eq!(way.last(), Some(&(756.0, 491.0)));
        assert!(matches!(steps[2], Step::Down { at: (0.0, 0.0), .. }) && matches!(steps.last(), Some(Step::Up { at: (756.0, 491.0), .. })));
        let time: u64 = steps.iter().map(|step| if let Step::Rest(ms) = step { *ms } else { 0 }).sum();
        assert!(time.abs_diff(u64::from(ms)) < 60, "{ms}: {time}");
    }
}

#[test]
fn what_the_phone_looks_at_scrolls_wherever_the_pointer_is() {
    let scroll = LookAct::Scroll { dx: 0.0, dy: 0.5 };
    assert_eq!(done(scroll.clone()), [Step::Scroll { dx: 0, dy: 491 }], "the pointer is there");
    let there = steps(&scroll, LEFT, (10.0, 10.0), &american()).unwrap();
    assert_eq!(there, [Step::To { at: LEFT.middle(), holds: None, mods: NONE }, Step::Rest(SETTLES), Step::Scroll { dx: 0, dy: 720 }]);
}

#[test]
fn a_shortcut_is_the_key_that_has_the_letter() {
    let codes = |keyboard: &Keyboard, key, mods| -> Result<Vec<(u16, bool)>, String> {
        let steps = steps(&LookAct::Key(key, mods), MAIN, (0.0, 0.0), keyboard)?;
        Ok(steps.iter().filter_map(|step| if let Step::Key { stroke, down, .. } = step { Some((stroke.code, *down)) } else { None }).collect())
    };
    let a = LookKey::Character('a');
    assert_eq!(codes(&american(), a, CMD), Ok(vec![(55, true), (0, true), (0, false), (55, false)]));
    assert_eq!(codes(&french(), a, CMD), Ok(vec![(55, true), (12, true), (12, false), (55, false)]), "not ⌘Q");
    // What is on a key only with ⇧ takes it along, in the order of a hand.
    assert_eq!(codes(&french(), LookKey::Character('/'), CMD), Ok(vec![(56, true), (55, true), (47, true), (47, false), (55, false), (56, false)]));
    assert_eq!(codes(&american(), LookKey::Character('é'), CMD), Err("The keyboard of this Mac has no key for “é”".into()));
    // By itself it is text, and needs no key.
    for (key, shift, text) in [('a', false, "a"), ('é', false, "é"), ('é', true, "É")] {
        let act = LookAct::Key(LookKey::Character(key), LookMods { shift, ..NONE });
        assert_eq!(done(act), [Step::Text(text.into()), Step::Rest(PACE)]);
    }
}

#[test]
fn every_key_with_a_name_is_there_but_the_one_that_no_mac_has() {
    let keyboard = Keyboard::default();
    use nyx_remote::TermKey::*;
    let mut seen = std::collections::BTreeSet::new();
    let named = [Enter, Tab, Esc, Backspace, Delete, Up, Down, Left, Right, Home, End, PageUp, PageDown, Character(' ')];
    for key in named.into_iter().chain((1..=12).map(Function)) {
        let (stroke, mods) = keyboard.stroke(key, CMD).unwrap().unwrap();
        assert!(mods == CMD && seen.insert(stroke.code), "{key}");
    }
    assert!(keyboard.stroke(Insert, NONE).unwrap_err().contains("Insert"));
    assert!(keyboard.stroke(Function(13), NONE).is_err() && keyboard.stroke(Function(0), NONE).is_err());
}

#[test]
fn a_text_goes_in_pieces_that_split_no_character() {
    let text = "a".repeat(19) + "👩‍👩‍👧‍👦!\r\nnext\tone\u{7}\u{1b}[31m";
    let steps = done(LookAct::Text(text));
    let pieces: Vec<&str> = steps.iter().filter_map(|step| if let Step::Text(text) = step { Some(&**text) } else { None }).collect();
    assert_eq!(pieces, [&"a".repeat(19)[..], "👩‍👩‍👧‍👦!", "next", "one[31m"]);
    let keys: Vec<u16> = steps.iter().filter_map(|step| if let Step::Key { stroke, down: true, .. } = step { Some(stroke.code) } else { None }).collect();
    assert_eq!(keys, [36, 48], "Return and Tab");
    assert!(done(LookAct::Text(String::new())).is_empty());
}

fn rests(steps: &[Step]) -> u64 {
    steps.iter().map(|step| if let Step::Rest(ms) = step { *ms } else { 0 }).sum()
}

#[test]
fn a_long_text_takes_its_time_and_one_that_takes_too_long_is_refused() {
    // The longest that the server lets through.
    let steps = done(LookAct::Text("a".repeat(nyx_remote::limits::MAX_TYPED)));
    let typed: usize = steps.iter().map(|step| if let Step::Text(text) = step { text.len() } else { 0 }).sum();
    assert_eq!(typed, nyx_remote::limits::MAX_TYPED);
    assert!(rests(&steps) >= typed as u64, "a character a millisecond at most");
    // Something is between any two pieces, for it to be stopped there.
    assert!(steps.windows(2).all(|two| !matches!(two, [Step::Text(_), Step::Text(_)])));
    assert!(rests(&done(LookAct::Text("let x = 1;\n".repeat(150)))) <= LONGEST, "a page of code");
    let lines = LookAct::Text("\n".repeat(4096));
    assert_eq!(super::steps(&lines, MAIN, (0.0, 0.0), &american()), Err(TOO_LONG.into()));
}

#[test]
fn a_character_with_a_heap_of_marks_loses_none_of_them() {
    let text = format!("e{}", "\u{301}".repeat(50));
    let pieces: Vec<String> = done(LookAct::Text(text.clone())).into_iter().filter_map(|step| if let Step::Text(text) = step { Some(text) } else { None }).collect();
    assert!(pieces.iter().all(|piece| piece.encode_utf16().count() <= PIECE) && pieces.concat() == text);
}

#[test]
fn only_a_page_goes_back() {
    assert_eq!(steps(&LookAct::Nav(nyx_remote::LookNav::Back), MAIN, (0.0, 0.0), &american()), Err(NO_PAGE.into()));
}

/// macOS lets only the main thread ask for its keyboard, so this is looked at by hand:
/// it runs there with one thread.
#[test]
#[ignore = "asks macOS for the keyboard, which only the main thread may"]
fn the_keyboard_of_now_has_letters() {
    let keyboard = Keyboard::now();
    println!("{keyboard:?}");
    assert!(('a'..='z').all(|c| keyboard.0.iter().any(|(gives, ..)| *gives == c)));
}
