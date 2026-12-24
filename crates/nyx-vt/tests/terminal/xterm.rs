use super::*;

// ----- xterm behaviours the differential tests turn off ------------------

#[test]
fn lnm_makes_lf_return() {
    let mut t = term(10, 6);
    feed(&mut t, "ab\ncd");
    assert_eq!(screen(&t)[..2], ["ab", "  cd"]);
    feed(&mut t, "\x1b[20h\r\nef\ngh\x0bij\x0ckl");
    assert_eq!(screen(&t), ["ab", "  cd", "ef", "gh", "ij", "kl"]);
    // VT and FF act like LF: the screen scrolled for the last two lines.
    let mut t = term(10, 5);
    feed(&mut t, "\x1b[20hab\ncd\x0bef\x0cgh");
    assert_eq!(screen(&t), ["ab", "cd", "ef", "gh", ""]);
    assert_eq!(cursor(&t), (2, 3));
    feed(&mut t, "\x1b[20l\nx");
    assert_eq!(text(&t, 4), "  x");
}

#[test]
fn cbt_without_tab_stops_goes_to_margin() {
    let mut t = term(40, 2);
    feed(&mut t, "\x1b[1;20H\x1b[Z");
    assert_eq!(cursor(&t), (16, 0));
    feed(&mut t, "\x1b[2Z");
    assert_eq!(cursor(&t), (0, 0));
    feed(&mut t, "\x1b[3g\x1b[1;20H\x1b[Z");
    assert_eq!(cursor(&t), (0, 0));
    // A stop set with HTS is honoured.
    feed(&mut t, "\x1b[1;5H\x1bH\x1b[1;30H\x1b[Z");
    assert_eq!(cursor(&t), (4, 0));
    feed(&mut t, "\x1b[Z");
    assert_eq!(cursor(&t), (0, 0));
}

#[test]
fn decom_reset_homes_cursor() {
    let mut t = term(20, 10);
    feed(&mut t, "\x1b[3;8r\x1b[?6h");
    assert_eq!(cursor(&t), (0, 2));
    feed(&mut t, "\x1b[3;5H");
    assert_eq!(cursor(&t), (4, 4));
    feed(&mut t, "\x1b[?6l");
    assert_eq!(cursor(&t), (0, 0));
    assert!(!t.mode().contains(TermMode::ORIGIN));
}

#[test]
fn decsc_decrc_save_origin_mode() {
    let mut t = term(20, 10);
    feed(&mut t, "\x1b[3;8r\x1b[?6h\x1b[2;4H\x1b7");
    feed(&mut t, "\x1b[?6l\x1b[9;9H");
    assert!(!t.mode().contains(TermMode::ORIGIN));
    feed(&mut t, "\x1b8");
    assert!(t.mode().contains(TermMode::ORIGIN));
    assert_eq!(cursor(&t), (3, 3));
    // And the other way round, with SCOSC/SCORC.
    feed(&mut t, "\x1b[?6l\x1b[1;1H\x1b[s\x1b[?6h\x1b[u");
    assert!(!t.mode().contains(TermMode::ORIGIN));
    assert_eq!(cursor(&t), (0, 0));
    // DECRC without DECSC: home, origin mode off.
    let mut t = term(20, 10);
    feed(&mut t, "\x1b[3;8r\x1b[?6h\x1b[4;4H\x1b8");
    assert!(!t.mode().contains(TermMode::ORIGIN));
    assert_eq!(cursor(&t), (0, 0));
}

#[test]
fn decsc_decrc_save_shift_state() {
    let mut t = term(20, 4);
    // G1 is DEC special graphics; SO selects it.
    // (DECRC also restores the position, so CUP moves on after it.)
    feed(&mut t, "\x1b)0\x0eq\x1b7\x0fq\x1b8\x1b[1;3Hq");
    assert_eq!(text(&t, 0), "\u{2500}q\u{2500}");
    // The reverse: saved under SI, restored after SO.
    feed(&mut t, "\x1b[2;1H\x0f\x1b7\x0eq\x1b8\x1b[2;2Hq");
    assert_eq!(text(&t, 1), "\u{2500}q");
    // Designations are saved too.
    feed(&mut t, "\x1b[3;1H\x1b(0\x1b7\x1b(Bq\x1b8\x1b[3;2Hq");
    assert_eq!(text(&t, 2), "q\u{2500}");
}

