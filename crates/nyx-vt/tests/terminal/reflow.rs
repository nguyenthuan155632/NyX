use super::*;

// ----- reflow ---------------------------------------------------------------

#[test]
fn reflow_round_trip() {
    let mut t = term(10, 4);
    feed(&mut t, "abcdefghijklmno\r\nxyz\x1b[2;3H");
    assert_eq!(text(&t, 1), "klmno");
    assert_eq!(cell(&t, 1, 2).ch, 'm');
    t.resize(5, 4);
    assert_eq!(screen(&t), ["abcde", "fghij", "klmno", "xyz"]);
    assert_eq!(cursor(&t), (2, 2), "cursor stays on 'm'");
    t.resize(4, 4);
    assert_eq!(t.history_len(), 1);
    assert_eq!(text(&t, -1), "abcd");
    assert_eq!(cell(&t, t.cursor().line as i32, t.cursor().col).ch, 'm');
    t.resize(10, 4);
    assert_eq!(screen(&t), ["abcdefghij", "klmno", "xyz", ""]);
    assert_eq!(t.history_len(), 0);
    assert_eq!(cursor(&t), (2, 1));
    t.resize(30, 4);
    assert_eq!(screen(&t), ["abcdefghijklmno", "xyz", "", ""]);
    assert_eq!(cursor(&t), (12, 0));
}

/// A width change keeps the cursor on its screen line: after a clear, with
/// the prompt at the top, scrollback stays in scrollback.
#[test]
fn reflow_keeps_the_cursor_line() {
    let mut t = term(80, 6);
    feed(&mut t, "old 1\r\nold 2\r\nold 3\r\n\x1b[H\x1b[2J$ ");
    let history = t.history_len();
    assert!(history >= 3, "{history}");
    assert_eq!(cursor(&t), (2, 0));
    t.resize(40, 6);
    assert_eq!(screen(&t), ["$", "", "", "", "", ""]);
    assert_eq!(cursor(&t), (2, 0));
    assert_eq!(t.history_len(), history);
    t.resize(100, 8);
    assert_eq!(cursor(&t).1, 2, "two rows came back from scrollback");
    assert_eq!(text(&t, 2), "$");

    // A line rewrapped right after a clear flows down, not into scrollback.
    let mut t = term(80, 24);
    feed(&mut t, "ready\r\n\x1b[H\x1b[2J\x1b[1Ga\x1b[40Gb\x1b[70Gc");
    let history = t.history_len();
    t.resize(40, 24);
    assert_eq!(text(&t, 0), format!("a{}b", " ".repeat(38)));
    assert_eq!(text(&t, 1), format!("{}c", " ".repeat(29)));
    assert_eq!(cursor(&t), (30, 1));
    assert_eq!(t.history_len(), history);

    // With the prompt on the bottom line, widening pulls rewrapped history
    // back so the prompt stays there.
    let mut t = term(10, 3);
    feed(&mut t, "0123456789abcde\r\nl1\r\nl2\r\nl3\r\n$ ");
    assert_eq!(cursor(&t), (2, 2));
    t.resize(20, 3);
    assert_eq!(screen(&t), ["l2", "l3", "$"]);
    assert_eq!(cursor(&t), (2, 2));
    t.resize(5, 3);
    assert_eq!(screen(&t), ["l2", "l3", "$"]);
    assert_eq!(cursor(&t), (2, 2));

    // Text moves down as the text above it is rewrapped into more rows,
    // and back up when it is rejoined.
    let mut t = term(10, 6);
    feed(&mut t, "abcdefghij\r\nxy\r\n$ ");
    assert_eq!(cursor(&t), (2, 2));
    t.resize(5, 6);
    assert_eq!(screen(&t), ["abcde", "fghij", "xy", "$", "", ""]);
    assert_eq!(cursor(&t), (2, 3));
    t.resize(10, 6);
    assert_eq!(screen(&t), ["abcdefghij", "xy", "$", "", "", ""]);
    assert_eq!(cursor(&t), (2, 2));

    // Shrinking the height at the same time: blank rows below go first.
    let mut t = term(10, 6);
    feed(&mut t, "l0\r\nl1\r\n$ ");
    t.resize(5, 4);
    assert_eq!(cursor(&t), (2, 2));
    assert_eq!(screen(&t), ["l0", "l1", "$", ""]);
    t.resize(10, 2);
    assert_eq!(cursor(&t), (2, 1));
    assert_eq!(screen(&t), ["l1", "$"]);
}

