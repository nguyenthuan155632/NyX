use super::*;
use crate::doc::Doc;
use crate::input::Decoder;

fn editor(name: &str, text: &str) -> Editor {
    let doc = Doc::from_bytes(name.into(), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(80, 24);
    ed
}

fn text(ed: &Editor) -> String {
    ed.doc.rope.to_string()
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

fn typed(ed: &mut Editor, s: &str) {
    for c in s.chars() {
        let code = match c {
            '\n' => Code::Enter,
            '\t' => Code::Tab,
            c => Code::Char(c),
        };
        key(ed, code, Mods::NONE);
    }
}

/// Feeds raw terminal bytes, as the terminal layer does.
fn bytes(ed: &mut Editor, b: &[u8]) {
    let mut d = Decoder::new();
    let mut events = d.feed(b);
    events.extend(d.flush());
    for e in events {
        ed.handle(e, Instant::now());
    }
}

/// The cursor as (line, char column).
fn at(ed: &Editor) -> (usize, usize) {
    let line = ed.cursor_line();
    (line, ed.sel.head - ed.doc.rope.line_to_char(line))
}

const CMD: Mods = Mods::CMD;
const SHIFT: Mods = Mods::SHIFT;
const ALT: Mods = Mods::ALT;

#[test]
fn typing_replaces_the_selection() {
    let mut ed = editor("a.txt", "hello world");
    typed(&mut ed, "Oh, ");
    assert_eq!(text(&ed), "Oh, hello world");
    key(&mut ed, Code::Right, SHIFT | ALT);
    typed(&mut ed, "bye");
    assert_eq!(text(&ed), "Oh, bye world");
    assert!(ed.modified());
}

#[test]
fn undo_groups_typing_and_redo_restores() {
    let mut ed = editor("a.txt", "");
    typed(&mut ed, "one two");
    key(&mut ed, Code::Left, Mods::NONE);
    typed(&mut ed, "X");
    assert_eq!(text(&ed), "one twXo");
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "one two");
    // All the typing before the move is one step.
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "");
    assert!(!ed.modified());
    key(&mut ed, Code::Char('z'), CMD | SHIFT);
    assert_eq!(text(&ed), "one two");
    assert_eq!(ed.sel, Sel::at(7));
    key(&mut ed, Code::Char('z'), CMD | SHIFT);
    assert_eq!(text(&ed), "one twXo");
    // Backspaces in a row are one step too, apart from the typing.
    key(&mut ed, Code::End, Mods::NONE);
    key(&mut ed, Code::Backspace, Mods::NONE);
    key(&mut ed, Code::Backspace, Mods::NONE);
    assert_eq!(text(&ed), "one tw");
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "one twXo");
    // New typing drops what could be redone.
    typed(&mut ed, "!");
    key(&mut ed, Code::Char('z'), CMD | SHIFT);
    assert_eq!(text(&ed), "one twXo!");
}

#[test]
fn enter_ends_a_typing_group() {
    let mut ed = editor("a.txt", "");
    typed(&mut ed, "ab\ncd");
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "ab\n");
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "ab");
}

#[test]
fn paste_is_one_step_and_normalises_line_breaks() {
    let mut ed = editor("a.txt", "x");
    key(&mut ed, Code::End, Mods::NONE);
    bytes(&mut ed, b"\x1b[200~a\r\nb\rc\x1b[201~");
    assert_eq!(text(&ed), "xa\nb\nc");
    key(&mut ed, Code::Char('z'), CMD);
    assert_eq!(text(&ed), "x");
}