#[test]
fn sgr_attributes() {
    let mut t = term(20, 2);
    feed(
        &mut t,
        "\x1b[21ma\x1b[24mb\x1b[4:3mc\x1b[4mD\x1b[4:0me\x1b[1;2;3;5;7;8;9;53mf\x1b[22;23;25;27;28;29;55mg",
    );
    let ul = |x| cell(&t, 0, x).flags.underline();
    assert_eq!(ul(0), UnderlineStyle::Double);
    assert_eq!(ul(1), UnderlineStyle::None);
    assert_eq!(ul(2), UnderlineStyle::Curly);
    assert_eq!(ul(3), UnderlineStyle::Single);
    assert_eq!(ul(4), UnderlineStyle::None);
    let all = Flags::BOLD
        | Flags::DIM
        | Flags::ITALIC
        | Flags::BLINK
        | Flags::INVERSE
        | Flags::HIDDEN
        | Flags::STRIKE
        | Flags::OVERLINE;
    assert!(cell(&t, 0, 5).flags.contains(all));
    assert!(!cell(&t, 0, 6).flags.intersects(all));
    feed(
        &mut t,
        "\x1b[0;31;102mh\x1b[38;2;1;2;3;48:5:200mi\x1b[39;49mj",
    );
    assert_eq!(cell(&t, 0, 7).fg, nyx_vt::Color::indexed(1));
    assert_eq!(cell(&t, 0, 7).bg, nyx_vt::Color::indexed(10));
    assert_eq!(cell(&t, 0, 8).fg, nyx_vt::Color::rgb(1, 2, 3));
    assert_eq!(cell(&t, 0, 8).bg, nyx_vt::Color::indexed(200));
    assert_eq!(cell(&t, 0, 9).fg, nyx_vt::Color::DEFAULT);
    assert_eq!(cell(&t, 0, 9).bg, nyx_vt::Color::DEFAULT);
    feed(&mut t, "\x1b[58:2::9:8:7mk\x1b[59ml");
    assert_eq!(
        t.cell_extra(Point::new(0, 10)).unwrap().underline_color,
        Some(nyx_vt::Color::rgb(9, 8, 7))
    );
    assert!(t.cell_extra(Point::new(0, 11)).is_none());
}

#[test]
fn c1_controls_in_utf8() {
    let mut t = term(20, 5);
    // U+009B is CSI.
    feed(&mut t, "a\u{9b}5Cb");
    assert_eq!(text(&t, 0), "a     b");
    // U+0084 IND keeps the column, U+0085 NEL returns.
    feed(&mut t, "\u{84}c\u{85}d");
    assert_eq!(text(&t, 1), "       c");
    assert_eq!(text(&t, 2), "d");
    // U+009D OSC, U+0088 HTS, U+008D RI.
    feed(&mut t, "\u{9d}2;c1 title\x07");
    assert_eq!(events(&mut t), vec![Event::Title("c1 title".into())]);
    feed(&mut t, "\u{8d}");
    assert_eq!(cursor(&t), (1, 1));
    // U+009A is DECID.
    assert_eq!(ask(&mut t, "\u{9a}"), "\x1b[?62;22;52c");
    // U+0090 is DCS.
    assert_eq!(ask(&mut t, "\u{90}$qr\x1b\\"), "\x1bP1$r1;5r\x1b\\");
}

#[test]
fn raw_c1_bytes_become_replacement() {
    let mut t = term(20, 3);
    t.advance(b"a\x9b5Cb\x85c\x84d\x80\x9f");
    assert_eq!(
        text(&t, 0),
        "a\u{FFFD}5Cb\u{FFFD}c\u{FFFD}d\u{FFFD}\u{FFFD}"
    );
    assert_eq!(cursor(&t), (11, 0));
    // Ill-formed UTF-8: maximal subparts each become one U+FFFD.
    let mut t = term(20, 3);
    t.advance(b"\xe2\x82x\xf0\x9f\x98y\xc0\xafz\xed\xa0\x80w\xff");
    assert_eq!(
        text(&t, 0),
        "\u{FFFD}x\u{FFFD}y\u{FFFD}\u{FFFD}z\u{FFFD}\u{FFFD}\u{FFFD}w\u{FFFD}"
    );
}