#[test]
fn reflow_wide_char_at_edge() {
    let mut t = term(7, 3);
    feed(&mut t, "abc\u{4e2d}de\r\n");
    t.resize(4, 3);
    assert_eq!(screen(&t), ["abc", "\u{4e2d}de", ""]);
    assert!(cell(&t, 0, 3).flags.contains(Flags::LEADING_SPACER));
    assert!(t.row(0).unwrap().is_wrapped());
    assert_wide_consistent(&t);
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (0, 0, Side::Left),
            (0, 0, Side::Left)
        )
        .as_deref(),
        Some("abc\u{4e2d}de")
    );
    t.resize(7, 3);
    assert_eq!(screen(&t), ["abc\u{4e2d}de", "", ""]);
    assert!(!cell(&t, 0, 3).flags.contains(Flags::LEADING_SPACER));
    assert_wide_consistent(&t);
}

#[test]
fn reflow_pending_wrap_cursor() {
    let mut t = term(5, 3);
    feed(&mut t, "abcde");
    assert!(t.cursor().pending_wrap);
    t.resize(10, 3);
    assert_eq!(cursor(&t), (5, 0));
    assert!(!t.cursor().pending_wrap);
    feed(&mut t, "f");
    assert_eq!(text(&t, 0), "abcdef");
}

/// A cursor past the end of its line's text stays on that line when
/// another line follows it, rather than moving onto the next line's row.
#[test]
fn reflow_cursor_past_text_stays_on_its_line() {
    let mut t = term(80, 6);
    feed(&mut t, "ab\r\ntext\x1b[A\x1b[71G");
    assert_eq!(cursor(&t), (70, 0));
    t.resize(40, 6);
    assert_eq!(screen(&t), ["ab", "text", "", "", "", ""]);
    assert_eq!(cursor(&t), (39, 0));
}