#[test]
fn saving_marks_unmodified_and_undo_past_it_modifies() {
    let dir = std::env::temp_dir().join(format!("nyx-edit-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("s.txt");
    std::fs::write(&path, "a\r\nb\r\n").unwrap();
    let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
    ed.resize(80, 24);
    typed(&mut ed, "x");
    bytes(&mut ed, b"\x1b[115;9u");
    assert!(!ed.modified());
    assert_eq!(ed.message.as_ref().map(|m| m.0.as_str()), Some("Saved"));
    assert_eq!(std::fs::read(&path).unwrap(), b"xa\r\nb\r\n");
    // Typing after a save starts a new step.
    typed(&mut ed, "y");
    key(&mut ed, Code::Char('z'), CMD);
    assert!(!ed.modified());
    key(&mut ed, Code::Char('z'), CMD);
    assert!(ed.modified());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn moving_by_grapheme_word_line_and_document() {
    let mut ed = editor("a.txt", "e\u{301}日 foo_bar, baz\n  second line\nend");
    key(&mut ed, Code::Right, Mods::NONE);
    assert_eq!(at(&ed), (0, 2));
    key(&mut ed, Code::Right, Mods::NONE);
    assert_eq!(at(&ed), (0, 3));
    key(&mut ed, Code::Right, ALT);
    assert_eq!(at(&ed), (0, 11));
    key(&mut ed, Code::Right, ALT);
    assert_eq!(at(&ed), (0, 16));
    key(&mut ed, Code::Left, ALT);
    assert_eq!(at(&ed), (0, 13));
    // Over the line break.
    key(&mut ed, Code::Right, CMD);
    key(&mut ed, Code::Right, ALT);
    assert_eq!(at(&ed), (1, 8));
    // Cmd+Left goes to the first non-blank, then to the line's start.
    key(&mut ed, Code::Left, CMD);
    assert_eq!(at(&ed), (1, 2));
    key(&mut ed, Code::Left, CMD);
    assert_eq!(at(&ed), (1, 0));
    key(&mut ed, Code::Down, CMD);
    assert_eq!(at(&ed), (2, 3));
    key(&mut ed, Code::Up, CMD | SHIFT);
    assert_eq!(ed.sel, Sel { anchor: ed.doc.rope.len_chars(), head: 0 });
    // Left with a selection collapses it to its start.
    key(&mut ed, Code::Right, Mods::NONE);
    assert_eq!(ed.sel, Sel::at(ed.doc.rope.len_chars()));
}

#[test]
fn up_and_down_keep_the_column_across_wide_characters() {
    let mut ed = editor("a.txt", "abcdef\n日本語\nab\nabcdef");
    key(&mut ed, Code::Right, Mods::NONE);
    key(&mut ed, Code::Right, Mods::NONE);
    key(&mut ed, Code::Right, Mods::NONE);
    // Column 3 is the right half of 本: the cursor goes before it.
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (1, 1));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (2, 2));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (3, 3));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (3, 6));
    key(&mut ed, Code::Up, SHIFT);
    assert_eq!(ed.sel.anchor, ed.doc.rope.len_chars());
    assert_eq!(at(&ed), (2, 2));
}

#[test]
fn deleting_words_lines_and_graphemes() {
    let mut ed = editor("a.txt", "let foo = bar👍🏽;");
    key(&mut ed, Code::End, Mods::NONE);
    key(&mut ed, Code::Backspace, Mods::NONE);
    key(&mut ed, Code::Backspace, Mods::NONE);
    // The emoji with its skin tone goes in one.
    assert_eq!(text(&ed), "let foo = bar");
    key(&mut ed, Code::Backspace, ALT);
    assert_eq!(text(&ed), "let foo = ");
    key(&mut ed, Code::Backspace, CMD);
    assert_eq!(text(&ed), "");
    let mut ed = editor("a.txt", "ab\ncd");
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Backspace, CMD);
    assert_eq!(text(&ed), "abcd");
    key(&mut ed, Code::Delete, ALT);
    assert_eq!(text(&ed), "ab");
}