#[test]
fn cursor_motion_stops_at_margins() {
    let mut t = term(10, 24);
    feed(&mut t, "\x1b[5;10r");
    // Inside the region: stops at the margins.
    feed(&mut t, "\x1b[7;1H\x1b[20A");
    assert_eq!(cursor(&t), (0, 4));
    feed(&mut t, "\x1b[30B");
    assert_eq!(cursor(&t), (0, 9));
    feed(&mut t, "\x1b[7;1H\x1b[20F");
    assert_eq!(cursor(&t), (0, 4));
    feed(&mut t, "\x1b[7;3H\x1b[20E");
    assert_eq!(cursor(&t), (0, 9));
    feed(&mut t, "\x1b[7;1H\x1b[20e");
    assert_eq!(cursor(&t), (0, 9));
    // Above the region: CUU goes to the top of the screen, CUD stops at
    // the bottom margin.
    feed(&mut t, "\x1b[2;1H\x1b[20A");
    assert_eq!(cursor(&t), (0, 0));
    feed(&mut t, "\x1b[2;1H\x1b[30B");
    assert_eq!(cursor(&t), (0, 9));
    // Below the region: CUD goes to the bottom, CUU stops at the top margin.
    feed(&mut t, "\x1b[15;1H\x1b[30B");
    assert_eq!(cursor(&t), (0, 23));
    feed(&mut t, "\x1b[15;1H\x1b[30A");
    assert_eq!(cursor(&t), (0, 4));
}

#[test]
fn ed1_clears_lines_above_and_up_to_cursor() {
    let mut t = term(5, 4);
    feed(&mut t, "aaaaabbbbbcccccddddd");
    feed(&mut t, "\x1b[3;3H\x1b[1J");
    assert_eq!(screen(&t), ["", "", "   cc", "ddddd"]);
    // ED 0 from the middle.
    feed(&mut t, "\x1b[4;2H\x1b[J");
    assert_eq!(screen(&t), ["", "", "   cc", "d"]);
    // ED 1 on the first line touches only that line.
    let mut t = term(5, 2);
    feed(&mut t, "aaaaabbbbb\x1b[1;2H\x1b[1J");
    assert_eq!(screen(&t), ["  aaa", "bbbbb"]);
}

#[test]
fn el_variants() {
    let mut t = term(6, 1);
    feed(&mut t, "abcdef\x1b[1;3H\x1b[K");
    assert_eq!(text(&t, 0), "ab");
    feed(&mut t, "\rabcdef\x1b[1;3H\x1b[1K");
    assert_eq!(text(&t, 0), "   def");
    feed(&mut t, "\x1b[2K");
    assert_eq!(text(&t, 0), "");
    // EL 0 with a pending wrap erases nothing.
    feed(&mut t, "\rabcdef\x1b[K");
    assert_eq!(text(&t, 0), "abcdef");
    assert!(t.cursor().pending_wrap);
}

#[test]
fn dch_past_margin_only_removes_from_cursor() {
    let mut t = term(10, 2);
    feed(&mut t, "abcdefghij\x1b[1;4H\x1b[100P");
    assert_eq!(text(&t, 0), "abc");
    assert_eq!(cursor(&t), (3, 0));
    feed(&mut t, "\x1b[2;1Hklmnopqrst\x1b[2;3H\x1b[2P");
    assert_eq!(text(&t, 1), "klopqrst");
    // DCH with the background colour fills from the right with it.
    feed(&mut t, "\x1b[44m\x1b[P\x1b[0m");
    assert_eq!(text(&t, 1), "klpqrst");
    assert_eq!(cell(&t, 1, 9).bg, nyx_vt::Color::indexed(4));
}

#[test]
fn irm_with_wide_chars_leaves_no_halves() {
    let mut t = term(5, 2);
    feed(&mut t, "ab\u{4e2d}d\x1b[4h\r");
    assert_eq!(text(&t, 0), "ab\u{4e2d}d");
    feed(&mut t, "X");
    assert_eq!(text(&t, 0), "Xab\u{4e2d}");
    assert_wide_consistent(&t);
    // Pushed past the margin without its spacer: blanked.
    feed(&mut t, "\rY");
    assert_eq!(text(&t, 0), "YXab");
    assert!(!cell(&t, 0, 4).flags.intersects(Flags::WIDE_MASK));
    assert_wide_consistent(&t);
    // Inserting a wide char.
    feed(&mut t, "\x1b[2;1Habcd\x1b[2;2H\u{6587}");
    assert_eq!(text(&t, 1), "a\u{6587}bc");
    assert_eq!(cursor(&t), (3, 1));
    assert_wide_consistent(&t);
}

// Insert mode: a wide character pushed off the margin must not disturb the
// character left of the cursor.
#[test]
fn irm_insert_before_wide_char_at_margin() {
    let mut t = term(4, 1);
    feed(&mut t, "ab\u{4e2d}\x1b[4h\x1b[1;2HY");
    assert_eq!(text(&t, 0), "aYb");
    assert_wide_consistent(&t);
}

