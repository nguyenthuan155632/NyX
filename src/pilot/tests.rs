//! What Pilot takes of a terminal and keeps of it, with real terminals and
//! no window.

use nyx_vt::{Config, Point, SelectionKind, Side, Terminal};
use winit::event::Ime;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::terminal::{Look, Span, find, forget, look, shown, turn_around};
use super::*;
use crate::capture::Capture;
use crate::actions::Action;
use crate::panes::Dir;
use crate::ui::Hit;

const PANE: u64 = 7;

fn term(cols: usize, lines: usize, scrollback: usize, text: &str) -> Terminal {
    let mut term = Terminal::new(cols, lines, Config { scrollback, ..Config::default() });
    term.advance(text.as_bytes());
    term
}

fn at(line: i32, col: usize) -> Point {
    Point::new(line, col)
}

fn text(pilot: &Pilot, slot: Slot) -> &str {
    &pilot.target(slot).unwrap_or_else(|| panic!("no {slot:?}")).excerpt.text
}

fn place(term: &Terminal, target: &Target) -> Look {
    let Source::Terminal(anchor) = &target.source else { panic!("it is of a terminal") };
    look(term, anchor)
}

fn span(row: usize, from: usize, to: usize) -> Span {
    Span { row, from, to }
}

/// The text of the cells a target is shown on.
fn on_screen(term: &Terminal, target: &Target) -> Vec<String> {
    let Look::Shown(spans) = place(term, target) else {
        return Vec::new();
    };
    let row = |s: &Span| term.row(s.row as i32 - term.display_offset() as i32).unwrap().cells()[s.from..=s.to].iter().map(|c| c.ch).collect();
    spans.iter().map(row).collect()
}

/// Pilot with A and B on the first two lines of three.
fn both() -> (Pilot, Terminal) {
    let mut term = term(40, 6, 100, "first error\r\nsecond error\r\nthird error\r\n");
    let mut pilot = Pilot::new();
    assert_eq!(pilot.pick(PANE, &mut term, at(0, 0)), Picked::At(Slot::A));
    assert_eq!(pilot.pick(PANE, &mut term, at(1, 0)), Picked::At(Slot::B));
    (pilot, term)
}

// ----- what is taken --------------------------------------------------------

#[test]
fn a_wrapped_error_line_is_taken_whole_from_any_of_its_rows() {
    let line = "error[E0308]: mismatched types in tests/login.rs at line 42";
    for row in 1..=2 {
        let mut term = term(30, 6, 100, &format!("ok\r\n{line}\r\nmore\r\n"));
        let found = find(&term, at(row, 3)).unwrap();
        // Without the space the second row starts with.
        assert_eq!(shown(&term, &found), [span(1, 0, 29), span(2, 1, line.len() - 31)]);
        let mut pilot = Pilot::new();
        assert_eq!(pilot.pick(PANE, &mut term, at(row, 3)), Picked::At(Slot::A));
        let target = pilot.target(Slot::A).unwrap();
        assert_eq!((target.excerpt.text.as_str(), target.excerpt.cut, target.excerpt.lines()), (line, false, 1));
        assert_eq!(target.place(), Place::Pane(PANE));
        // The label keeps what failed and where.
        assert!(target.label.starts_with("error[E0308]:") && target.label.ends_with("line 42"), "{}", target.label);
        assert!(target.label.chars().count() <= 40, "{}", target.label);
    }
}

#[test]
fn a_selection_under_the_pointer_is_taken_instead_of_its_line() {
    let mut term = term(40, 6, 100, "test_login ... failed\r\nnext\r\n");
    term.start_selection(SelectionKind::Simple, at(0, 5), Side::Left);
    term.update_selection(at(0, 9), Side::Right);
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(0, 6));
    assert_eq!(text(&pilot, Slot::A), "login");
    assert_eq!(pilot.target(Slot::A).unwrap().around(), None);
    // Outside it the line is, and the selection stays.
    pilot.pick(PANE, &mut term, at(0, 15));
    assert_eq!(text(&pilot, Slot::B), "test_login ... failed");
    assert_eq!(term.selection_to_string().as_deref(), Some("login"));
}