#[test]
fn enter_keeps_indentation_and_backspace_takes_a_level() {
    let mut ed = editor("a.rs", "fn a() {\n    let x = 1;\n}\n");
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::End, Mods::NONE);
    typed(&mut ed, "\nlet y");
    assert_eq!(text(&ed), "fn a() {\n    let x = 1;\n    let y\n}\n");
    key(&mut ed, Code::Left, CMD);
    key(&mut ed, Code::Backspace, Mods::NONE);
    assert_eq!(text(&ed), "fn a() {\n    let x = 1;\nlet y\n}\n");
}

#[test]
fn tab_and_shift_tab() {
    let mut ed = editor("a.txt", "a\n    b\n\nc\n");
    key(&mut ed, Code::Tab, Mods::NONE);
    assert_eq!(text(&ed), "    a\n    b\n\nc\n");
    // A selection of several lines indents them, blank lines left alone,
    // and stays on whole lines.
    key(&mut ed, Code::Up, CMD);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Tab, Mods::NONE);
    assert_eq!(text(&ed), "        a\n        b\n\n    c\n");
    assert_eq!(ed.sel, Sel { anchor: 0, head: ed.doc.rope.line_to_char(4) });
    key(&mut ed, Code::Tab, SHIFT);
    key(&mut ed, Code::Tab, SHIFT);
    assert_eq!(text(&ed), "a\nb\n\nc\n");
    // Tabs in a file indented with tabs.
    let mut ed = editor("a.c", "x {\n\ty;\n\tz;\n}\n");
    key(&mut ed, Code::Tab, Mods::NONE);
    assert_eq!(text(&ed), "\tx {\n\ty;\n\tz;\n}\n");
    key(&mut ed, Code::Tab, SHIFT);
    assert_eq!(text(&ed), "x {\n\ty;\n\tz;\n}\n");
}

#[test]
fn comments_toggle_per_language() {
    let mut ed = editor("a.rs", "fn a() {\n    x();\n\n    y();\n}\n");
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Down, SHIFT);
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "fn a() {\n    // x();\n\n    // y();\n}\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "fn a() {\n    x();\n\n    y();\n}\n");

    let mut ed = editor("a.py", "x = 1\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "# x = 1\n");
    // The cursor stays on the same text.
    assert_eq!(at(&ed), (0, 2));

    let mut ed = editor("a.sql", "select 1;\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "-- select 1;\n");

    let mut ed = editor("a.css", "  a { b: c; }\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "  /* a { b: c; } */\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "  a { b: c; }\n");

    let mut ed = editor("a.html", "<p>hi</p>\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "<!-- <p>hi</p> -->\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "<p>hi</p>\n");

    let mut ed = editor("a.json", "{}\n");
    key(&mut ed, Code::Char('/'), CMD);
    assert_eq!(text(&ed), "{}\n");
    assert!(ed.message.is_some());
}

#[test]
fn find_is_smart_about_case_wraps_and_counts() {
    let mut ed = editor("a.txt", "Foo foo\nbar FOO\nfoo");
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Char('f'), CMD);
    typed(&mut ed, "foo");
    assert_eq!(ed.find.matches.len(), 4);
    // The first match after the cursor.
    assert_eq!(ed.find.current, Some(2));
    assert_eq!(ed.sel, Sel { anchor: 12, head: 15 });
    key(&mut ed, Code::Enter, Mods::NONE);
    assert_eq!(ed.find.current, Some(3));
    key(&mut ed, Code::Enter, Mods::NONE);
    assert_eq!(ed.find.current, Some(0));
    key(&mut ed, Code::Enter, SHIFT);
    assert_eq!(ed.find.current, Some(3));
    // An uppercase letter makes it exact.
    key(&mut ed, Code::Backspace, CMD);
    typed(&mut ed, "FOO");
    assert_eq!(ed.find.matches, vec![12..15]);
    key(&mut ed, Code::Esc, Mods::NONE);
    assert_eq!(ed.mode, Mode::Edit);
    assert_eq!(ed.sel, Sel { anchor: 12, head: 15 });
    // Cmd+G keeps going after the field is closed.
    bytes(&mut ed, b"\x1b[103;9u");
    assert_eq!(ed.sel, Sel { anchor: 12, head: 15 });
    // Case folding keeps offsets for non-ASCII text.
    let mut ed = editor("a.txt", "ÀB àb Àb");
    key(&mut ed, Code::Char('f'), CMD);
    typed(&mut ed, "àb");
    assert_eq!(ed.find.matches, vec![0..2, 3..5, 6..8]);
}