// Insert mode on a wide character: on its first half it moves right whole;
// on its second half it is split into blanks with no orphan spacer.
#[test]
fn irm_insert_on_wide_char() {
    let mut t = term(5, 1);
    // On the first half the character must move whole; the repair done
    // for an overwrite strips its spacer instead.
    feed(&mut t, "\u{4e2d}xyz\x1b[4h\x1b[1;1HZ");
    assert_eq!(text(&t, 0), "Z\u{4e2d}xy");
    assert_wide_consistent(&t);

    let mut t = term(5, 1);
    feed(&mut t, "\u{4e2d}\u{6587}x\x1b[4h\x1b[1;2HZ");
    assert_eq!(text(&t, 0), " Z \u{6587}");
    assert_wide_consistent(&t);
}

#[test]
fn edits_over_half_a_wide_char_erase_it() {
    // ECH on the spacer.
    let mut t = term(8, 1);
    feed(&mut t, "a\u{4e2d}b\x1b[1;3H\x1b[X");
    assert_eq!(text(&t, 0), "a  b");
    assert_wide_consistent(&t);
    // ECH ending on the wide char's first half.
    let mut t = term(8, 1);
    feed(&mut t, "a\u{4e2d}b\x1b[1;1H\x1b[2X");
    assert_eq!(text(&t, 0), "   b");
    assert_wide_consistent(&t);
    // DCH on the spacer.
    let mut t = term(8, 1);
    feed(&mut t, "a\u{4e2d}b\x1b[1;3H\x1b[P");
    assert_eq!(text(&t, 0), "a b");
    assert_wide_consistent(&t);
    // DCH on the first half.
    let mut t = term(8, 1);
    feed(&mut t, "a\u{4e2d}b\x1b[1;2H\x1b[P");
    assert_eq!(text(&t, 0), "a b");
    assert_wide_consistent(&t);
    // DCH removing cells up to the first half pulls the spacer left.
    let mut t = term(8, 1);
    feed(&mut t, "ab\u{4e2d}c\x1b[1;1H\x1b[3P");
    assert_eq!(text(&t, 0), " c");
    assert_wide_consistent(&t);
    // ICH on the spacer.
    let mut t = term(8, 1);
    feed(&mut t, "a\u{4e2d}b\x1b[1;3H\x1b[@");
    assert_eq!(text(&t, 0), "a   b");
    assert_wide_consistent(&t);
    // ICH pushing a wide char over the margin.
    let mut t = term(4, 1);
    feed(&mut t, "ab\u{4e2d}\x1b[1;1H\x1b[@");
    assert_eq!(text(&t, 0), " ab");
    assert_wide_consistent(&t);
    // EL 1 ending on the first half; EL 0 starting on the spacer.
    let mut t = term(8, 2);
    feed(
        &mut t,
        "a\u{4e2d}b\x1b[1;2H\x1b[1K\r\nc\u{6587}d\x1b[2;3H\x1b[K",
    );
    assert_eq!(screen(&t), ["   b", "c"]);
    assert_wide_consistent(&t);
    // Overwriting either half with a narrow char.
    let mut t = term(8, 2);
    feed(&mut t, "a\u{4e2d}b\x1b[1;3Hx\r\nc\u{6587}d\x1b[2;2Hy");
    assert_eq!(screen(&t), ["a xb", "cy d"]);
    assert_wide_consistent(&t);
}

#[test]
fn resize_keeps_text_below_cursor() {
    let mut t = term(10, 5);
    feed(&mut t, "l0\r\nl1\r\nl2\r\nl3\r\nl4\x1b[3;1H");
    assert_eq!(cursor(&t), (0, 2));
    t.resize(10, 3);
    assert_eq!(screen(&t), ["l2", "l3", "l4"]);
    assert_eq!(t.history_len(), 2);
    assert_eq!(text(&t, -2), "l0");
    assert_eq!(cursor(&t), (0, 0));
    t.resize(10, 5);
    assert_eq!(screen(&t), ["l0", "l1", "l2", "l3", "l4"]);
    assert_eq!(t.history_len(), 0);
    assert_eq!(cursor(&t), (0, 2));
    // Blank rows below the cursor go first.
    let mut t = term(10, 5);
    feed(&mut t, "l0\r\nl1");
    t.resize(10, 2);
    assert_eq!(screen(&t), ["l0", "l1"]);
    assert_eq!(t.history_len(), 0);
}

#[test]
fn resize_moves_saved_cursor_with_its_line() {
    let mut t = term(10, 5);
    feed(&mut t, "l0\r\nl1\r\nl2\r\nl3\r\nl4\x1b[4;2H\x1b7\x1b[3;1H");
    t.resize(10, 3);
    feed(&mut t, "\x1b8");
    assert_eq!(cursor(&t), (1, 1));
    assert_eq!(text(&t, 1), "l3");
    // Through a reflow too.
    let mut t = term(10, 5);
    feed(
        &mut t,
        "l0\r\nl1\r\nabcdefghij\r\nl3\x1b[4;2H\x1b7\x1b[1;1H",
    );
    t.resize(5, 5);
    // "abcdefghij" now takes two rows, so "l3" moved down one.
    assert_eq!(screen(&t), ["l0", "l1", "abcde", "fghij", "l3"]);
    feed(&mut t, "\x1b8");
    assert_eq!(cursor(&t), (1, 4));
}

