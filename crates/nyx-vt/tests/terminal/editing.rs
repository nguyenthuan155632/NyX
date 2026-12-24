use super::*;

// ----- erasing and editing -------------------------------------------------

// Erasing to the end of a row leaves nothing to continue on the next line,
// so the row is no longer soft-wrapped (xterm ClearRight). Here a shell line
// editor shortens a command line that had wrapped.
#[test]
fn erase_to_end_of_line_clears_soft_wrap() {
    let mut t = term(10, 6);
    feed(&mut t, "$ 0123456789abc");
    assert!(t.row(0).unwrap().is_wrapped());
    feed(&mut t, "\x1b[A\x1b[9G\x1b[J\r\nout\r\n$ ");
    assert!(!t.row(0).unwrap().is_wrapped());
    t.start_selection(SelectionKind::Lines, Point::new(0, 0), Side::Left);
    assert_eq!(t.selection_to_string().as_deref(), Some("$ 012345"));
    // Reflow must keep "out" on its own line, narrower or wider.
    t.resize(8, 6);
    t.resize(10, 6);
    assert_eq!(&screen(&t)[..3], &["$ 012345", "out", "$"]);
    t.resize(20, 6);
    assert_eq!(&screen(&t)[..3], &["$ 012345", "out", "$"]);
}

#[test]
fn erase_whole_line_clears_soft_wrap() {
    let mut t = term(10, 6);
    feed(&mut t, "0123456789abc\x1b[A\x1b[2K\rnew");
    assert!(!t.row(0).unwrap().is_wrapped());
    // EL 0 does the same. EL 1 and ECH (xterm ClearInLine) leave it.
    let mut t = term(10, 6);
    feed(&mut t, "0123456789abc\x1b[A\x1b[5G\x1b[K");
    assert!(!t.row(0).unwrap().is_wrapped());
    let mut t = term(10, 6);
    feed(&mut t, "0123456789abc\x1b[A\x1b[5G\x1b[6X");
    assert!(t.row(0).unwrap().is_wrapped());
    let mut t = term(10, 6);
    feed(&mut t, "0123456789abc\x1b[A\x1b[5G\x1b[1K");
    assert!(t.row(0).unwrap().is_wrapped());
}

// ICH and DCH clear a pending wrap (xterm ResetWrap): the next character
// goes into the last column instead of wrapping.
#[test]
fn ich_and_dch_clear_pending_wrap() {
    let mut t = term(5, 3);
    feed(&mut t, "abcde\x1b[@X");
    assert_eq!(screen(&t), vec!["abcdX", "", ""]);
    let mut t = term(5, 3);
    feed(&mut t, "abcde\x1b[PY");
    assert_eq!(screen(&t), vec!["abcdY", "", ""]);
}

// ECH clears a pending wrap too (xterm ClearRight).
#[test]
fn ech_clears_pending_wrap() {
    let mut t = term(10, 3);
    feed(&mut t, "abcdefghij\x1b[XX");
    assert_eq!(screen(&t), vec!["abcdefghiX", "", ""]);
    let mut t = term_with(10, 3, |c| c.quirks.edits_keep_cursor = true);
    feed(&mut t, "abcdefghij\x1b[XX");
    assert_eq!(screen(&t), vec!["abcdefghi", "X", ""]);
}

// Inside the scroll region IL and DL move the cursor to the left margin
// (xterm, DEC STD 070); outside it they do nothing.
#[test]
fn il_and_dl_move_to_left_margin() {
    for seq in ["\x1b[L", "\x1b[M"] {
        let mut t = term(20, 5);
        feed(&mut t, &format!("\x1b[3;5H{seq}"));
        assert_eq!(cursor(&t), (0, 2), "{seq:?}");
        // A pending wrap is cleared too.
        let mut t = term(5, 3);
        feed(&mut t, &format!("abcde{seq}x"));
        assert_eq!(cursor(&t), (1, 0), "{seq:?}");
        // Outside the region the cursor stays.
        let mut t = term(20, 5);
        feed(&mut t, &format!("\x1b[1;2r\x1b[4;5H{seq}"));
        assert_eq!(cursor(&t), (4, 3), "{seq:?}");
    }
}

