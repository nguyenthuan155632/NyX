use super::*;
use nyx_vt::{MarkId, MarkPlace, SelectionRange};

// ----- marks ----------------------------------------------------------------

/// Marks the logical line `line` is on.
fn mark_line(t: &mut Terminal, line: i32) -> MarkId {
    let range = t.logical_line(line).unwrap();
    t.add_mark(&range).unwrap()
}

/// The text a mark is on now.
fn marked(t: &Terminal, id: MarkId) -> Option<String> {
    match t.mark_place(id) {
        MarkPlace::Here(range) => Some(t.range_text(&range)),
        _ => None,
    }
}

fn range(start: (i32, usize), end: (i32, usize)) -> SelectionRange {
    SelectionRange {
        start: Point::new(start.0, start.1),
        end: Point::new(end.0, end.1),
        block: false,
    }
}

#[test]
fn a_mark_follows_its_line_into_the_scrollback_and_ends_with_it() {
    let mut t = term_with(20, 3, |c| c.scrollback = 5);
    feed(&mut t, "one\r\n  the error  \r\n");
    let id = mark_line(&mut t, 1);
    assert_eq!(t.mark_place(id), MarkPlace::Here(range((1, 2), (1, 10))));
    feed(&mut t, "a\r\nb\r\n");
    assert_eq!(t.mark_place(id), MarkPlace::Here(range((-1, 2), (-1, 10))));
    // The same text again is another line.
    feed(&mut t, "  the error\r\nd\r\ne\r\n");
    assert_eq!(t.mark_place(id), MarkPlace::Here(range((-4, 2), (-4, 10))));
    feed(&mut t, "f\r\n");
    assert_eq!(marked(&t, id).as_deref(), Some("the error"));
    feed(&mut t, "g\r\n");
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
}

#[test]
fn a_mark_keeps_its_characters_at_every_width() {
    let mut t = term(12, 6);
    let long = "error: 日本語 test_đăng_nhập 👩‍💻 failed (401)";
    feed(&mut t, &format!("$ run\r\n{long}\r\nnext\r\n"));
    let whole = mark_line(&mut t, 2);
    let word = {
        let (chars, _) = t.line_chars(Point::new(2, 0)).unwrap();
        let at = |c: char| chars.iter().find(|(d, _)| *d == c).unwrap().1;
        t.add_mark(&SelectionRange {
            start: at('日'),
            end: at('語'),
            block: false,
        })
        .unwrap()
    };
    assert_eq!(marked(&t, word).as_deref(), Some("日本語"));
    for cols in [7, 40, 80, 9, 3, 12, 25] {
        t.resize(cols, 6);
        assert_eq!(marked(&t, whole).as_deref(), Some(long), "{cols} columns");
        assert_eq!(marked(&t, word).as_deref(), Some("日本語"), "{cols} columns");
    }
    t.resize(25, 3);
    t.resize(25, 12);
    assert_eq!(marked(&t, whole).as_deref(), Some(long));
}

#[test]
fn a_mark_whose_line_is_gone_after_a_width_change_is_gone() {
    let mut t = term_with(40, 3, |c| c.scrollback = 2);
    feed(&mut t, "the first line of all\r\n0123456789012345678901234\r\nx\r\n");
    let id = mark_line(&mut t, -1);
    assert_eq!(marked(&t, id).as_deref(), Some("the first line of all"));
    t.resize(10, 3);
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
    t.resize(40, 3);
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
}

#[test]
fn a_mark_follows_a_scroll_inside_a_region_until_it_is_pushed_out() {
    let mut t = term(10, 6);
    feed(&mut t, "a\r\nb\r\nc\r\nd\r\ne\r\nstatus");
    let (c, status) = (mark_line(&mut t, 2), mark_line(&mut t, 5));
    // One line up, then one line in at the top, within lines 2 to 5.
    feed(&mut t, "\x1b[2;5r\x1b[5;1H\n");
    assert_eq!(t.mark_place(c), MarkPlace::Here(range((1, 0), (1, 0))));
    feed(&mut t, "\x1b[2;1H\x1bM");
    assert_eq!(t.mark_place(c), MarkPlace::Here(range((2, 0), (2, 0))));
    assert_eq!(marked(&t, c).as_deref(), Some("c"));
    // DL and IL on the lines above it.
    feed(&mut t, "\x1b[2;1H\x1b[M");
    assert_eq!(marked(&t, c).as_deref(), Some("c"));
    feed(&mut t, "\x1b[M");
    assert_eq!(t.mark_place(c), MarkPlace::Gone);
    assert_eq!(marked(&t, status).as_deref(), Some("status"));
}

