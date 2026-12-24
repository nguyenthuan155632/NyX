//! The keys, the text fields, the shortcuts sheet and the footer.

use super::*;

/// Letters are off while a field has the keys; Esc leaves the field
/// first, and only then do they work again.
#[test]
fn fields_turn_letters_off() {
    let mut p = panel(12);
    keys(&mut p, &[ch("/"), ch("1"), ch("j"), ch("g"), ch("o")]);
    assert_eq!(p.field, Some(Field::Filter));
    assert_eq!(p.filters[2].text, "1jgo");
    assert_eq!(p.section, Section::Commits, "no section switch while typing");
    keys(&mut p, &[Key::Backspace, Key::Backspace, Key::Backspace]);
    assert_eq!(p.filters[2].text, "1");
    // The filter keeps "row 1", "row 10", "row 11": ↓ moves in them
    // from the field.
    p.key(&Key::Down, NONE);
    assert_eq!(selected(&p), Some(0));
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
    assert_eq!((p.field, p.keys()), (None, true), "Esc leaves the field, the panel keeps the keys");
    assert_eq!(p.filters[2].text, "1", "the filter stays");
    keys(&mut p, &[ch("j"), ch("j"), ch("j")]);
    assert_eq!(selected(&p), Some(2), "three rows match");
    // The filter again: ⌘V pastes its first line, ⌘A selects it all,
    // other ⌘ keys run as the app's shortcuts.
    p.key(&ch("/"), NONE);
    assert_eq!(p.key(&ch("v"), CMD), Outcome::Paste);
    p.paste("main\nnext");
    assert_eq!(p.filters[2].text, "1main");
    assert_eq!(p.key(&ch("a"), CMD), Outcome::Handled);
    p.key(&ch("x"), NONE);
    assert_eq!(p.filters[2].text, "x", "⌘A selected it all");
    assert_eq!(p.key(&ch("t"), CMD), Outcome::Unhandled, "other ⌘ keys run as shortcuts");
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::Handled);
    assert_eq!(p.key(&Key::Escape, NONE), Outcome::ToPanes);
}

/// The panel has no command field: ⌘K is the app's, from the list and
/// from the filter alike, and opens no field.
#[test]
fn cmd_k_is_not_the_panels() {
    let mut p = panel(3);
    assert_eq!(p.key(&ch("k"), CMD), Outcome::Unhandled);
    assert_eq!((p.field, p.editing()), (None, false));
    p.key(&ch("/"), NONE);
    assert_eq!(p.key(&ch("k"), CMD), Outcome::Unhandled);
    assert_eq!(p.field, Some(Field::Filter), "the filter keeps the keys");
    assert!(p.sheet_groups().iter().all(|g| g.rows.iter().all(|(k, _)| k.iter().all(|k| k != "⌘K"))), "the sheet lists no ⌘K");
    assert!(p.view(1.0).footer.iter().all(|h| h.keys.iter().all(|k| k != "⌘K")));
}

/// The window lets an input method compose only while a field of the
/// panel has the keys (`editing`): over the lists its letters would be
/// held back as composing text instead of acting.
#[test]
fn input_method_only_in_a_field() {
    let mut p = panel(5);
    assert!(p.keys() && !p.editing(), "the list takes letters as keys");
    p.key(&ch("/"), NONE);
    assert!(p.editing(), "the filter composes");
    p.key(&Key::Escape, NONE);
    assert!(p.keys() && !p.editing(), "out of the field, letters are keys again");
    p.key(&ch("/"), NONE);
    p.blur();
    assert!(!p.editing(), "the panes have the keys");
    p.click();
    assert!(p.keys() && !p.editing(), "a click on the panel leaves the field");
}

/// Committed text from an input method is typed into a field, or
/// taken letter by letter.
#[test]
fn input_method_text() {
    let mut p = panel(5);
    p.commit("jj");
    assert_eq!(selected(&p), Some(1));
    assert!(!p.preedit("ㅎ".into()), "no field to compose in");
    p.key(&ch("/"), NONE);
    assert!(p.preedit("ㅎ".into()));
    assert_eq!(p.view(1.0).filter.unwrap().preedit, Some((0, 3)));
    p.commit("한");
    assert_eq!(p.filters[2].text, "한");
    assert!(p.filters[2].preedit.is_empty());
    p.preedit("x".into());
    assert!(p.end_composition());
    assert!(!p.end_composition());
}