#[test]
fn wide_characters_and_emoji_are_taken_whole() {
    let line = "错误: 登录失败 🚨 👨‍👩‍👧 e\u{301}nd";
    let mut term = term(14, 8, 100, &format!("{line}\r\n"));
    let mut pilot = Pilot::new();
    // On the right half of the first character.
    assert_eq!(pilot.pick(PANE, &mut term, at(0, 1)), Picked::At(Slot::A));
    assert_eq!(text(&pilot, Slot::A), line);
    // Its outline takes both halves in.
    let Look::Shown(spans) = place(&term, pilot.target(Slot::A).unwrap()) else {
        panic!("it is in view");
    };
    assert_eq!((spans[0].row, spans[0].from), (0, 0));
    assert!(spans[0].to >= 12, "{spans:?}");
}

#[test]
fn vietnamese_text_is_taken_as_it_was_written() {
    let composed = "lỗi: không tìm thấy tệp cấu hình";
    let combining = "lo\u{302}\u{303}i: kho\u{302}ng ti\u{300}m tha\u{302}\u{301}y";
    let mut term = term(20, 8, 100, &format!("{composed}\r\n{combining}\r\n"));
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(1, 2));
    pilot.pick(PANE, &mut term, at(2, 2));
    assert_eq!(text(&pilot, Slot::A), composed);
    assert_eq!(text(&pilot, Slot::B), combining);
}

#[test]
fn an_empty_row_is_no_target() {
    let mut term = term(20, 4, 100, "one\r\n   \r\n");
    let mut pilot = Pilot::new();
    for row in 1..4 {
        assert_eq!(pilot.pick(PANE, &mut term, at(row, 0)), Picked::Nothing);
    }
    assert_eq!(pilot.targets().count(), 0);
}

#[test]
fn a_very_long_line_is_cut_around_the_pointer_and_says_so() {
    let mut term = term(10, 100, 100, &"abcdefghij".repeat(90));
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(60, 0));
    let target = pilot.target(Slot::A).unwrap();
    assert!(target.excerpt.cut);
    assert_eq!(target.excerpt.text.len(), 400);
    let Look::Shown(spans) = place(&term, target) else {
        panic!("it is in view");
    };
    // Exactly what is taken is outlined.
    assert_eq!(spans.len(), 40);
    assert!(spans.iter().any(|s| s.row == 60));
}

#[test]
fn the_lines_around_a_failure_are_shared_when_asked() {
    let mut term = term(30, 12, 100, "one\r\ntwo\r\nthree\r\nFAILED here\r\n  left: 1\r\n  right: 2\r\nsix\r\nseven\r\neight\r\n");
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(3, 0));
    let line = pilot.target(Slot::A).unwrap().clone();
    assert_eq!(line.around(), Some(false));
    let target = pilot.target_mut(Slot::A).unwrap();
    assert!(turn_around(&mut term, target));
    assert_eq!(target.excerpt.text, "two\nthree\nFAILED here\n  left: 1\n  right: 2\nsix\nseven");
    assert_eq!((target.around(), target.label.as_str()), (Some(true), "FAILED here"));
    assert_eq!(on_screen(&term, target).len(), 7);
    // A click on the line again is still the same target.
    assert_eq!(pilot.pick(PANE, &mut term, at(3, 2)), Picked::Already(Slot::A));
    let target = pilot.target_mut(Slot::A).unwrap();
    assert!(turn_around(&mut term, target));
    assert_eq!(*target, line);
}

// ----- A and B --------------------------------------------------------------

#[test]
fn picks_are_a_then_b_and_removing_one_never_renames_the_other() {
    let (mut pilot, mut term) = both();
    assert_eq!((text(&pilot, Slot::A), text(&pilot, Slot::B)), ("first error", "second error"));
    // The same line twice is one target.
    assert_eq!(pilot.pick(PANE, &mut term, at(1, 5)), Picked::Already(Slot::B));
    let gone = pilot.remove(Slot::A).unwrap();
    assert_eq!(gone.excerpt.text, "first error");
    assert_eq!(pilot.target(Slot::A), None);
    assert_eq!(text(&pilot, Slot::B), "second error");
    // The next pick takes the free letter.
    assert_eq!(pilot.pick(PANE, &mut term, at(2, 0)), Picked::At(Slot::A));
    assert_eq!((text(&pilot, Slot::A), text(&pilot, Slot::B)), ("third error", "second error"));
}