#[test]
fn go_to_line() {
    let mut ed = editor("a.txt", &"x\n".repeat(100));
    bytes(&mut ed, b"\x1b[108;9u50\r");
    assert_eq!(at(&ed), (49, 0));
    assert!(ed.top <= 49 && 49 < ed.top + ed.text_rows());
    bytes(&mut ed, b"\x0712:2\r");
    assert_eq!(at(&ed), (11, 1));
    bytes(&mut ed, b"\x079999\r");
    assert_eq!(at(&ed), (100, 0));
}

#[test]
fn copy_cut_and_select_all() {
    let mut ed = editor("a.txt", "one\ntwo\n");
    bytes(&mut ed, b"\x1b[99;9u");
    // Nothing selected: the whole line.
    assert_eq!(ed.clipboard.take().as_deref(), Some("one\n"));
    bytes(&mut ed, b"\x1b[1;2C\x1b[1;2C\x1b[120;9u");
    assert_eq!(ed.clipboard.take().as_deref(), Some("on"));
    assert_eq!(text(&ed), "e\ntwo\n");
    bytes(&mut ed, b"\x1b[97;9u\x1b[99;9u");
    assert_eq!(ed.clipboard.take().as_deref(), Some("e\ntwo\n"));
}

#[test]
fn closing_asks_about_unsaved_changes() {
    let mut ed = editor("a.txt", "x");
    bytes(&mut ed, b"\x1b[119;9u");
    assert!(ed.quit);
    let mut ed = editor("a.txt", "x");
    typed(&mut ed, "y");
    bytes(&mut ed, b"\x1b[119;9u");
    assert!(!ed.quit);
    assert_eq!(ed.mode, Mode::Close);
    key(&mut ed, Code::Esc, Mods::NONE);
    assert_eq!(ed.mode, Mode::Edit);
    bytes(&mut ed, b"\x1b[119;9ud");
    assert!(ed.quit);
    // Enter saves; when saving fails it stays.
    let mut ed = Editor::new(Doc::empty("/nonexistent-nyx/x.txt".into()), Options::default());
    typed(&mut ed, "y");
    bytes(&mut ed, b"\x1b[119;9u\r");
    assert!(!ed.quit);
    assert_eq!(ed.message.as_ref().map(|m| m.1), Some(Tone::Error));
}