// ED 2 pushes the screen into scrollback; a view scrolled back stays on the
// same text instead of jumping.
#[test]
fn clear_screen_while_scrolled_back_keeps_view() {
    let mut t = term(10, 3);
    for i in 0..20 {
        feed(&mut t, &format!("l{i}\r\n"));
    }
    t.scroll_display(Scroll::Delta(5));
    let view = |t: &Terminal| -> Vec<String> {
        (0..3)
            .map(|y| {
                let s: String = t.viewport_row(y).cells().iter().map(|c| c.ch).collect();
                s.trim_end().to_string()
            })
            .collect()
    };
    let before = view(&t);
    feed(&mut t, "abc\x1b[2J");
    assert_eq!(view(&t), before);
}

// The alternate screen has no scrollback; ED 3 there clears the main
// screen's (xterm).
#[test]
fn ed3_in_alternate_screen_clears_main_scrollback() {
    let mut t = term(10, 3);
    for i in 0..10 {
        feed(&mut t, &format!("line{i}\r\n"));
    }
    assert!(t.history_len() > 0);
    feed(&mut t, "\x1b[?1049h\x1b[3J\x1b[?1049l");
    assert_eq!(t.history_len(), 0);
    assert_eq!(screen(&t), vec!["line8", "line9", ""]);
}

// HT at a pending wrap never wraps (xterm TabToNextStop): the cursor and the
// pending wrap stay, so CR returns to the same row and only a printed
// character wraps.
#[test]
fn tab_at_pending_wrap_does_not_wrap() {
    let mut t = term(10, 3);
    feed(&mut t, "0123456789\t");
    assert_eq!(cursor(&t), (9, 0));
    assert!(!t.row(0).unwrap().is_wrapped());
    feed(&mut t, "\rX");
    assert_eq!(screen(&t), vec!["X123456789", "", ""]);
    // On the last line it does not scroll.
    let mut t = term(10, 2);
    feed(&mut t, "a\r\n0123456789\t");
    assert_eq!(t.history_len(), 0);
    assert_eq!(screen(&t), vec!["a", "0123456789"]);
    // A printed character still wraps.
    let mut t = term(10, 3);
    feed(&mut t, "0123456789\tX");
    assert_eq!(screen(&t), vec!["0123456789", "X", ""]);
    assert!(t.row(0).unwrap().is_wrapped());
    // The old behaviour stays available as a quirk.
    let mut t = term_with(10, 3, |c| c.quirks.tab_wraps_at_margin = true);
    feed(&mut t, "0123456789\t\rX");
    assert_eq!(screen(&t), vec!["0123456789", "X", ""]);
}

// ----- scroll regions ---------------------------------------------------------

// A TUI that keeps its UI at the bottom and inserts history above it with a
// region starting at the top: the lines leaving the region go to scrollback.
#[test]
fn region_at_top_pushes_inserted_history_into_scrollback() {
    let mut t = term(20, 10);
    feed(&mut t, "\x1b[7;1Hui1\x1b[8;1Hui2\x1b[9;1Hui3\x1b[10;1Hui4");
    feed(&mut t, "\x1b[1;6r\x1b[6;1H\r\nhist1\r\nhist2\x1b[r");
    assert_eq!(
        &screen(&t)[4..10],
        &["hist1", "hist2", "ui1", "ui2", "ui3", "ui4"]
    );
    assert_eq!(t.history_len(), 2);
}

// SU inside a region that does not start at the top leaves scrollback alone.
#[test]
fn su_in_a_lower_region_keeps_scrollback_empty() {
    let mut t = term(5, 5);
    feed(&mut t, "1\r\n2\r\n3\r\n4\r\n5\x1b[2;4r\x1b[S");
    assert_eq!(screen(&t), vec!["1", "3", "4", "", "5"]);
    assert_eq!(t.history_len(), 0);
}

#[test]
fn decstr_resets_margins_and_cursor_keys() {
    let mut t = term(10, 5);
    feed(&mut t, "\x1b[2;4r\x1b[?1h\x1b[!p");
    assert!(!t.mode().contains(TermMode::APP_CURSOR));
    assert_eq!(ask(&mut t, "\x1bP$qr\x1b\\"), "\x1bP1$r1;5r\x1b\\");
}

#[test]
fn osc_title_split_inside_a_utf8_character() {
    let mut t = term(10, 5);
    for b in "\x1b]2;héllo\x07".as_bytes().chunks(1) {
        t.advance(b);
    }
    assert_eq!(t.title(), Some("héllo"));
}

// ----- scrollback -----------------------------------------------------------