#[test]
fn a_third_pick_asks_which_to_replace() {
    for slot in Slot::ALL {
        let (mut pilot, mut term) = both();
        assert_eq!(pilot.replace(slot), None, "nothing waits");
        assert_eq!(pilot.pick(PANE, &mut term, at(2, 0)), Picked::Asks(None));
        // Nothing is replaced before the answer.
        assert_eq!((text(&pilot, Slot::A), text(&pilot, Slot::B)), ("first error", "second error"));
        let old = pilot.replace(slot).unwrap();
        assert_eq!(old.excerpt.text, ["first error", "second error"][slot.index()]);
        assert_eq!(text(&pilot, slot), "third error");
        let other = Slot::ALL[1 - slot.index()];
        assert_eq!(text(&pilot, other), ["first error", "second error"][other.index()]);
        assert_eq!(pilot.third(), None);
    }
}

#[test]
fn a_third_pick_can_be_dropped_changed_or_take_a_freed_slot() {
    let (mut pilot, mut term) = both();
    term.advance(b"fourth error\r\n");
    pilot.pick(PANE, &mut term, at(2, 0));
    // Another pick while it waits is the one that waits.
    let Picked::Asks(Some(dropped)) = pilot.pick(PANE, &mut term, at(3, 0)) else {
        panic!("the first one is given back");
    };
    assert_eq!(dropped.excerpt.text, "third error");
    // Esc drops it and no more.
    assert_eq!(pilot.back().unwrap().excerpt.text, "fourth error");
    assert_eq!(pilot.targets().count(), 2);
    assert_eq!(pilot.back(), None);
    pilot.pick(PANE, &mut term, at(2, 0));
    assert_eq!(pilot.remove(Slot::B).unwrap().excerpt.text, "second error");
    assert_eq!((text(&pilot, Slot::A), text(&pilot, Slot::B)), ("first error", "third error"));
    assert_eq!(pilot.third(), None);
}

// ----- where it is now ------------------------------------------------------

#[test]
fn a_target_follows_its_text_through_output_scrolling_and_resizing() {
    let line = "error: the login of the user has failed";
    let mut term = term(20, 6, 100, &format!("ok\r\n{line}\r\n"));
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(1, 0));
    let target = pilot.target(Slot::A).unwrap().clone();
    assert_eq!(place(&term, &target), Look::Shown(vec![span(1, 0, 18), span(2, 0, 18)]));
    for (cols, lines, rows) in [(50, 6, 1), (10, 8, 4), (20, 6, 2)] {
        term.resize(cols, lines);
        let shown = on_screen(&term, &target);
        assert_eq!((shown.len(), shown.concat().replace(' ', "")), (rows, line.replace(' ', "")), "{cols} columns");
    }
    // Scrolled out it has no outline, and none on what is there now.
    term.advance("a\r\nb\r\nc\r\nd\r\ne\r\nf\r\n".as_bytes());
    assert_eq!(place(&term, &target), Look::Away);
    term.scroll_display(nyx_vt::Scroll::Top);
    assert_eq!(on_screen(&term, &target).concat().replace(' ', ""), line.replace(' ', ""));
    assert_eq!(target.excerpt.text, line);
}

#[test]
fn a_target_ends_with_its_scrollback_and_never_means_another_line() {
    let mut term = term(20, 3, 4, "the error\r\n");
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(0, 0));
    let target = pilot.target(Slot::A).unwrap().clone();
    // The same words on every line after it.
    for n in 1..20 {
        term.advance(b"the error\r\n");
        // Two rows of the screen are above the cursor's.
        let expected = if n < 2 { Some(Look::Shown(vec![span(0, 0, 8)])) } else { None };
        let now = place(&term, &target);
        match expected {
            Some(expected) => assert_eq!(now, expected, "{n}"),
            None if n < 6 => assert_eq!(now, Look::Away, "{n}"),
            None => assert_eq!(now, Look::Gone, "{n}"),
        }
    }
    // What was picked is still there to be shared.
    assert_eq!(text(&pilot, Slot::A), "the error");
    // And it can be picked again, as another target.
    assert_eq!(pilot.pick(PANE, &mut term, at(0, 0)), Picked::At(Slot::B));
}