#[test]
fn lf_clears_pending_wrap() {
    let mut t = term(5, 3);
    feed(&mut t, "abcde");
    assert!(t.cursor().pending_wrap);
    assert_eq!(cursor(&t), (4, 0));
    feed(&mut t, "\n");
    assert!(!t.cursor().pending_wrap);
    feed(&mut t, "x");
    assert_eq!(screen(&t), ["abcde", "    x", ""]);
    assert!(!t.row(0).unwrap().is_wrapped());
    // Other cursor motions clear it too.
    feed(&mut t, "\x1b[A");
    assert!(!t.cursor().pending_wrap);
    feed(&mut t, "\x1b[3;1Hfghij\x1b[D");
    assert!(!t.cursor().pending_wrap);
    assert_eq!(cursor(&t), (3, 2));
}

#[test]
fn autowrap_and_decawm() {
    let mut t = term(5, 3);
    feed(&mut t, "abcdefg");
    assert_eq!(screen(&t), ["abcde", "fg", ""]);
    assert!(t.row(0).unwrap().is_wrapped());
    assert!(!t.row(1).unwrap().is_wrapped());
    feed(&mut t, "\x1b[?7l\x1b[3;1H123456789");
    assert_eq!(text(&t, 2), "12349");
    assert!(!t.row(2).unwrap().is_wrapped());
    // A wide char that does not fit with autowrap off is dropped.
    feed(&mut t, "\x1b[3;5H\u{4e2d}");
    assert_eq!(text(&t, 2), "12349");
    // With autowrap a wide char that does not fit wraps, leaving a spacer.
    let mut t = term(5, 2);
    feed(&mut t, "abcd\u{4e2d}");
    assert!(cell(&t, 0, 4).flags.contains(Flags::LEADING_SPACER));
    assert_eq!(screen(&t), ["abcd", "\u{4e2d}"]);
    assert_wide_consistent(&t);
}

#[test]
fn wide_chars_default_print_path() {
    // A wide char exactly filling the last two columns: pending wrap, no
    // leading spacer.
    let mut t = term(5, 3);
    feed(&mut t, "abc\u{4e2d}");
    assert_eq!(cursor(&t), (4, 0));
    assert!(t.cursor().pending_wrap);
    assert!(!cell(&t, 0, 4).flags.contains(Flags::LEADING_SPACER));
    feed(&mut t, "x");
    assert_eq!(screen(&t), ["abc\u{4e2d}", "x", ""]);
    assert!(t.row(0).unwrap().is_wrapped());
    // Overwriting the first half with a wide char, then the second half.
    feed(&mut t, "\x1b[3;1H\u{4e2d}\u{6587}\x1b[3;1H\u{5b57}");
    assert_eq!(text(&t, 2), "\u{5b57}\u{6587}");
    feed(&mut t, "\x1b[3;2H\u{5b57}");
    assert_eq!(text(&t, 2), " \u{5b57}");
    assert!(!cell(&t, 2, 3).flags.intersects(Flags::WIDE_MASK));
    assert_wide_consistent(&t);
    // A run of wide chars over several rows of an odd width.
    let mut t = term(5, 4);
    feed(&mut t, &"\u{4e2d}".repeat(7));
    assert_eq!(
        screen(&t),
        [
            "\u{4e2d}\u{4e2d}",
            "\u{4e2d}\u{4e2d}",
            "\u{4e2d}\u{4e2d}",
            "\u{4e2d}"
        ]
    );
    for y in 0..3 {
        assert!(cell(&t, y, 4).flags.contains(Flags::LEADING_SPACER));
        assert!(t.row(y).unwrap().is_wrapped());
    }
    assert_wide_consistent(&t);
    // Overwriting the row that starts after a leading spacer drops the
    // spacer above.
    feed(&mut t, "\x1b[2;1Hab");
    assert!(!cell(&t, 0, 4).flags.contains(Flags::LEADING_SPACER));
    assert_wide_consistent(&t);
    // Marks after a wide char attach to it, also inside a run.
    let mut t = term(10, 2);
    feed(&mut t, "\u{4e2d}\u{301}\u{302}a\u{6587}\u{308}");
    assert_eq!(t.row(0).unwrap().zerowidth(0), &['\u{301}', '\u{302}']);
    assert_eq!(t.row(0).unwrap().zerowidth(3), &['\u{308}']);
    assert_eq!(cursor(&t), (5, 0));
    // Wide chars in a one-column terminal take one cell.
    let mut t = term(1, 3);
    feed(&mut t, "\u{4e2d}\u{6587}");
    assert_eq!(screen(&t), ["\u{4e2d}", "\u{6587}", ""]);
}