#[test]
fn scrollback_limit_and_viewport() {
    let mut t = term_with(10, 3, |c| c.scrollback = 5);
    for i in 0..20 {
        feed(&mut t, &format!("line{i}\r\n"));
    }
    assert_eq!(t.history_len(), 5);
    assert_eq!(text(&t, -5), "line13");
    assert_eq!(screen(&t), ["line18", "line19", ""]);
    assert!(t.row(-6).is_none());

    t.scroll_display(Scroll::Delta(2));
    assert_eq!(t.display_offset(), 2);
    assert_eq!(
        t.viewport_row(0).cells()[..6]
            .iter()
            .map(|c| c.ch)
            .collect::<String>(),
        "line16"
    );
    t.scroll_display(Scroll::Delta(100));
    assert_eq!(t.display_offset(), 5);
    t.scroll_display(Scroll::PageDown);
    assert_eq!(t.display_offset(), 2);
    t.scroll_display(Scroll::Delta(-100));
    assert_eq!(t.display_offset(), 0);
    t.scroll_display(Scroll::PageUp);
    assert_eq!(t.display_offset(), 3);
    t.scroll_display(Scroll::Top);
    assert_eq!(t.display_offset(), 5);
    t.scroll_display(Scroll::Bottom);
    assert_eq!(t.display_offset(), 0);

    t.set_scrollback(2);
    assert_eq!(t.history_len(), 2);
    assert_eq!(text(&t, -2), "line16");
    for i in 0..5 {
        feed(&mut t, &format!("more{i}\r\n"));
    }
    assert_eq!(t.history_len(), 2);
    t.set_scrollback(100);
    feed(&mut t, "a\r\nb\r\nc\r\n");
    assert_eq!(t.history_len(), 5);

    t.scroll_display(Scroll::Delta(3));
    t.clear_history();
    assert_eq!(t.history_len(), 0);
    assert_eq!(t.display_offset(), 0);
}

#[test]
fn scrollback_disabled_and_ed3() {
    let mut t = term_with(10, 2, |c| c.scrollback = 0);
    feed(&mut t, "a\r\nb\r\nc\r\n");
    assert_eq!(t.history_len(), 0);
    assert_eq!(screen(&t), ["c", ""]);

    let mut t = term(10, 2);
    feed(&mut t, "a\r\nb\r\nc\r\nd");
    assert_eq!(t.history_len(), 2);
    t.scroll_display(Scroll::Top);
    feed(&mut t, "\x1b[3J");
    assert_eq!(t.history_len(), 0);
    assert_eq!(t.display_offset(), 0);
    assert_eq!(screen(&t), ["c", "d"], "ED 3 leaves the screen alone");
    // ED 2 on the main screen keeps the cleared text in scrollback.
    feed(&mut t, "\x1b[2J");
    assert_eq!(t.history_len(), 2);
    assert_eq!(text(&t, -2), "c");
    assert_eq!(screen(&t), ["", ""]);
    assert_eq!(cursor(&t), (1, 1), "ED does not move the cursor");
    // ED 2 on a blank screen adds nothing.
    feed(&mut t, "\x1b[2J");
    assert_eq!(t.history_len(), 2);
}

#[test]
fn rows_and_abs_lines() {
    let mut t = term(5, 2);
    feed(&mut t, "a\r\nb\r\nc\r\nd");
    assert_eq!(t.abs_line(0), 2);
    assert_eq!(t.line_of_abs(0), -2);
    assert_eq!(text(&t, t.line_of_abs(0)), "a");
    assert!(t.row(2).is_none());
    assert!(t.cell(Point::new(0, 5)).is_none());
    // viewport_row clamps an out-of-range row to the last one.
    assert_eq!(t.viewport_row(99).cells()[0].ch, 'd');
}

#[test]
fn full_reset() {
    let mut t = term(10, 3);
    feed(
        &mut t,
        "abc\r\n\r\n\r\n\x1b[?1049h\x1b[4h\x1b]4;1;#000000\x07\x1b[>3u\x1b[1;31m",
    );
    events(&mut t);
    feed(&mut t, "\x1bc");
    assert!(!t.is_alt_screen());
    assert_eq!(t.history_len(), 0);
    assert_eq!(screen(&t), ["", "", ""]);
    assert_eq!(cursor(&t), (0, 0));
    assert_eq!(
        t.mode(),
        TermMode::SHOW_CURSOR | TermMode::LINE_WRAP | TermMode::ALTERNATE_SCROLL
    );
    assert_eq!(t.palette().indexed(1), Rgb::new(0xcd, 0, 0));
    assert_eq!(t.keyboard_flags(), 0);
    assert_eq!(ask(&mut t, "\x1bP$qm\x1b\\"), "\x1bP1$r0m\x1b\\");
}