/// A saved cursor on a blank row below the cursor keeps its row.
#[test]
fn reflow_keeps_saved_cursor_on_blank_row() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b[20;1H\x1b7\x1b[1;1Hhi");
    t.resize(100, 24);
    feed(&mut t, "\x1b8");
    assert_eq!(cursor(&t), (0, 19));
}

/// A line whose first row exactly fills the new width: the saved cursor on
/// the old second row follows the text onto the new second row.
#[test]
fn reflow_saved_cursor_after_exactly_full_row() {
    let mut t = term(5, 4);
    feed(&mut t, "abcd\u{4e2d}\x1b7\r\n");
    assert_eq!(text(&t, 1), "\u{4e2d}");
    t.resize(4, 4);
    assert_eq!(screen(&t), ["abcd", "\u{4e2d}", "", ""]);
    feed(&mut t, "\x1b8");
    assert_eq!(cursor(&t), (2, 1));
}

/// A cursor on the right half of a wide character stays on that half.
#[test]
fn reflow_cursor_on_wide_spacer() {
    let mut t = term(10, 3);
    feed(&mut t, "ab\u{4e2d}cd\x1b[4G");
    assert_eq!(cursor(&t), (3, 0));
    t.resize(8, 3);
    assert_eq!(text(&t, 0), "ab\u{4e2d}cd");
    assert_eq!(cursor(&t), (3, 0));
}

/// A cursor on the blank last row of a wrapped line stays on that row when
/// the text before it rewraps into full rows.
#[test]
fn reflow_cursor_on_blank_tail_row() {
    let mut t = term(10, 6);
    feed(&mut t, "abcdefghijk\x08\x1b[K\r\n\r\nzz\x1b[2;4H");
    assert_eq!(cursor(&t), (3, 1));
    t.resize(5, 6);
    assert_eq!(cursor(&t), (3, 2));
    feed(&mut t, "X");
    assert_eq!(screen(&t), ["abcde", "fghij", "   X", "", "zz", ""]);
}

/// A cursor past the text of a line that rewraps into full rows, with
/// another line after it: printing does not overwrite any text.
#[test]
fn reflow_cursor_past_full_rows_keeps_text() {
    let mut t = term(20, 6);
    feed(&mut t, "abcdefghij\r\nzz\x1b[1;16H");
    t.resize(5, 6);
    feed(&mut t, "X");
    assert_eq!(screen(&t), ["abcde", "fghij", "    X", "zz", "", ""]);

    let mut t = term(20, 6);
    feed(&mut t, "abcdefghij\r\nzz\x1b[1;12H");
    t.resize(10, 6);
    feed(&mut t, "X");
    assert_eq!(screen(&t), ["abcdefghij", " X", "zz", "", "", ""]);

    // Right after the text: the next character goes on a row of the line.
    let mut t = term(20, 6);
    feed(&mut t, "abcdefghij\r\nzz\x1b[1;11H");
    t.resize(5, 6);
    feed(&mut t, "X");
    assert_eq!(screen(&t), ["abcde", "fghij", "X", "zz", "", ""]);
}

/// A view scrolled back into the history keeps showing the same text at its
/// top through a resize, with or without reflow; a view at the bottom stays
/// at the bottom.
#[test]
fn resize_keeps_the_scrolled_back_view_on_its_text() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut checked = 0;
    for case in 0..3000 {
        let (cols, lines) = (1 + rnd(12), 1 + rnd(8));
        let mut t = term(cols, lines);
        let mut next_narrow = 0x100u32;
        let mut next_wide = 0x4e00u32;
        let mut input = String::new();
        for _ in 0..rnd(30) {
            for _ in 0..rnd(3 * cols) {
                if rnd(6) == 0 {
                    input.push(char::from_u32(next_wide).unwrap());
                    next_wide += 1;
                } else {
                    input.push(char::from_u32(next_narrow).unwrap());
                    next_narrow += 1;
                }
            }
            input.push_str("\r\n");
        }
        feed(&mut t, &input);
        let offset = rnd(t.history_len() + 1);
        t.scroll_display(Scroll::Delta(offset as i32));
        assert_eq!(t.display_offset(), offset);
        // The first character of the top row of the view, if it has one.
        let first = |t: &Terminal, y: usize| {
            t.viewport_row(y)
                .cells()
                .iter()
                .find(|c| !c.flags.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER))
                .map(|c| c.ch)
                .filter(|&c| c != ' ')
        };
        let top = first(&t, 0);
        let (new_cols, new_lines) = (1 + rnd(12), 1 + rnd(8));
        let old = format!("{cols}x{lines} offset {offset}");
        t.resize(new_cols, new_lines);
        let ctx = || format!("case {case}: {old} -> {new_cols}x{new_lines}, offset {}", t.display_offset());
        if offset == 0 {
            assert_eq!(t.display_offset(), 0, "{}", ctx());
            continue;
        }
        // A wide character does not survive a single column.
        let Some(c) = top.filter(|c| all_chars(&t).contains(c)) else {
            continue;
        };
        checked += 1;
        if t.display_offset() > 0 {
            let row: Vec<char> = t.viewport_row(0).cells().iter().map(|c| c.ch).collect();
            assert!(row.contains(&c), "{}: {c:?} not at the top, {row:?}", ctx());
        } else {
            // The text is on the screen now.
            assert!(
                (0..t.lines()).any(|y| t.viewport_row(y).cells().iter().any(|x| x.ch == c)),
                "{}: {c:?} not visible",
                ctx()
            );
        }
    }
    assert!(checked > 1000, "only {checked} cases checked");
}

/// Resizing while scrolled back keeps the line at the top of the view.
#[test]
fn resize_keeps_the_scrolled_back_line_at_the_top() {
    let mut t = term(40, 6);
    for i in 0..60 {
        let tail = "x".repeat(if i % 2 == 0 { 30 } else { 5 });
        feed(&mut t, &format!("L{i:02} {tail}\r\n"));
    }
    t.scroll_display(Scroll::Delta(20));
    let top = |t: &Terminal| -> String { t.viewport_row(0).cells().iter().take(3).map(|c| c.ch).collect() };
    assert_eq!(top(&t), "L35");
    t.resize(20, 6);
    assert_eq!(top(&t), "L35");
    t.resize(40, 6);
    assert_eq!(top(&t), "L35");
    // Height changes without reflow keep it too.
    t.resize(40, 3);
    assert_eq!(top(&t), "L35");
    t.resize(40, 10);
    assert_eq!(top(&t), "L35");
    t.scroll_display(Scroll::Bottom);
    t.resize(20, 6);
    assert_eq!(t.display_offset(), 0);
}