#[test]
fn wide_text_whole_vs_char_by_char() {
    let text_in = "ab\u{4e2d}c\u{1F600}\u{301}de\u{6587}\u{5b57}f\u{0}g\u{4e2d}\u{4e2d}\u{4e2d}hij\u{e9}k\u{1F468}\u{200D}\u{1F469}l";
    for cols in [1, 2, 3, 4, 5, 7, 8] {
        for prefix in ["", "x", "\x1b[1;31m", "\x1b]8;;http://a/\x07"] {
            let input = format!("{prefix}{text_in}\r\n{text_in}{text_in}");
            let mut a = term(cols, 6);
            feed(&mut a, &input);
            let mut b = term(cols, 6);
            for c in input.chars() {
                feed(&mut b, c.encode_utf8(&mut [0; 4]));
            }
            assert_eq!(cursor(&a), cursor(&b), "cols {cols} {prefix:?}");
            assert_eq!(a.cursor().pending_wrap, b.cursor().pending_wrap);
            for line in -(a.history_len() as i32)..6 {
                let (ra, rb) = (a.row(line).unwrap(), b.row(line).unwrap());
                assert_eq!(ra.is_wrapped(), rb.is_wrapped(), "cols {cols} line {line}");
                for x in 0..cols {
                    let (ca, cb) = (ra.cells()[x], rb.cells()[x]);
                    assert_eq!(
                        (ca.ch, ca.fg, ca.flags),
                        (cb.ch, cb.fg, cb.flags),
                        "cols {cols} {line},{x}"
                    );
                    assert_eq!(ra.extra(&ca), rb.extra(&cb), "cols {cols} {line},{x}");
                }
            }
            assert_wide_consistent(&a);
        }
    }
}

#[test]
fn tabs_and_rep() {
    let mut t = term(20, 2);
    feed(&mut t, "a\tb\tc");
    assert_eq!(cell(&t, 0, 8).ch, 'b');
    assert_eq!(cell(&t, 0, 16).ch, 'c');
    feed(&mut t, "\t\t\tx");
    assert_eq!(cell(&t, 0, 19).ch, 'x');
    feed(&mut t, "\r\n\x1b[3I");
    assert_eq!(cursor(&t), (19, 1));
    feed(&mut t, "\rz\x1b[4b");
    assert_eq!(text(&t, 1), "zzzzz");
    feed(&mut t, "\u{4e2d}\x1b[2b");
    assert_eq!(text(&t, 1), "zzzzz\u{4e2d}\u{4e2d}\u{4e2d}");
}

#[test]
fn scroll_regions_and_line_edits() {
    let mut t = term(4, 5);
    feed(&mut t, "0\r\n1\r\n2\r\n3\r\n4\x1b[2;4r\x1b[4;1H\n");
    assert_eq!(screen(&t), ["0", "2", "3", "", "4"]);
    assert_eq!(t.history_len(), 0, "region scrolls never feed history");
    feed(&mut t, "\x1b[2;1H\x1bM");
    assert_eq!(screen(&t), ["0", "", "2", "3", "4"]);
    feed(&mut t, "\x1b[3;1H\x1b[L");
    assert_eq!(screen(&t), ["0", "", "", "2", "4"]);
    feed(&mut t, "\x1b[2;1H\x1b[2M");
    assert_eq!(screen(&t), ["0", "2", "", "", "4"]);
    feed(&mut t, "\x1b[S");
    assert_eq!(screen(&t), ["0", "", "", "", "4"]);
    feed(&mut t, "\x1b[r\x1b[1;1H\x1b[T");
    assert_eq!(screen(&t), ["", "0", "", "", ""]);
    // IL outside the region does nothing.
    feed(&mut t, "\x1b[3;4r\x1b[1;1H\x1b[L");
    assert_eq!(screen(&t), ["", "0", "", "", ""]);
}

