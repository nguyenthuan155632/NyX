use super::*;

/// What a press comes to in `last`, which goes on from it.
fn offer(last: &mut LastPress, (pane, code): (u64, u16), at: f64, repeat: bool, takes: bool) -> To {
    let (now, to) = last.decide(pane, (at, code), repeat, takes);
    *last = now;
    to
}

const NEW: To = To::Page { first: true };
const AGAIN: To = To::Page { first: false };

#[test]
fn a_page_gets_no_key_held_down_since_before_it_had_the_keys() {
    const RETURN: (u64, u16) = (1, 36);
    let mut last = LastPress::NONE;
    // It went to the address: only the repeats come here.
    assert_eq!(offer(&mut last, RETURN, 1.0, true, false), To::Nobody);
    // Pressed again it is the page's, for as long as it is held.
    assert_eq!(offer(&mut last, RETURN, 2.0, false, false), NEW);
    assert_eq!(offer(&mut last, RETURN, 2.5, true, false), NEW);
    assert_eq!(offer(&mut last, (2, 36), 2.6, true, false), To::Nobody, "another page");
    // The page had Return last, then the address had the keys and its
    // Return gave them back.
    last = last.let_go();
    assert_eq!(offer(&mut last, RETURN, 4.0, true, false), To::Nobody);
    // The same when NyX took the key from the page, as an answer.
    assert_eq!(offer(&mut last, RETURN, 5.0, false, false), NEW);
    assert_eq!(offer(&mut last, RETURN, 6.0, false, true), To::Nyx);
    assert_eq!(offer(&mut last, RETURN, 6.5, true, false), To::Nobody);
    assert_eq!(offer(&mut last, (1, 0), 7.0, false, false), NEW);
    assert_eq!(offer(&mut last, RETURN, 7.5, true, false), To::Nobody);
}

#[test]
fn a_key_held_down_stays_with_who_got_it() {
    let mut last = LastPress::NONE;
    // The page had Esc; that something of NyX's opens is no reason to
    // take the rest of it.
    assert_eq!(offer(&mut last, (1, 53), 1.0, false, false), NEW);
    assert_eq!(offer(&mut last, (1, 53), 1.5, true, true), NEW);
    // One NyX has goes on being NyX's, also from before the page had
    // the keys: going through the tabs.
    assert_eq!(offer(&mut last, (1, 30), 2.0, false, true), To::Nyx);
    assert_eq!(offer(&mut last, (1, 30), 2.5, true, true), To::Nyx);
    last = last.let_go();
    assert_eq!(offer(&mut last, (2, 30), 3.0, true, true), To::Nyx);
    assert!(last.is_nyxs(3.0, 30));
}

#[test]
fn a_press_sent_round_again_goes_only_to_the_page_that_had_it() {
    let mut last = LastPress::NONE;
    assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), NEW);
    assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), AGAIN, "no second Return");
    // Not to NyX, though it has a use for it by now, nor to another page.
    assert_eq!(offer(&mut last, (1, 36), 5.0, false, true), AGAIN);
    assert_eq!(offer(&mut last, (2, 36), 5.0, false, false), To::Nobody);
    assert!(!last.is_nyxs(5.0, 36));
    // Another press, another key.
    assert!(last.is_nyxs(5.1, 36) && last.is_nyxs(5.0, 49));
    // NyX taking one in between does not lose the page's: ⌘C, then ⌘=.
    assert_eq!(offer(&mut last, (1, 24), 6.0, false, true), To::Nyx);
    assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), AGAIN);
    // Once another page has the keys, it does not get them.
    assert_eq!(offer(&mut last, (2, 0), 7.0, false, false), NEW);
    assert_eq!(offer(&mut last, (2, 36), 5.0, false, false), To::Nobody);
    assert_eq!(offer(&mut last, (2, 0), 7.0, false, false), AGAIN);
}

#[test]
fn a_page_that_hangs_types_nothing_in_nyx_however_much_it_was_sent() {
    let mut last = LastPress::NONE;
    let times = || (0..1000).map(|n| 5.0 + f64::from(n) * 0.03);
    for at in times() {
        assert_eq!(offer(&mut last, (1, 125), at, at > 5.0, false), NEW);
    }
    assert!(times().all(|at| !last.is_nyxs(at, 125)));
    // Also when the keys went to a page in between.
    assert!(times().all(|at| !last.let_go().is_nyxs(at, 125)));
    assert!(last.is_nyxs(40.0, 125), "pressed since");
}

#[test]
fn nyx_drops_no_press_of_another_program() {
    let mut last = LastPress::NONE;
    assert!(last.is_nyxs(0.0, 36) && last.is_nyxs(5.0, 36), "no page had any");
    assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), NEW);
    // Without a time, or with one from before any page had a key.
    assert!(last.is_nyxs(0.0, 36) && last.is_nyxs(1.0, 36));
    // Without a time every press is a new one, and is held as any other.
    assert_eq!(offer(&mut last, (1, 49), 0.0, false, false), NEW);
    assert_eq!(offer(&mut last, (1, 49), 0.0, false, false), NEW);
    assert_eq!(offer(&mut last, (1, 49), 0.0, true, false), NEW);
    assert_eq!(offer(&mut last, (1, 37), 0.0, false, true), To::Nyx);
    assert!(last.is_nyxs(0.0, 37));
}