/// Every character on the screen and in scrollback, wide-character halves
/// and spacers left out.
fn all_chars(t: &Terminal) -> Vec<char> {
    let mut out = Vec::new();
    for line in -(t.history_len() as i32)..t.lines() as i32 {
        for c in t.row(line).expect("row exists").cells() {
            if !c.flags.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) && c.ch != ' ' {
                out.push(c.ch);
            }
        }
    }
    out.sort_unstable();
    out
}

/// Random small screens, contents, cursor positions and resizes: reflow
/// never panics, and the first character printed after it writes over no
/// text except the character the cursor was on before.
#[test]
fn reflow_random_print_keeps_text() {
    // xorshift64: fixed seed, no dependency.
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut checked = 0;
    for case in 0..3000 {
        let (cols, lines) = (1 + rnd(12), 1 + rnd(8));
        let mut t = term(cols, lines);
        // Every character printed is distinct, so each one can be found
        // again after the reflow.
        let mut next_narrow = 0x100u32;
        let mut next_wide = 0x4e00u32;
        let mut input = String::new();
        for _ in 0..rnd(40) {
            match rnd(20) {
                0..=10 => {
                    input.push(char::from_u32(next_narrow).unwrap());
                    next_narrow += 1;
                }
                11..=12 => {
                    input.push(char::from_u32(next_wide).unwrap());
                    next_wide += 1;
                }
                13..=14 => input.push_str("\r\n"),
                15 => input.push_str("\x08\x1b[K"),
                16 => input.push_str("\x1b[A"),
                17 => input.push_str(&format!("\x1b[{}G", 1 + rnd(cols))),
                18 => input.push_str("\x1b[L"),
                _ => input.push_str(&format!("\x1b[{};{}H", 1 + rnd(lines), 1 + rnd(cols))),
            }
        }
        let (x, y) = (rnd(cols), rnd(lines));
        input.push_str(&format!("\x1b[{};{}H", y + 1, x + 1));
        feed(&mut t, &input);
        // The character the cursor is on (the left half for a wide one).
        // The padding before a wide character that wrapped goes away in
        // reflow, so a cursor on it stands for that character.
        let row = t.row(y as i32).unwrap().cells();
        let under = if row[x].flags.contains(Flags::WIDE_SPACER) && x > 0 {
            row[x - 1].ch
        } else if row[x].flags.contains(Flags::LEADING_SPACER) {
            t.row(y as i32 + 1).map_or(' ', |r| r.cells()[0].ch)
        } else {
            row[x].ch
        };
        let old_screen = screen(&t);
        let (new_cols, new_lines) = (1 + rnd(12), 1 + rnd(8));
        t.resize(new_cols, new_lines);
        let before = all_chars(&t);
        let new_screen = screen(&t);
        let new_cursor = cursor(&t);
        if new_cursor.1 == 0 && t.history_len() > 0 {
            // Text below the cursor is never dropped: when it pushes the
            // cursor's row into scrollback, the cursor stays on the top
            // line, over other text.
            continue;
        }
        checked += 1;
        feed(&mut t, "#");
        let after = all_chars(&t);
        for c in before {
            assert!(
                c == under || after.binary_search(&c).is_ok(),
                "case {case}: {cols}x{lines} -> {new_cols}x{new_lines}, cursor ({x},{y}) \
                 input {input:?}: {c:?} was overwritten\n{old_screen:?}\n{new_screen:?} \
                 cursor {new_cursor:?}\n{:?}",
                screen(&t)
            );
        }
    }
    assert!(checked > 2000, "only {checked} cases checked");
}

/// A saved cursor on a blank row below the text stays below it when the
/// rows between the cursor and that row rewrap taller.
#[test]
fn reflow_saved_cursor_below_taller_text() {
    let mut t = term(20, 12);
    feed(&mut t, "\x1b[8;1H\x1b7\x1b[1;1Hhi\r\n");
    feed(&mut t, &"x".repeat(40));
    feed(&mut t, "\x1b[1;3H");
    t.resize(5, 12);
    feed(&mut t, "\x1b8");
    assert_eq!(cursor(&t), (0, 11));
    feed(&mut t, "S");
    let s = screen(&t);
    assert_eq!(s[0], "hi");
    assert!(s[1..9].iter().all(|r| r == "xxxxx"), "{s:?}");
    assert_eq!(s[11], "S");
}

