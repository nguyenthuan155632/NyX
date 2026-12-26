use super::*;
use crate::doc::Doc;
use crate::input::Decoder;
use crate::reviewed::{Reviewed, Said, Show, digest};

const TEXT: &str = "fn a() {\n    retry();\n}\n\nfn b() {\n    retry();\n}\n";

fn editor(text: &str) -> Editor {
    let doc = Doc::from_bytes("pay.rs".into(), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(60, 12);
    ed
}

fn lines(start: u32, end: u32, text: &str) -> Reviewed {
    Reviewed { start, end, digest: digest(text.lines()) }
}

/// Sent as the app sends it: through the terminal.
fn show(ed: &mut Editor, show: Show) {
    for event in Decoder::new().feed(show.sequence().as_bytes()) {
        ed.handle(event, Instant::now());
    }
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

fn typed(ed: &mut Editor, text: &str) {
    ed.handle(Event::Paste(text.into()), Instant::now());
}

#[test]
fn the_lines_asked_for_are_marked_and_not_the_same_text_elsewhere() {
    let mut ed = editor(TEXT);
    let asked = lines(6, 6, "    retry();");
    show(&mut ed, Show::Lines(asked));
    assert_eq!(ed.marked(), Some(5..6), "the second of the two");
    assert_eq!(ed.said(), Some(Said { asked, same: true }));
    assert_eq!(ed.cursor_line(), 5);
    // The same text is at line 2, but line 3 is what was asked for.
    show(&mut ed, Show::Lines(lines(3, 3, "    retry();")));
    assert_eq!(ed.marked(), None);
    assert!(!ed.said().unwrap().same);
    assert_eq!(ed.cursor_line(), 2, "it goes there all the same");
}

#[test]
fn a_mark_changes_nothing_in_the_file() {
    let mut ed = editor(TEXT);
    typed(&mut ed, "// top\n");
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert!(!ed.modified());
    show(&mut ed, Show::Lines(lines(5, 7, "fn b() {\n    retry();\n}")));
    assert_eq!(ed.marked(), Some(4..7));
    assert_eq!(ed.doc.rope.to_string(), TEXT);
    assert!(!ed.modified());
    assert!(ed.sel.is_empty(), "nothing is selected: typing replaces nothing");
    // What was undone before can still be done again.
    key(&mut ed, Code::Char('z'), Mods::CMD | Mods::SHIFT);
    assert_eq!(ed.doc.rope.to_string(), format!("// top\n{TEXT}"));
    assert_eq!(ed.marked(), Some(5..8), "and the mark went down with its lines");
}

#[test]
fn unsaved_text_is_what_is_compared() {
    let mut ed = editor(TEXT);
    let asked = lines(2, 2, "    retry();");
    // Line 2 is edited and not saved: the file still has what was reviewed.
    ed.go_to(2, None);
    typed(&mut ed, "x");
    show(&mut ed, Show::Lines(asked));
    assert_eq!((ed.marked(), ed.said().unwrap().same), (None, false));
    assert!(ed.modified(), "the edit is kept");
    // Put back by hand, it is the same again.
    key(&mut ed, Code::Char('z'), Mods::CMD);
    show(&mut ed, Show::Lines(asked));
    assert_eq!(ed.marked(), Some(1..2));
    // And text that only the editor has can be what was reviewed.
    ed.go_to(1, None);
    typed(&mut ed, "new line\n");
    show(&mut ed, Show::Lines(lines(1, 1, "new line")));
    assert_eq!(ed.marked(), Some(0..1));
}

#[test]
fn a_mark_goes_with_an_edit_of_its_lines_with_esc_and_when_told() {
    let asked = lines(5, 6, "fn b() {\n    retry();");
    let marked = || {
        let mut ed = editor(TEXT);
        show(&mut ed, Show::Lines(asked));
        assert_eq!(ed.marked(), Some(4..6));
        ed
    };
    let mut ed = marked();
    typed(&mut ed, "x");
    assert_eq!((ed.marked(), ed.said()), (None, Some(Said { asked, same: false })), "edited: said so");
    key(&mut ed, Code::Char('z'), Mods::CMD);
    assert_eq!(ed.marked(), None, "undo does not bring it back");

    let mut ed = marked();
    key(&mut ed, Code::Esc, Mods::NONE);
    assert_eq!((ed.marked(), ed.said()), (None, None));

    let mut ed = marked();
    let at = ed.sel;
    show(&mut ed, Show::Nothing);
    assert_eq!((ed.marked(), ed.said(), ed.sel), (None, None, at));

    let mut ed = marked();
    show(&mut ed, Show::At(2, 5));
    assert_eq!((ed.marked(), ed.said(), ed.cursor_line(), ed.col_of(ed.sel.head)), (None, None, 1, 4));
}

#[test]
fn a_mark_past_the_end_or_of_a_file_with_a_byte_order_mark() {
    let mut ed = editor(TEXT);
    show(&mut ed, Show::Lines(lines(7, 90, "}")));
    assert_eq!((ed.marked(), ed.said().unwrap().same), (None, false));
    // Git has the mark in the first line; the editor keeps it apart.
    let mut ed = editor("\u{feff}first\r\nsecond\r\n");
    show(&mut ed, Show::Lines(lines(1, 2, "\u{feff}first\nsecond")));
    assert_eq!(ed.marked(), Some(0..2));
}

#[test]
fn a_question_and_a_search_are_not_lost_to_a_mark() {
    let mut ed = editor(TEXT);
    typed(&mut ed, "x");
    ed.close();
    assert!(ed.asking());
    show(&mut ed, Show::Lines(lines(5, 5, "fn b() {")));
    assert!(ed.asking(), "the question about unsaved changes stays");
    let mut ed = editor(TEXT);
    ed.open_find();
    show(&mut ed, Show::Nothing);
    assert_eq!(ed.mode, Mode::Find);
    show(&mut ed, Show::Lines(lines(5, 5, "fn b() {")));
    assert_eq!(ed.mode, Mode::Edit);
}