#[test]
fn a_mark_below_a_region_that_scrolls_into_history_stays_on_its_row() {
    let mut t = term(10, 4);
    feed(&mut t, "a\r\nb\r\nc\r\nstatus");
    let (b, status) = (mark_line(&mut t, 1), mark_line(&mut t, 3));
    feed(&mut t, "\x1b[1;3r\x1b[3;1H\nnew\n");
    assert_eq!(t.mark_place(status), MarkPlace::Here(range((3, 0), (3, 5))));
    assert_eq!(t.mark_place(b), MarkPlace::Here(range((-1, 0), (-1, 0))));
    assert_eq!(marked(&t, b).as_deref(), Some("b"));
}

#[test]
fn a_mark_waits_for_its_screen() {
    let mut t = term(20, 4);
    feed(&mut t, "main text\r\n");
    let main = mark_line(&mut t, 0);
    feed(&mut t, "\x1b[?1049h\x1b[Halt text");
    let alt = mark_line(&mut t, 0);
    assert_eq!(t.mark_place(main), MarkPlace::OtherScreen);
    assert_eq!(marked(&t, alt).as_deref(), Some("alt text"));
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(marked(&t, main).as_deref(), Some("main text"));
    assert_eq!(t.mark_place(alt), MarkPlace::OtherScreen);
    // Entering it again clears it.
    feed(&mut t, "\x1b[?1049h\x1b[Halt text");
    assert_eq!(t.mark_place(alt), MarkPlace::Gone);
}

#[test]
fn clearing_ends_a_mark_only_with_its_text() {
    let mut t = term(20, 4);
    feed(&mut t, "kept\r\n");
    let id = mark_line(&mut t, 0);
    // ED 2 moves the screen into the scrollback.
    feed(&mut t, "\x1b[H\x1b[2J");
    assert_eq!(marked(&t, id).as_deref(), Some("kept"));
    t.clear_history();
    assert_eq!(t.mark_place(id), MarkPlace::Gone);

    feed(&mut t, "again");
    let id = mark_line(&mut t, 0);
    feed(&mut t, "\x1bcagain");
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
    assert_ne!(mark_line(&mut t, 0), id, "numbers are not given twice");
}

#[test]
fn blanks_take_no_mark_and_a_removed_one_is_gone() {
    let mut t = term(20, 4);
    feed(&mut t, "text\r\n");
    let blank = t.logical_line(2).unwrap();
    assert_eq!(t.add_mark(&blank), None);
    let id = mark_line(&mut t, 0);
    t.remove_mark(id);
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
}

#[test]
fn a_block_keeps_its_columns_until_the_width_changes() {
    let mut t = term(20, 4);
    feed(&mut t, "one two\r\nsix ten\r\n");
    let block = SelectionRange {
        block: true,
        ..range((0, 4), (1, 6))
    };
    let id = t.add_mark(&block).unwrap();
    feed(&mut t, "\r\n\r\n");
    assert_eq!(marked(&t, id).as_deref(), Some("two\nten"));
    t.resize(30, 4);
    assert_eq!(t.mark_place(id), MarkPlace::Gone);
}

#[test]
fn concealed_text_is_only_said_to_be_there() {
    let mut t = term(12, 6);
    feed(&mut t, "key: \x1b[8mhunter two\x1b[28m end\r\n");
    let line = t.logical_line(0).unwrap();
    // As one run, across its blank and the soft wrap.
    assert_eq!(t.range_text(&line), "key: hunter two end");
    assert_eq!(t.range_text_shown(&line, "[hidden]"), "key: [hidden] end");
    assert_eq!(t.range_text_shown(&line, ""), "key:  end");
    // What is seen between two makes them two, and blanks alone hide nothing.
    feed(&mut t, "\x1b[8ma\x1b[28m-\x1b[8m错b\x1b[28m\r\n\x1b[8m   \x1b[28mx");
    let shown = |line| t.range_text_shown(&t.logical_line(line).unwrap(), "*");
    assert_eq!((shown(2), shown(3)), ("*-*".into(), "   x".into()));
}