#[test]
fn a_target_is_gone_once_other_text_is_in_its_place() {
    let mut term = term(30, 4, 100, "progress 10%\r\n");
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(0, 0));
    let target = pilot.target(Slot::A).unwrap().clone();
    term.advance(b"\x1b[Hprogress 20%");
    assert_eq!(place(&term, &target), Look::Gone);
    // The screen of a full-screen program is another one.
    let mut term = self::term(30, 4, 100, "an error\r\n");
    pilot.pick(PANE, &mut term, at(0, 0));
    let target = pilot.target(Slot::B).unwrap().clone();
    term.advance(b"\x1b[?1049h\x1b[Han error");
    assert_eq!(place(&term, &target), Look::Away);
    term.advance(b"\x1b[?1049l");
    assert_eq!(on_screen(&term, &target), ["an error"]);
}

#[test]
fn cancelling_lets_go_of_every_mark() {
    let (mut pilot, mut term) = both();
    assert!(turn_around(&mut term, pilot.target_mut(Slot::A).unwrap()));
    let alone = pilot.target(Slot::A).unwrap().alone.clone().unwrap().1;
    pilot.pick(PANE, &mut term, at(2, 0));
    pilot.edit(Edit::Insert("why?".into()));
    let targets: Vec<Target> = pilot.into_targets().collect();
    assert_eq!(targets.len(), 3);
    for target in &targets {
        assert!(matches!(place(&term, target), Look::Shown(_)));
        forget(&mut term, target);
        assert_eq!(place(&term, target), Look::Gone);
    }
    let Source::Terminal(anchor) = &alone else { panic!("it is of a terminal") };
    assert_eq!(look(&term, anchor), Look::Gone);
    // It opens empty again.
    let pilot = Pilot::new();
    assert_eq!((pilot.draft().text.as_str(), pilot.targets().count()), ("", 0));
}

// ----- the instruction ------------------------------------------------------

#[test]
fn vietnamese_is_typed_through_an_input_method() {
    let mut pilot = Pilot::new();
    assert!(!pilot.ime(&Ime::Enabled));
    // Telex: each key changes the word that is being composed.
    for text in ["s", "su", "suw", "sử", "sửa"] {
        assert!(pilot.ime(&Ime::Preedit(text.into(), Some((text.len(), text.len())))));
        let field = pilot.draft().view();
        assert_eq!((field.text.as_str(), field.caret), (text, text.len()));
        assert_eq!(pilot.draft().text, "", "nothing is written yet");
    }
    pilot.ime(&Ime::Commit("sửa".into()));
    pilot.edit(Edit::Insert(" ".into()));
    // Decomposed, as some input methods commit.
    pilot.ime(&Ime::Preedit("lo\u{302}\u{303}i".into(), None));
    pilot.ime(&Ime::Commit("lo\u{302}\u{303}i".into()));
    pilot.ime(&Ime::Preedit(String::new(), None));
    assert_eq!(pilot.draft().text, "sửa lo\u{302}\u{303}i");
    assert_eq!(pilot.draft().preedit, "");
    // Backspace takes a character as seen, with its marks.
    pilot.edit(Edit::Backspace);
    pilot.edit(Edit::Backspace);
    assert_eq!(pilot.draft().text, "sửa l");
    // An input method that goes away leaves nothing half written.
    pilot.ime(&Ime::Preedit("x".into(), None));
    assert!(pilot.ime(&Ime::Disabled));
    assert_eq!(pilot.draft().view().text, "sửa l");
    assert!(!pilot.ime(&Ime::Disabled));
}

#[test]
fn text_goes_in_at_the_caret_on_one_line() {
    let mut pilot = Pilot::new();
    pilot.edit(Edit::Insert("fix 🚨".into()));
    pilot.edit(Edit::Left);
    pilot.edit(Edit::Insert("this\r\nand\tthat\n".into()));
    assert_eq!(pilot.draft().text, "fix this and that🚨");
    pilot.edit(Edit::DeleteToStart);
    assert_eq!(pilot.draft().text, "🚨");
    pilot.edit(Edit::SelectAll);
    assert_eq!(pilot.draft().selection(), Some("🚨"));
    pilot.edit(Edit::Insert("x".into()));
    assert_eq!(pilot.draft().text, "x");
}