#[test]
fn nyx_ignores_a_press_a_page_had_unless_it_is_handed_over() {
    let mut last = LastPress::NONE;
    offer(&mut last, (1, 11), 5.0, false, false);
    LAST_PRESS.set(last);
    assert!(!is_new_press(5.0, 11) && is_new_press(5.5, 11));
    offer(&mut last, (1, 11), 6.0, false, true);
    LAST_PRESS.set(last);
    assert!(is_new_press(6.0, 11), "a shortcut NyX takes from the page");
    assert!(!is_new_press(5.0, 11));
    // That the keys moved does not make the page's last press NyX's.
    offer(&mut last, (1, 11), 7.0, false, false);
    LAST_PRESS.set(last.let_go());
    assert!(!is_new_press(7.0, 11));
    LAST_PRESS.set(LastPress::NONE);
}

#[test]
fn a_press_sent_round_again_does_not_end_the_key_held_since() {
    let (a, b) = ((1, 0), (1, 11));
    let mut last = LastPress::NONE;
    offer(&mut last, a, 1.0, false, false);
    offer(&mut last, b, 1.1, false, false);
    assert_eq!(offer(&mut last, a, 1.0, false, false), AGAIN, "WebKit waits for it");
    assert_eq!(offer(&mut last, b, 1.6, true, false), NEW);
    // Nor does it undo that NyX took a key since.
    assert_eq!(offer(&mut last, (1, 37), 2.0, false, true), To::Nyx);
    assert_eq!(offer(&mut last, b, 1.1, false, false), AGAIN);
    assert_eq!(offer(&mut last, b, 2.5, true, false), To::Nobody);
}

#[test]
fn esc_is_the_input_methods_while_it_composes_in_the_page() {
    assert!(!leaves_composition(true, false), "Esc, Return and letters");
    assert!(leaves_composition(true, true), "a shortcut");
    assert!(leaves_composition(false, false));
    // The Esc that ended it, held down or sent round again, closes
    // nothing of NyX's either; the next one does.
    let mut last = LastPress::NONE;
    assert_eq!(offer(&mut last, (1, 53), 1.0, false, false), NEW);
    assert_eq!(offer(&mut last, (1, 53), 1.0, false, true), AGAIN);
    assert_eq!(offer(&mut last, (1, 53), 1.5, true, true), NEW);
    assert_eq!(offer(&mut last, (1, 53), 2.0, false, true), To::Nyx);
}

#[test]
fn a_view_knows_when_an_input_method_composes_in_it() {
    let view = stand_in();
    composes(&view, true);
    assert_eq!(entry(Retained::as_ptr(&view), |e| e.composing), Some(true));
    composes(&view, false);
    assert_eq!(entry(Retained::as_ptr(&view), |e| e.composing), Some(false));
}

#[test]
fn a_click_or_another_page_ends_what_was_composed() {
    let view = stand_in();
    let composing = || entry(Retained::as_ptr(&view), |e| e.composing);
    composes(&view, true);
    clicked(&view);
    assert_eq!(composing(), Some(true));
    pressed(&view);
    assert_eq!(composing(), Some(false));
    composes(&view, true);
    entry(Retained::as_ptr(&view), arrives);
    assert_eq!(composing(), Some(false));
}

#[test]
fn a_shortcut_is_the_same_key_on_every_layout() {
    let key = |with_all: &str, without: &str, code| key_chars(with_all, without.into(), code, true, false);
    let option = |with_all: &str, without: &str, code| key_chars(with_all, without.into(), code, true, true);
    // US: ⌘T, ⇧⌘T, ⌥⌘O, ⌥⌘. and those where Option types plain ASCII,
    // ⌥⌘N and ⌥⌘I.
    assert_eq!((key("t", "t", 17), key("t", "T", 17)), ("t".into(), "t".into()));
    assert_eq!((option("ø", "o", 31), option("≥", ".", 47)), ("o".into(), ".".into()));
    assert_eq!((option("~", "n", 45), option("^", "i", 34)), ("n".into(), "i".into()));
    // Russian, whether or not ⌘ gives Latin letters; and a dead key.
    assert_eq!((key("w", "ц", 13), key("ц", "ц", 13), key("", "", 13)), ("w".into(), "w".into(), "w".into()));
    // Dvorak, QWERTY under ⌘: the W key, and the comma.
    assert_eq!((key("w", ",", 13), key(",", "w", 43)), ("w".into(), ",".into()));
    // Return, Delete and the arrows are what they are, as is any key
    // without ⌘.
    for (chars, code) in [("\r", 36), ("\u{7f}", 51), ("\u{f702}", 123)] {
        assert_eq!(key(chars, chars, code), chars);
    }
    assert_eq!(key_chars("ц", "ц".into(), 13, false, false), "ц");
}

#[test]
fn editing_keys_are_those_of_an_edit_menu() {
    assert_eq!(edit_action("c", true, false, false, false), Some("copy:"));
    assert_eq!(edit_action("v", true, false, false, false), Some("paste:"));
    assert_eq!(edit_action("Z", true, true, false, false), Some("redo:"));
    assert_eq!(edit_action("C", true, true, false, false), None);
    assert_eq!(edit_action("c", false, false, false, true), None);
    assert_eq!(edit_action("c", true, false, true, false), None);
    assert_eq!(edit_action("t", true, false, false, false), None);
}