/// The saved cursor moves along its line when the line rewraps, not only to
/// its new row.
#[test]
fn reflow_moves_saved_cursor_column() {
    let mut t = term(10, 4);
    feed(&mut t, "abcdefghijklm\x1b7");
    t.resize(20, 4);
    feed(&mut t, "\x1b8X");
    assert_eq!(screen(&t), ["abcdefghijklmX", "", "", ""]);

    // Narrower: the saved cursor in the middle of the text follows its
    // character onto the next row.
    let mut t = term(10, 4);
    feed(&mut t, "abcdefghij\x1b[1;8H\x1b7\x1b[1;1H");
    t.resize(4, 4);
    feed(&mut t, "\x1b8X");
    assert_eq!(screen(&t)[..3], ["abcd", "efgX", "ij"]);

    // Saved with a pending wrap: the next character goes right after the
    // text at the new width.
    let mut t = term(5, 4);
    feed(&mut t, "abcde\x1b7\r\n");
    t.resize(8, 4);
    feed(&mut t, "\x1b8X");
    assert_eq!(text(&t, 0), "abcdeX");
}

/// Text printed at one width, the cursor saved somewhere in it, then a
/// resize: DECRC puts the cursor where printing the same text up to the
/// save at the new width leaves it.
#[test]
fn reflow_random_saved_cursor_matches_printing() {
    // xorshift64: fixed seed, no dependency.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut checked = 0;
    for case in 0..3000 {
        let (cols, new_cols) = (2 + rnd(11), 2 + rnd(11));
        // Tall enough that nothing scrolls.
        let lines = 80;
        let mut chars = Vec::new();
        for _ in 0..1 + rnd(4) {
            for _ in 0..1 + rnd(14) {
                chars.push(match rnd(5) {
                    0 => '\u{4e00}',
                    _ => 'a',
                });
            }
            chars.push('\n');
        }
        let cut = rnd(chars.len());
        let as_input = |cs: &[char]| cs.iter().collect::<String>().replace('\n', "\r\n");
        let (head, rest) = chars.split_at(cut);
        let mut t = term(cols, lines);
        feed(&mut t, &format!("{}\x1b7{}", as_input(head), as_input(rest)));
        t.resize(new_cols, lines);
        feed(&mut t, "\x1b8");
        let mut want = term(new_cols, lines);
        feed(&mut want, &as_input(head));
        // Where the next character goes: a pending wrap at the margin
        // and the start of the next row are the same place.
        let next = |c: nyx_vt::CursorState| {
            if c.pending_wrap { (0, c.line + 1) } else { (c.col, c.line) }
        };
        let (got, exp) = (t.cursor(), want.cursor());
        // Two places printing cannot match: a line that ends exactly at the
        // margin of a row that the next line follows (printing waits with a
        // pending wrap that reflow cannot give without writing over the
        // next line), and a wide character that does not fit at the end of
        // a row (the cursor goes to it, on the next row).
        let at_line_end = rest.first() == Some(&'\n') && exp.pending_wrap;
        let wide_next = rest.first() == Some(&'\u{4e00}') && exp.col + 1 == new_cols;
        if at_line_end || wide_next {
            continue;
        }
        checked += 1;
        assert_eq!(
            next(got),
            next(exp),
            "case {case}: {cols} -> {new_cols}, input {:?} saved at {cut}",
            as_input(&chars)
        );
    }
    assert!(checked > 2000, "only {checked} cases checked");
}

#[test]
fn resize_to_one_cell_and_back() {
    let mut t = term(10, 4);
    feed(&mut t, "hello\r\n\u{4e2d}\u{6587}\r\nend");
    t.resize(1, 1);
    assert_eq!((t.cols(), t.lines()), (1, 1));
    assert_eq!(cursor(&t).1, 0);
    feed(&mut t, "x\u{4e2d}y\x1b[5;5H\x1b[2J");
    t.resize(0, 0);
    assert_eq!((t.cols(), t.lines()), (1, 1));
    t.resize(10, 4);
    assert_eq!((t.cols(), t.lines()), (10, 4));
    assert_wide_consistent(&t);
    let all: Vec<String> = (-(t.history_len() as i32)..4)
        .map(|l| text(&t, l))
        .collect();
    assert!(all.iter().any(|l| l == "hello"), "{all:?}");

    let mut t = term(10, 4);
    feed(&mut t, "hello world\r\nagain");
    for (c, l) in [(1, 10), (10, 1), (1, 1), (3, 2), (10, 4)] {
        t.resize(c, l);
        let cur = t.cursor();
        assert!(cur.col < c && cur.line < l);
    }
    let all: Vec<String> = (-(t.history_len() as i32)..4)
        .map(|l| text(&t, l))
        .collect();
    assert!(all.contains(&"hello worl".to_string()), "{all:?}");
    assert!(all.contains(&"again".to_string()), "{all:?}");
}