#[test]
fn screen_keys_go_through_the_seam() {
    let mut p = panel(3);
    let log = std::rc::Rc::default();
    p.set_screen(Section::Commits, Box::new(Sample { rows: 3, log: std::rc::Rc::clone(&log) }));
    p.key(&ch("j"), NONE);
    p.key(&ch("x"), NONE);
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
    // Keys no one takes stay in the panel; ⌘ keys no one takes are
    // the app's.
    assert_eq!(p.key(&ch("q"), NONE), Outcome::Handled);
    assert_eq!(p.key(&ch("w"), CMD), Outcome::Unhandled);
    p.key(&Key::Backspace, NONE);
    assert!(p.dialog.is_some());
    // The dialog takes the keys: j does not move, Return on Cancel
    // closes it, ⌘W is still the app's.
    assert_eq!(p.key(&ch("w"), CMD), Outcome::Unhandled);
    p.key(&ch("j"), NONE);
    assert_eq!(selected(&p), Some(0));
    p.key(&Key::Enter, NONE);
    assert!(p.dialog.is_none());
    p.key(&Key::Backspace, NONE);
    keys(&mut p, &[Key::Tab, Key::Tab, ch(" ")]);
    assert_eq!(p.dialog.as_ref().unwrap().focused(), Control::Check);
    p.key(&Key::Tab, NONE);
    p.key(&Key::Tab, NONE);
    assert_eq!(p.dialog.as_ref().unwrap().focused(), Control::Confirm);
    assert_eq!(p.key(&Key::Enter, NONE), Outcome::Handled);
    assert!(p.dialog.is_some(), "a plain Return does not delete");
    assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
    assert!(p.dialog.is_none());
    let log: std::cell::Ref<Log> = log.borrow();
    assert_eq!(log.keys, ["x on Some(0)", "⌘↩"]);
    assert_eq!(log.confirmed, [("delete".to_string(), true, 0)]);
}

#[test]
fn the_sheet_opens_scrolls_and_closes() {
    let mut p = panel(3);
    p.set_window(1440.0, 400.0);
    p.key(&ch("?"), NONE);
    assert_eq!(p.sheet, Some(0.0));
    p.key(&ch("j"), NONE);
    assert_eq!(p.sheet, Some(SHEET_ROW));
    p.key(&Key::End, NONE);
    let most = sheet_height(&p.sheet_groups()) - p.sheet_room();
    assert!(most > 0.0);
    assert_eq!(p.sheet, Some(most), "it does not fit in a short window");
    p.scroll(-10_000.0);
    assert_eq!(p.sheet, Some(0.0));
    assert_eq!(selected(&p), None, "the list did not move under it");
    assert_eq!(p.key(&ch("?"), NONE), Outcome::Handled);
    assert_eq!(p.sheet, None);
    p.key(&ch("?"), NONE);
    p.key(&Key::Escape, NONE);
    assert_eq!((p.sheet, p.keys()), (None, true), "Esc closes the sheet first");
}

/// In the narrow panel a row too long for its column is wrapped onto
/// a second line, not cut with "…": each line fits, the words are all
/// there, and the sheet is that much taller (it scrolls to its end).
#[test]
fn long_sheet_rows_wrap_in_the_narrow_panel() {
    let mut p = panel(3);
    let wide = p.sheet_groups();
    p.set_window(900.0, 700.0);
    let narrow = p.sheet_groups();
    let rows = |gs: &[SheetGroup]| gs.iter().flat_map(|g| g.rows.iter().map(|r| r.1.clone())).collect::<Vec<_>>();
    let (wide_rows, narrow_rows) = (rows(&wide), rows(&narrow));
    assert_eq!(wide_rows.len(), narrow_rows.len());
    let wrapped: Vec<_> = wide_rows.iter().zip(&narrow_rows).filter(|(_, n)| n.contains('\n')).collect();
    assert!(!wrapped.is_empty(), "some row is too long at 520: {narrow_rows:?}");
    for (one, two) in wrapped {
        assert_eq!(two.split_whitespace().collect::<Vec<_>>(), one.split_whitespace().collect::<Vec<_>>(), "nothing left out");
    }
    let room = p.body_size().0 - 32.0 - 84.0;
    for l in narrow.iter().flat_map(|g| &g.rows).flat_map(|(_, w)| w.split('\n')) {
        assert!(markdown::ui_width(l, 13.0) <= room + 0.01, "{l:?} wider than {room}");
    }
    assert!(sheet_height(&narrow) > sheet_height(&wide));
}

