//! Soft wrap, scrolling and find: the cursor stays in view, on whole
//! graphemes, and the character under it is drawn.

use std::path::PathBuf;
use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options, Sel};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};

fn editor(text: &str, wrap: bool, w: usize, h: usize) -> Editor {
    let doc = Doc::from_bytes(PathBuf::from("a.txt"), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(wrap), ..Options::default() });
    ed.resize(w, h);
    ed
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

fn cursor_in_view(ed: &Editor) -> bool {
    let (line, row, _) = ed.visual(ed.sel.head);
    ed.screen_row((line, row)).is_some()
}

/// Typing over a selection the same text (here Enter over a selected line
/// break) moves the cursor past it but does not scroll to it: `commit`
/// returns before `scroll_to_cursor` when nothing changed.
#[test]
fn typing_the_selected_text_again_keeps_the_cursor_in_view() {
    for wrap in [false, true] {
        let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
        let mut ed = editor(&text, wrap, 40, 5); // three text rows
        // The line break after line 3 selected backwards, the cursor at the
        // end of line 3, the last row shown.
        ed.go_to(4, Some(1));
        key(&mut ed, Code::Left, Mods::SHIFT);
        ed.handle(Event::Mouse(Mouse { kind: MouseKind::WheelUp, button: 0, col: 10, row: 2, mods: Mods::NONE }), Instant::now());
        assert_eq!((ed.top, ed.top_row), (0, 0));
        assert!(cursor_in_view(&ed));
        key(&mut ed, Code::Enter, Mods::NONE);
        assert_eq!(ed.sel, Sel::at(ed.doc.rope.line_to_char(3)));
        assert!(
            cursor_in_view(&ed),
            "wrap {wrap}: the cursor went to line 4 but the view stayed at {:?}",
            (ed.top, ed.top_row)
        );
    }
}

/// Find selects a match that ends (or starts) inside a grapheme cluster:
/// "e" in "e\u{301}" (é written with a combining accent), or the first
/// flag of two plus half of the second. The cursor then sits between a
/// letter and its accent; typing splits the cluster.
#[test]
fn find_does_not_put_the_cursor_inside_a_cluster() {
    let mut ed = editor("cafe\u{301} x\n", true, 40, 6);
    key(&mut ed, Code::Char('f'), Mods::CMD);
    ed.handle(Event::Paste("cafe".into()), Instant::now());
    let head = ed.sel.head;
    let (start, end) = (ed.sel.range().start, ed.sel.range().end);
    // "cafe" is not a match: its last letter has an accent.
    assert!(
        ed.find.matches.is_empty(),
        "find matched {start}..{end} (head {head}), which ends between `e` and U+0301"
    );
}

/// Half of one flag and half of the next is no match; a whole flag is.
#[test]
fn find_matches_whole_flags_only() {
    let mut ed = editor("🇻🇳🇫🇷 x\n", true, 40, 6);
    key(&mut ed, Code::Char('f'), Mods::CMD);
    ed.handle(Event::Paste("🇳🇫".into()), Instant::now());
    assert!(ed.find.matches.is_empty(), "{:?}", ed.find.matches);
    key(&mut ed, Code::Esc, Mods::NONE);
    key(&mut ed, Code::Char('f'), Mods::CMD);
    key(&mut ed, Code::Backspace, Mods::CMD);
    ed.handle(Event::Paste("🇫🇷".into()), Instant::now());
    assert_eq!(ed.find.matches, vec![2..4]);
    // And the accented word as a whole.
    let mut ed = editor("cafe\u{301} cafe x\n", true, 40, 6);
    key(&mut ed, Code::Char('f'), Mods::CMD);
    ed.handle(Event::Paste("cafe".into()), Instant::now());
    assert_eq!(ed.find.matches, vec![6..10]);
}

/// Not wrapping, the view scrolls sideways so the cursor's column is in
/// view, but not the whole character under it: a wide character there is
/// cut by the edge and drawn as a blank, and the cursor blinks on an empty
/// cell. (Found by toggling ⌥Z off in wrap_model.rs.)
#[test]
fn a_wide_character_under_the_cursor_at_the_right_edge_is_drawn() {
    // Ten columns: six for the line numbers, four for the text.
    let mut ed = editor("aaaa日b\n", false, 10, 4);
    for _ in 0..4 {
        key(&mut ed, Code::Right, Mods::NONE);
    }
    let mut term = nyx_vt::Terminal::new(10, 4, nyx_vt::Config::default());
    let mut out = Vec::new();
    nyx_edit::view::Screen::new("~".into()).draw(&mut ed, &mut out);
    term.advance(&out);
    let c = term.cursor();
    let under = term.viewport_row(c.line).cells()[c.col].ch;
    assert_eq!(under, '日', "the cursor (left {}) sits on {under:?}, where 日 is", ed.left);
}

/// One text column, wrapping: the end of a line, after its last
/// character, gets a row of its own, so the cursor there shows.
#[test]
fn the_cursor_at_the_end_of_a_line_shows_in_one_column() {
    // Seven columns: six for the line numbers, one for the text.
    let mut ed = editor("ab\ncd\n", true, 7, 8);
    assert_eq!(ed.text_cols(), 1);
    key(&mut ed, Code::End, Mods::NONE);
    key(&mut ed, Code::End, Mods::NONE);
    assert_eq!(ed.sel.head, 2);
    assert!(cursor_in_view(&ed));
    let mut term = nyx_vt::Terminal::new(7, 8, nyx_vt::Config::default());
    let mut out = Vec::new();
    nyx_edit::view::Screen::new("~".into()).draw(&mut ed, &mut out);
    term.advance(&out);
    assert!(term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR), "the cursor is hidden");
    assert_eq!((term.cursor().line, term.cursor().col), (3, 6));
}