#[test]
fn resize_alt_screen_does_not_reflow() {
    let mut t = term(6, 2);
    feed(&mut t, "\x1b[?1049habcdefgh");
    t.resize(3, 2);
    assert_eq!(screen(&t), ["abc", "gh"]);
    t.resize(6, 2);
    assert_eq!(screen(&t), ["abc", "gh"]);
}

// ----- resize -----------------------------------------------------------------

// A prompt under a full screen of output survives shrinking and growing.
#[test]
fn shrink_and_grow_keeps_the_prompt() {
    let mut t = term(20, 6);
    for i in 0..10 {
        feed(&mut t, &format!("out{i}\r\n"));
    }
    feed(&mut t, "$ ");
    let before = screen(&t);
    t.resize(20, 3);
    t.resize(20, 6);
    assert_eq!(screen(&t), before);
    assert_eq!(cursor(&t), (2, 5));
}

#[test]
fn reflow_narrower_and_back_restores_the_screen() {
    let mut t = term(20, 6);
    feed(&mut t, "abcdefghijklmnopqrstuvwxyz0123\r\n$ ");
    let before = screen(&t);
    let at = cursor(&t);
    t.resize(10, 6);
    t.resize(20, 6);
    assert_eq!(screen(&t), before);
    assert_eq!(cursor(&t), at);

    let mut t = term(10, 4);
    feed(&mut t, "ab中文字符xyz\r\n$ ");
    t.resize(5, 6);
    t.resize(10, 4);
    assert_eq!(text(&t, 0), "ab中文字符");
}

// Resizing in the alternate screen reflows the main screen underneath; the
// saved cursor follows its line.
#[test]
fn resize_in_alternate_screen_restores_main_cursor() {
    let mut t = term(20, 10);
    feed(&mut t, "out\r\n$ ls");
    feed(&mut t, "\x1b[?1049h\x1b[Hvimstuff");
    t.resize(12, 6);
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(text(&t, 1), "$ ls");
    assert_eq!(cursor(&t), (4, 1));
}

/// Logical lines (soft wraps joined) of the whole buffer.
fn logical_lines(t: &Terminal) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in -(t.history_len() as i32)..t.lines() as i32 {
        let row = t.row(line).unwrap();
        let s: String = row
            .cells()
            .iter()
            .filter(|c| {
                !c.flags
                    .intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER)
            })
            .map(|c| c.ch)
            .collect();
        if row.is_wrapped() {
            cur.push_str(&s);
        } else {
            cur.push_str(s.trim_end());
            out.push(std::mem::take(&mut cur));
        }
    }
    while out.last().is_some_and(|s| s.is_empty()) {
        out.pop();
    }
    out
}

/// Random resizes never change the text of logical lines, and the cursor
/// stays at the end of the last one.
#[test]
fn random_resizes_keep_logical_lines() {
    let mut seed: u64 = 0x1234_5678;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for case in 0..400 {
        let mut t = term_with(20, 8, |c| c.scrollback = 100_000);
        let mut input = String::new();
        for _ in 0..rnd(30) + 1 {
            for _ in 0..rnd(50) {
                input.push(if rnd(20) == 0 {
                    '中'
                } else {
                    (b'a' + rnd(26) as u8) as char
                });
            }
            input.push_str("\r\n");
        }
        input.push_str("$ ");
        for _ in 0..rnd(40) + 1 {
            input.push((b'a' + rnd(26) as u8) as char);
        }
        feed(&mut t, &input);
        let mut expect = logical_lines(&t);
        let mut sizes = vec![];
        for _ in 0..rnd(4) + 1 {
            let size = (rnd(40) as usize + 2, rnd(12) as usize + 1);
            sizes.push(size);
            t.resize(size.0, size.1);
        }
        feed(&mut t, "Z");
        expect.last_mut().unwrap().push('Z');
        assert_eq!(logical_lines(&t), expect, "case {case} sizes {sizes:?}");
    }
}