#[test]
fn mouse_clicks_drags_and_wheel() {
    let mut ed = editor("a.txt", "alpha beta gamma\nsecond line\n");
    let g = ed.gutter() + 1;
    // A click on row 1 (the first text row), column 8 of the text.
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<0;{};2m", g + 8, g + 8).as_bytes());
    assert_eq!(at(&ed), (0, 8));
    // Double click: the word.
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<0;{};2m", g + 8, g + 8).as_bytes());
    assert_eq!(ed.sel, Sel { anchor: 6, head: 10 });
    // Triple: the line.
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<0;{};2m", g + 8, g + 8).as_bytes());
    assert_eq!(ed.sel, Sel { anchor: 0, head: 17 });
    // Drag.
    let mut ed = editor("a.txt", "alpha beta gamma\nsecond line\n");
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<32;{};3M\x1b[<0;{};3m", g + 2, g + 3, g + 3).as_bytes());
    assert_eq!(ed.sel, Sel { anchor: 2, head: 20 });
    // Shift-click extends.
    bytes(&mut ed, format!("\x1b[<4;{};2M\x1b[<4;{};2m", g + 10, g + 10).as_bytes());
    assert_eq!(ed.sel, Sel { anchor: 2, head: 10 });
    // The wheel scrolls without moving the cursor.
    let mut ed = editor("a.txt", &"x\n".repeat(200));
    bytes(&mut ed, b"\x1b[<65;5;5M\x1b[<65;5;5M");
    assert_eq!(ed.top, 6);
    assert_eq!(at(&ed), (0, 0));
    bytes(&mut ed, b"\x1b[<64;5;5M");
    assert_eq!(ed.top, 3);
}

#[test]
fn horizontal_scroll_follows_the_cursor() {
    let mut ed = editor("a.txt", &"x".repeat(300));
    ed.set_wrap(false);
    ed.resize(40, 10);
    key(&mut ed, Code::End, Mods::NONE);
    let cols = ed.text_cols();
    assert!(ed.left > 0 && 300 < ed.left + cols);
    key(&mut ed, Code::Home, Mods::NONE);
    assert_eq!(ed.left, 0);
}

#[test]
fn new_file_is_made_on_save() {
    let dir = std::env::temp_dir().join(format!("nyx-edit-new-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("fresh.md");
    let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
    assert!(ed.doc.new_file);
    typed(&mut ed, "# hi\n");
    assert!(ed.save());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# hi\n");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Random edits keep undo and redo exact.
#[test]
fn undo_redo_round_trip_random_edits() {
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut ed = editor("a.rs", "fn main() {\n    println!(\"hi\");\n}\n");
    let mut history = vec![text(&ed)];
    let keys = [
        Code::Char('a'),
        Code::Char('日'),
        Code::Enter,
        Code::Tab,
        Code::Backspace,
        Code::Delete,
        Code::Left,
        Code::Right,
        Code::Up,
        Code::Down,
    ];
    for _ in 0..500 {
        let code = keys[rnd(keys.len())];
        let mods = if rnd(4) == 0 { SHIFT } else { Mods::NONE };
        key(&mut ed, code, mods);
        if history.last() != Some(&text(&ed)) {
            history.push(text(&ed));
        }
    }
    let end = text(&ed);
    while !ed.undo.is_empty() {
        key(&mut ed, Code::Char('z'), CMD);
    }
    assert_eq!(text(&ed), history[0]);
    while !ed.redo.is_empty() {
        key(&mut ed, Code::Char('z'), CMD | SHIFT);
    }
    assert_eq!(text(&ed), end);
}

// ----- wrapping ------------------------------------------------------------------

/// An editor wrapping at 10 text columns (9 for text, one for the cursor).
fn wrapped(text: &str) -> Editor {
    let doc = Doc::from_bytes("a.md".into(), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(16, 10);
    assert!(ed.wrap && ed.text_cols() == 10);
    ed
}

#[test]
fn prose_wraps_and_code_does_not() {
    let make = |name: &str, wrap: Option<bool>| {
        let doc = Doc::from_bytes(name.into(), b"x".to_vec()).unwrap();
        Editor::new(doc, Options { wrap, ..Options::default() }).wrap
    };
    assert!(make("notes.md", None));
    assert!(make("notes.txt", None));
    assert!(make("README", None));
    assert!(!make("main.rs", None));
    assert!(!make("notes.md", Some(false)));
    assert!(make("main.rs", Some(true)));
    // Option+Z toggles, as NyX sends it with Option as Alt.
    let mut ed = editor("main.rs", "x");
    bytes(&mut ed, b"\x1bz");
    assert!(ed.wrap);
    bytes(&mut ed, b"\x1bz");
    assert!(!ed.wrap);
}

#[test]
fn up_and_down_move_by_wrapped_row() {
    // Rows: "aaaa bbbb " and "cccc dddd".
    let mut ed = wrapped("aaaa bbbb cccc dddd\nshort\n");
    assert_eq!(ed.layout(0).starts, [0, 10]);
    key(&mut ed, Code::Right, Mods::NONE);
    key(&mut ed, Code::Right, Mods::NONE);
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (0, 12));
    assert_eq!(ed.visual(ed.sel.head), (0, 1, 2));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (1, 2));
    key(&mut ed, Code::Up, Mods::NONE);
    assert_eq!(at(&ed), (0, 12));
    key(&mut ed, Code::Up, Mods::NONE);
    assert_eq!(at(&ed), (0, 2));
    // The column is kept across a shorter row.
    let mut ed = wrapped("aaaa bbbb cc\nxxxxxxx\n");
    key(&mut ed, Code::End, Mods::NONE); // end of the first row, before its blank
    assert_eq!(at(&ed), (0, 9));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (0, 12));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (1, 7));
    // Shift extends across rows.
    key(&mut ed, Code::Up, SHIFT);
    assert_eq!(ed.sel, Sel { anchor: 20, head: 12 });
}

#[test]
fn home_and_end_go_to_the_row_then_the_line() {
    let mut ed = wrapped("  aaaa bbbb cccc dddd\n");
    // Rows: "  aaaa ", "  bbbb ", "  cccc ", "  dddd" (continuation rows keep
    // the indentation).
    assert_eq!(ed.layout(0).starts, [0, 7, 12, 17]);
    ed.go_to(1, Some(15)); // in "cccc"
    assert_eq!(ed.visual(ed.sel.head).1, 2);
    key(&mut ed, Code::Home, Mods::NONE);
    assert_eq!(at(&ed), (0, 12));
    key(&mut ed, Code::Home, Mods::NONE);
    assert_eq!(at(&ed), (0, 2));
    key(&mut ed, Code::Home, Mods::NONE);
    assert_eq!(at(&ed), (0, 0));
    ed.go_to(1, Some(9));
    key(&mut ed, Code::Right, CMD);
    assert_eq!(at(&ed), (0, 11)); // before the row's blank
    key(&mut ed, Code::Right, CMD);
    assert_eq!(at(&ed), (0, 21));
    key(&mut ed, Code::Left, CMD | SHIFT);
    assert_eq!(at(&ed), (0, 17));
    assert_eq!(ed.sel.range(), 17..21);
}

#[test]
fn clicks_land_on_wrapped_rows() {
    let mut ed = wrapped("aaaa bbbb cccc dddd\nshort\n");
    let g = ed.gutter() + 1;
    // Text row 2 is the line's second row.
    bytes(&mut ed, format!("\x1b[<0;{};3M\x1b[<0;{};3m", g + 3, g + 3).as_bytes());
    assert_eq!(at(&ed), (0, 13));
    // Past the end of a row that is not the last: before its blank.
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<0;{};2m", g + 9, g + 9).as_bytes());
    assert_eq!(at(&ed), (0, 9));
    // Row 3 is the next line.
    bytes(&mut ed, format!("\x1b[<0;{};4M\x1b[<0;{};4m", g + 2, g + 2).as_bytes());
    assert_eq!(at(&ed), (1, 2));
    // A drag from the first row to the second line.
    bytes(&mut ed, format!("\x1b[<0;{};2M\x1b[<32;{};4M\x1b[<0;{};4m", g + 1, g + 3, g + 3).as_bytes());
    assert_eq!(ed.sel, Sel { anchor: 1, head: 23 });
}

#[test]
fn a_long_wrapped_line_scrolls_by_rows() {
    // 5,000 characters: 500 rows of "word word".
    let mut ed = wrapped(&format!("{}\nend\n", "word ".repeat(1000).trim_end()));
    assert_eq!(ed.layout(0).rows(), 500);
    key(&mut ed, Code::Down, CMD);
    assert_eq!(ed.cursor_line(), 2);
    // The last rows show: the end of the long line, "end" and the empty last line.
    assert_eq!((ed.top, ed.top_row), (0, 494));
    // The wheel scrolls up through the line, a row at a time.
    bytes(&mut ed, b"\x1b[<64;5;5M");
    assert_eq!((ed.top, ed.top_row), (0, 491));
    for _ in 0..200 {
        bytes(&mut ed, b"\x1b[<64;5;5M");
    }
    assert_eq!((ed.top, ed.top_row), (0, 0));
    // Down goes through every row of it.
    ed.go_to(1, None);
    for _ in 0..499 {
        key(&mut ed, Code::Down, Mods::NONE);
    }
    assert_eq!(ed.visual(ed.sel.head).1, 499);
    let (line, row, _) = ed.visual(ed.sel.head);
    assert_eq!(ed.screen_row((line, row)), Some(7));
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (1, 0));
    // A page up from there: seven rows.
    key(&mut ed, Code::PageUp, Mods::NONE);
    assert_eq!(ed.visual(ed.sel.head), (0, 493, 0));
    // Typing keeps the cursor in view.
    typed(&mut ed, "xyz");
    let (line, row, _) = ed.visual(ed.sel.head);
    assert!(ed.screen_row((line, row)).is_some());
}