#[test]
fn keys_write_the_instruction_or_are_nyx_shortcuts() {
    let (none, cmd, ctrl) = (ModifiersState::empty(), ModifiersState::SUPER, ModifiersState::CONTROL);
    let named = Key::Named;
    let typed = |text: &str| Key::Character(text.into());
    let edit = KeyUse::Edit;
    for (key, mods, action, text, does) in [
        (typed("a"), none, None, Some("a"), edit(Edit::Insert("a".into()))),
        (typed("Ế"), ModifiersState::SHIFT, None, Some("Ế"), edit(Edit::Insert("Ế".into()))),
        (named(NamedKey::Space), none, None, Some(" "), edit(Edit::Insert(" ".into()))),
        (named(NamedKey::Backspace), none, None, Some("\u{8}"), edit(Edit::Backspace)),
        (named(NamedKey::Backspace), cmd, None, None, edit(Edit::DeleteToStart)),
        (named(NamedKey::ArrowLeft), cmd, Some(Action::Focus(Dir::Left)), None, edit(Edit::Home)),
        (typed("a"), ctrl, None, Some("\u{1}"), edit(Edit::Home)),
        // No control character is written, nor goes on to the shell.
        (typed("c"), ctrl, None, Some("\u{3}"), KeyUse::Nothing),
        (typed("a"), cmd, Some(Action::SelectAll), None, edit(Edit::SelectAll)),
        (typed("v"), cmd, Some(Action::Paste), None, KeyUse::Paste),
        (typed("c"), cmd, Some(Action::Copy), None, KeyUse::Copy),
        (typed("p"), cmd, Some(Action::ToggleFinder), None, KeyUse::Run(Action::ToggleFinder)),
        // Return is for Pilot, and never written.
        (named(NamedKey::Enter), none, None, Some("\r"), KeyUse::Next),
        (named(NamedKey::Enter), cmd, None, None, KeyUse::Next),
        (named(NamedKey::Enter), ModifiersState::SHIFT, None, Some("\r"), KeyUse::Nothing),
        (named(NamedKey::Tab), none, None, Some("\t"), KeyUse::Nothing),
        (named(NamedKey::ArrowUp), none, None, None, KeyUse::Scroll(-1)),
        (named(NamedKey::Escape), none, None, Some("\u{1b}"), KeyUse::Cancel),
    ] {
        assert_eq!(key_use(&key, mods, action, text), does, "{key:?} {mods:?}");
    }
}

#[test]
fn the_keys_go_to_what_was_asked_for_and_come_back_with_a_pick() {
    let mut term = term(20, 4, 100, "an error\r\n");
    let mut pilot = Pilot::new();
    // It takes them as it opens, from the sidebar too.
    assert!(pilot.has_keys(false) && pilot.has_keys(true));
    // The search field has them until it closes.
    pilot.set_keys(Keys::Beside);
    assert!(!pilot.has_keys(true) && pilot.has_keys(false));
    pilot.set_keys(Keys::Pane);
    assert!(!pilot.has_keys(true) && !pilot.has_keys(false));
    pilot.pick(PANE, &mut term, at(3, 0));
    assert!(!pilot.has_keys(false), "nothing was picked");
    pilot.pick(PANE, &mut term, at(0, 0));
    assert!(pilot.has_keys(false));
    for (action, to) in [
        (Action::ToggleGit, Lends::Beside),
        (Action::Find, Lends::Pane),
        (Action::Focus(Dir::Left), Lends::Pane),
        (Action::ToggleFinder, Lends::Nothing),
        (Action::ToggleSwarm, Lends::Nothing),
        (Action::TogglePhone, Lends::Nothing),
        (Action::ToggleVoice, Lends::Nothing),
        (Action::TogglePilot, Lends::Nothing),
    ] {
        assert_eq!(lends(action), to, "{action:?}");
    }
}

// ----- the mouse ------------------------------------------------------------