// An editor's scroll: margins between a title and a status line, SU / SD,
// margins reset. Rows outside stay, rows scrolled in take the pen's
// background, and setting or resetting the margins homes the cursor.
#[test]
fn scroll_region_between_bars() {
    let mut t = term(6, 6);
    feed(&mut t, "T\r\n1\r\n2\r\n3\r\n4\r\nS");
    feed(&mut t, "\x1b[3;4H\x1b[2;5r");
    assert_eq!(cursor(&t), (0, 0));
    feed(&mut t, "\x1b[2S\x1b[r");
    assert_eq!(cursor(&t), (0, 0));
    assert_eq!(screen(&t), ["T", "3", "4", "", "", "S"]);
    assert_eq!(t.history_len(), 0);
    assert_eq!(t.viewport_row(3).cells()[0].bg, nyx_vt::Color::DEFAULT);
    feed(&mut t, "\x1b[48;2;1;2;3m\x1b[2;5r\x1b[T\x1b[m\x1b[r");
    assert_eq!(screen(&t), ["T", "", "3", "4", "", "S"]);
    assert_eq!(t.viewport_row(1).cells()[5].bg, nyx_vt::Color::rgb(1, 2, 3));
    assert_eq!(t.viewport_row(4).cells()[0].bg, nyx_vt::Color::DEFAULT);
    // More than the region holds clears it.
    feed(&mut t, "\x1b[2;5r\x1b[9S\x1b[r");
    assert_eq!(screen(&t), ["T", "", "", "", "", "S"]);
}

#[test]
fn alt_screen() {
    let mut t = term(10, 3);
    feed(&mut t, "main\x1b[?1049h");
    assert!(t.is_alt_screen());
    assert_eq!(
        events(&mut t),
        vec![Event::ScreenChanged { alternate: true }]
    );
    assert_eq!(screen(&t), ["", "", ""]);
    assert_eq!(cursor(&t), (4, 0));
    feed(&mut t, "alt\r\n\n\n\n");
    assert_eq!(t.history_len(), 0, "no scrollback on the alternate screen");
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(
        events(&mut t),
        vec![Event::ScreenChanged { alternate: false }]
    );
    assert_eq!(screen(&t), ["main", "", ""]);
    assert_eq!(cursor(&t), (4, 0));
    // ?1049 clears the alternate screen on entry.
    feed(&mut t, "\x1b[?1049h");
    assert_eq!(screen(&t), ["", "", ""]);
    feed(&mut t, "x\x1b[?1049l\x1b[?47h");
    assert_eq!(screen(&t), ["    x", "", ""]);
    feed(&mut t, "\x1b[?47l\x1b[?1047h\x1b[?1047l\x1b[?1047h");
    // ?1047 clears when leaving.
    assert_eq!(screen(&t), ["", "", ""]);
}

// One cursor serves both screens: 47 and 1047 leave it where it was on the
// alternate screen; only 1049 saves and restores it (xterm).
#[test]
fn alt_screen_cursor_without_1049() {
    for mode in ["47", "1047"] {
        let mut t = term(10, 6);
        feed(&mut t, &format!("\x1b[3;3H\x1b[?{mode}h\x1b[6;7H\x1b[?{mode}l"));
        assert!(!t.is_alt_screen());
        assert_eq!(cursor(&t), (6, 5), "{mode}");
        let mut t = term_with(10, 6, |c| c.quirks.alt_screen_keeps_own_cursor = true);
        feed(&mut t, &format!("\x1b[3;3H\x1b[?{mode}h\x1b[6;7H\x1b[?{mode}l"));
        assert_eq!(cursor(&t), (2, 2), "{mode}");
    }
    let mut t = term(10, 6);
    feed(&mut t, "\x1b[3;3H\x1b[?1049h\x1b[6;7H\x1b[?1049l");
    assert_eq!(cursor(&t), (2, 2));
}

// Resetting 1049 on the main screen still restores the cursor (DECRC).
#[test]
fn second_1049_reset_restores_cursor() {
    let mut t = term(10, 6);
    feed(&mut t, "\x1b[3;3H\x1b[?1049h\x1b[?1049l\x1b[5;5H\x1b[?1049l");
    assert_eq!(cursor(&t), (2, 2));
    let mut t = term_with(10, 6, |c| c.quirks.alt_screen_keeps_own_cursor = true);
    feed(&mut t, "\x1b[3;3H\x1b[?1049h\x1b[?1049l\x1b[5;5H\x1b[?1049l");
    assert_eq!(cursor(&t), (4, 4));
}

// REP repeats only a character printed right before it (xterm).
#[test]
fn rep_needs_a_character_right_before_it() {
    for (input, want) in [
        ("ab\x1b[2b", "abbb"),
        ("a\r\x1b[3b", "a"),
        ("a\x1b[2b\x1b[2b", "aaa"),
        ("a\x1b[1m\x1b[2b", "a"),
        ("a\x1b7\x1b[2b", "a"),
        ("a\x1b]0;t\x07\x1b[2b", "a"),
        ("a\x1b[2bb\x1b[b", "aaabb"),
    ] {
        let mut t = term(10, 2);
        feed(&mut t, input);
        assert_eq!(text(&t, 0), want, "{input:?}");
    }
    let mut t = term_with(10, 2, |c| c.quirks.rep_after_controls = true);
    feed(&mut t, "a\r\x1b[3b");
    assert_eq!(text(&t, 0), "aaa");
}