#[test]
fn the_footer_follows_what_has_the_keys() {
    let mut p = panel(3);
    let words = |p: &Panel| p.view(1.0).footer.iter().map(|h| h.word.clone()).collect::<Vec<_>>();
    assert_eq!(words(&p), ["move", "open", "filter", "shortcuts"]);
    p.key(&ch("/"), NONE);
    assert_eq!(words(&p).last().map(String::as_str), Some("leave the field"));
    p.key(&Key::Escape, NONE);
    p.key(&ch("?"), NONE);
    assert_eq!(words(&p)[0], "scroll");
    p.key(&Key::Escape, NONE);
    p.key(&Key::Backspace, NONE);
    assert_eq!(words(&p), ["next", "cancel", "delete"]);
}

/// A key held down repeats; the repeats confirm no dialog, whether its
/// first press opened it or a job's answer did while it was held, and
/// run no screen's ⌘ key (a merge, a commit, a comment sent). Only a
/// fresh press or a click confirms.
#[test]
fn a_held_key_never_confirms() {
    let mut p = panel(3);
    let log = std::rc::Rc::default();
    p.set_screen(Section::Commits, Box::new(Sample { rows: 3, log: std::rc::Rc::clone(&log) }));
    // The screen's own ⌘↩, held: once.
    assert_eq!(p.key(&Key::Enter, CMD), Outcome::Handled);
    assert_eq!(p.held(&Key::Enter, CMD), Outcome::Unhandled, "the app's, whose ⌘↩ does not repeat");
    assert_eq!(log.borrow().keys, ["⌘↩"]);
    // ⌫ opens the delete dialog; ⌘⌫ held over it deletes nothing.
    p.key(&Key::Backspace, NONE);
    for _ in 0..5 {
        p.held(&Key::Backspace, CMD);
        p.held(&Key::Enter, CMD);
        p.held(&Key::Enter, NONE);
        p.held(&ch(" "), NONE);
    }
    assert!(p.dialog.is_some());
    assert!(log.borrow().confirmed.is_empty());
    // The seam itself: whatever key a dialog takes, a repeat of it
    // confirms nothing.
    p.repeating = true;
    assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
    p.repeating = false;
    assert!(p.dialog.is_some() && log.borrow().confirmed.is_empty());
    // A fresh press does.
    assert_eq!(p.key(&Key::Backspace, CMD), Outcome::Handled);
    assert!(p.dialog.is_none());
    assert_eq!(log.borrow().confirmed.len(), 1);
    // A dialog a job's answer opens while ⌘⌫ is held: the same.
    p.apply_in(Section::Commits, Reply::Confirm(confirm_delete("delete", "topic", "Loses a commit.", None)));
    p.held(&Key::Backspace, CMD);
    assert!(p.dialog.is_some());
    assert_eq!(p.click_dialog(Control::Confirm), Outcome::Handled);
    assert!(p.dialog.is_none());
    assert_eq!(log.borrow().confirmed.len(), 2);
}

/// Held down, moving, typing and deleting in a field repeat; keys that
/// open, close or switch do not.
#[test]
fn held_keys_move_and_type() {
    let mut p = panel(6);
    p.held(&ch("j"), NONE);
    p.held(&ch("j"), NONE);
    p.held(&Key::Down, NONE);
    assert_eq!(selected(&p), Some(2));
    p.held(&Key::Enter, NONE);
    assert_eq!(p.stacks[2].depth(), 1, "↩ held opens nothing");
    p.held(&ch("/"), NONE);
    p.held(&ch("?"), NONE);
    assert_eq!((p.field, p.sheet), (None, None));
    assert_eq!(p.held(&Key::Escape, NONE), Outcome::Handled, "Esc held gives nothing back");
    assert!(p.keys());
    p.key(&ch("/"), NONE);
    for k in ["r", "o", "o", "w"] {
        p.held(&ch(k), NONE);
    }
    p.held(&Key::Backspace, NONE);
    assert_eq!(p.filters[2].text, "roo");
    p.held(&Key::Backspace, CMD);
    assert_eq!(p.filters[2].text, "roo", "⌘⌫ deletes the line once");
    assert_eq!(p.held(&ch("v"), CMD), Outcome::Unhandled, "⌘V held pastes once");
}