#[test]
fn a_pick_has_the_press_and_its_release() {
    let mut captured = Capture::default();
    assert_eq!(press(true, Hit::None, Some(3), 0, &mut captured), Press::Pick(3));
    // Wherever the pointer went meanwhile.
    assert_eq!(motion(true, Hit::None, Some(4), captured.pane), None);
    assert_eq!(captured.release(0), None);
    // The other buttons do nothing, and so do NyX's own controls.
    for code in [1, 2] {
        assert_eq!(press(true, Hit::None, Some(3), code, &mut captured), Press::Nowhere);
        assert_eq!(captured.release(code), None);
    }
    assert_eq!(press(true, Hit::Pilot, Some(3), 0, &mut captured), Press::Nowhere);
    assert_eq!(press(true, Hit::None, None, 0, &mut captured), Press::Nowhere);
}

#[test]
fn a_button_held_since_before_pilot_is_released_where_it_was_pressed() {
    let mut captured = Capture::default();
    assert_eq!(press(false, Hit::None, Some(3), 0, &mut captured), Press::Pane(3));
    assert_eq!(motion(true, Hit::Pilot, Some(4), captured.pane), Some(3));
    assert_eq!(captured.release(0), Some(3));
}

#[test]
fn without_pilot_the_mouse_goes_where_it_went() {
    let mut captured = Capture::default();
    assert_eq!(motion(false, Hit::None, Some(4), None), Some(4));
    assert_eq!(motion(false, Hit::Pilot, Some(4), None), None);
    for code in 0..3 {
        assert_eq!(press(false, Hit::None, Some(4), code, &mut captured), Press::Pane(4));
        assert_eq!(captured.release(code), Some(4));
        assert_eq!(press(false, Hit::Finder, Some(4), code, &mut captured), Press::Nowhere);
        assert_eq!(press(false, Hit::None, None, code, &mut captured), Press::Nowhere);
    }
}

/// All that is picked, typed and said: how much it is, and not a word of it.
#[test]
fn a_log_has_no_word_of_what_is_shared() {
    let mut term = term(40, 4, 100, "first\r\nthe secret\r\nlast\r\n");
    let mut pilot = Pilot::new();
    assert_eq!(pilot.pick(PANE, &mut term, at(1, 0)), Picked::At(Slot::A));
    let line = pilot.target(Slot::A).unwrap().clone();
    assert_eq!(format!("{line:?} {:?} {:?}", line.source, line.excerpt), "Target(terminal, 10 bytes) Terminal(Anchor(pane 7, 10 bytes)) Excerpt(10 bytes)");
    // Nor of what it was before, with the lines around it or changed.
    let mut wide = line.clone();
    assert!(turn_around(&mut term, &mut wide) && wide.alone.is_some());
    let mut changed = line.clone();
    changed.rewrite("no secret");
    assert!(changed.picked.is_some());
    let edit = KeyUse::Edit(Edit::Insert("secret".into()));
    let words = reply::Words::parse("the secret is here").unwrap();
    let all = format!("{wide:?} {changed:?} {:?} {edit:?} {words:?}", Picked::Asks(Some(Box::new(line))));
    assert_eq!(all, "Target(terminal, 21 bytes) Target(terminal, 9 bytes) Asks(Some(Target(terminal, 10 bytes))) Edit(Insert(6 bytes)) Words(18 bytes)");
}

#[test]
fn a_line_whose_words_end_elsewhere_is_another_one() {
    let mut term = term(30, 4, 100, "value = 1 23\r\n");
    let mut pilot = Pilot::new();
    pilot.pick(PANE, &mut term, at(0, 0));
    let target = pilot.target(Slot::A).unwrap().clone();
    // Written again, as a program does that draws all of its screen, and in a
    // pane that is narrower and wider: the same words.
    term.advance(b"\x1b[Hvalue = 1 23");
    assert!(matches!(place(&term, &target), Look::Shown(_)));
    for cols in [9, 10, 5, 30] {
        term.resize(cols, 4);
        assert!(matches!(place(&term, &target), Look::Shown(_)), "{cols}");
    }
    term.advance(b"\x1b[Hvalue = 12 3");
    assert_eq!(place(&term, &target), Look::Gone);
}