#[test]
fn decaln_and_soft_reset() {
    let mut t = term(3, 2);
    feed(&mut t, "\x1b[2;2r\x1b#8");
    assert_eq!(screen(&t), ["EEE", "EEE"]);
    assert_eq!(cursor(&t), (0, 0));
    feed(&mut t, "\x1b[1;31m\x1b[?6h\x1b[4h\x1b[!p");
    assert!(!t.mode().intersects(TermMode::ORIGIN | TermMode::INSERT));
    assert_eq!(ask(&mut t, "\x1bP$qm\x1b\\"), "\x1bP1$r0m\x1b\\");
    assert_eq!(ask(&mut t, "\x1bP$qr\x1b\\"), "\x1bP1$r1;2r\x1b\\");
}

#[test]
fn cursor_style() {
    let mut t = term(5, 2);
    assert_eq!(t.cursor().shape, CursorShape::Block);
    assert!(!t.cursor().blinking);
    feed(&mut t, "\x1b[5 q");
    assert_eq!(events(&mut t), vec![Event::CursorStyleChanged]);
    assert_eq!(t.cursor().shape, CursorShape::Beam);
    assert!(t.cursor().blinking);
    feed(&mut t, "\x1b[?25l");
    assert_eq!(t.cursor().shape, CursorShape::Hidden);
    feed(&mut t, "\x1b[?25h\x1b[0 q");
    assert_eq!(t.cursor().shape, CursorShape::Block);
    assert!(!t.cursor().blinking);
    let mut t = term_with(5, 2, |c| {
        c.cursor_shape = CursorShape::Underline;
        c.cursor_blinking = true;
    });
    assert_eq!(t.cursor().shape, CursorShape::Underline);
    assert_eq!(ask(&mut t, "\x1bP$q q\x1b\\"), "\x1bP1$r3 q\x1b\\");
}

#[test]
fn combining_marks() {
    let mut t = term(5, 2);
    feed(&mut t, "e\u{301}\u{4e2d}\u{302}x");
    assert_eq!(t.row(0).unwrap().zerowidth(0), &['\u{301}']);
    assert_eq!(t.row(0).unwrap().zerowidth(1), &['\u{302}']);
    assert_eq!(text(&t, 0), "e\u{301}\u{4e2d}\u{302}x");
    // A mark after a pending wrap reached through `print_char` (insert
    // mode) attaches to the last column.
    let mut t = term(3, 2);
    feed(&mut t, "\x1b[4habc\u{308}");
    assert_eq!(t.row(0).unwrap().zerowidth(2), &['\u{308}']);
    assert_eq!(cursor(&t), (2, 0));
    assert!(t.cursor().pending_wrap);
}

// A combining mark right after a write to the last column attaches to
// that character; it does not trigger the pending wrap.
#[test]
fn combining_mark_after_pending_wrap() {
    let mut t = term(3, 2);
    feed(&mut t, "abc\u{308}");
    assert_eq!(t.row(0).unwrap().zerowidth(2), &['\u{308}']);
    assert_eq!(cursor(&t), (2, 0));
    assert!(t.cursor().pending_wrap);
    assert!(!t.row(0).unwrap().is_wrapped());
}

// ----- modes ----------------------------------------------------------------

// Mouse tracking is one setting in xterm: resetting any tracking mode turns
// it off, not only the mode that is on.
#[test]
fn resetting_any_mouse_tracking_mode_turns_tracking_off() {
    for (set, reset) in [
        (1003, 1002),
        (1002, 1000),
        (1000, 9),
        (9, 1003),
        (1003, 1003),
    ] {
        let mut t = term(20, 5);
        feed(&mut t, &format!("\x1b[?{set}h\x1b[?{reset}l"));
        assert!(
            !t.mode().intersects(TermMode::MOUSE_MODE),
            "?{set}h ?{reset}l left {:?}",
            t.mode()
        );
    }
    // Setting one replaces the other.
    let mut t = term(20, 5);
    feed(&mut t, "\x1b[?1000h\x1b[?1003h");
    assert!(t.mode().contains(TermMode::MOUSE_MOTION));
    assert!(!t.mode().contains(TermMode::MOUSE_REPORT_CLICK));
}