#[test]
fn jumping_around_a_big_wrapped_file_is_quick() {
    let line = "A paragraph of prose that wraps over several rows when the window is narrow enough.\n";
    let doc = Doc::from_bytes("a.md".into(), line.repeat(100_000).into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(40, 30);
    let t = Instant::now();
    key(&mut ed, Code::Down, CMD);
    ed.go_to(50_000, None);
    key(&mut ed, Code::PageDown, Mods::NONE);
    key(&mut ed, Code::Up, CMD);
    ed.go_to(100_000, Some(30));
    let took = t.elapsed();
    let (l, row, _) = ed.visual(ed.sel.head);
    assert_eq!(l, 99_999);
    assert!(ed.screen_row((l, row)).is_some());
    let bound = if cfg!(debug_assertions) { 2000 } else { 100 };
    assert!(took < Duration::from_millis(bound), "{took:?}");
}

#[test]
fn turning_wrap_off_and_on_keeps_the_cursor_in_view() {
    let mut ed = wrapped(&format!("{}\n", "word ".repeat(100)));
    key(&mut ed, Code::Down, CMD);
    key(&mut ed, Code::Up, Mods::NONE);
    key(&mut ed, Code::Left, Mods::NONE);
    bytes(&mut ed, b"\x1bz");
    assert!(!ed.wrap);
    assert_eq!((ed.top_row, ed.cursor_line()), (0, 0));
    assert!(ed.left > 0);
    bytes(&mut ed, b"\x1bz");
    assert_eq!(ed.left, 0);
    let (line, row, _) = ed.visual(ed.sel.head);
    assert!(ed.screen_row((line, row)).is_some());
    // Resizing wraps again.
    ed.resize(30, 10);
    let (line, row, x) = ed.visual(ed.sel.head);
    assert!(ed.screen_row((line, row)).is_some() && x < ed.text_cols());
}

#[test]
fn select_all_and_esc_forget_the_column_kept_by_up_and_down() {
    let mut ed = editor("a.txt", "long line here\nx\nanother long line\n");
    key(&mut ed, Code::End, Mods::NONE);
    key(&mut ed, Code::Down, Mods::NONE);
    assert!(ed.goal.is_some());
    key(&mut ed, Code::Esc, Mods::NONE);
    assert_eq!(ed.goal, None);
    key(&mut ed, Code::Down, Mods::NONE);
    assert_eq!(at(&ed), (2, 1));
    key(&mut ed, Code::Up, Mods::NONE);
    assert!(ed.goal.is_some());
    key(&mut ed, Code::Char('a'), CMD);
    assert_eq!(ed.goal, None);
}
