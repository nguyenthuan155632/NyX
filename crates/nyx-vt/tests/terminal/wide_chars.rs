use super::*;

// ----- emoji sequences --------------------------------------------------

/// Columns taken by each cell that starts a character on line 0, with the
/// character and its marks.
fn layout(t: &Terminal) -> Vec<(String, usize)> {
    let row = t.row(0).unwrap();
    let mut out = Vec::new();
    for (x, c) in row.cells().iter().enumerate() {
        if c.flags.contains(Flags::WIDE_SPACER) || c.ch == ' ' {
            continue;
        }
        let mut s = String::from(c.ch);
        s.extend(row.zerowidth(x));
        out.push((s, if c.flags.contains(Flags::WIDE) { 2 } else { 1 }));
    }
    out
}

const SEQUENCES: [&str; 6] = [
    "\u{1F44D}\u{1F3FD}",                          // thumbs up, medium skin tone
    "\u{1F1FB}\u{1F1F3}",                          // flag of Viet Nam
    "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", // family
    "\u{2764}\u{FE0F}",                            // red heart
    "1\u{FE0F}\u{20E3}",                           // keycap one
    "\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}",          // rainbow flag
];

#[test]
fn emoji_sequences_take_one_wide_cell() {
    for seq in SEQUENCES {
        for split in [false, true] {
            let mut t = term(20, 3);
            if split {
                // One code point per write: the fast and slow print paths
                // must agree.
                for c in format!("|{seq}|").chars() {
                    feed(&mut t, &c.to_string());
                }
            } else {
                feed(&mut t, &format!("|{seq}|"));
            }
            assert_eq!(
                layout(&t),
                [("|".into(), 1), (seq.to_string(), 2), ("|".into(), 1)],
                "{seq:?} split={split}"
            );
            assert_eq!(cursor(&t), (4, 0), "{seq:?}");
            assert_wide_consistent(&t);
        }
    }
}

#[test]
fn emoji_sequences_in_a_long_run() {
    let mut t = term(40, 3);
    feed(
        &mut t,
        "|\u{1F44D}\u{1F3FD}|\u{1F1FB}\u{1F1F3}|\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}|\u{2764}\u{FE0F}|e\u{301}|\u{65E5}\u{672C}|",
    );
    // Bars every three columns, then é (1) and two CJK characters (4).
    let row = t.row(0).unwrap().cells();
    for x in [0, 3, 6, 9, 12, 14, 19] {
        assert_eq!(row[x].ch, '|', "column {x}");
    }
    assert_eq!(cursor(&t), (20, 0));
    assert_wide_consistent(&t);
}

#[test]
fn emoji_sequences_copy_whole() {
    let mut t = term(20, 3);
    let line = format!("{}x", SEQUENCES.concat());
    feed(&mut t, &line);
    let got = select(
        &mut t,
        SelectionKind::Simple,
        (0, 0, Side::Left),
        (0, 19, Side::Right),
    );
    assert_eq!(got.as_deref(), Some(line.as_str()));
}

#[test]
fn lone_emoji_parts_keep_their_width() {
    // A skin tone after a letter, a lone regional indicator, a third
    // indicator after a flag, a pictograph after a ZWJ that follows text.
    let mut t = term(20, 3);
    feed(&mut t, "a\u{1F3FD}");
    assert_eq!(layout(&t), [("a".into(), 1), ("\u{1F3FD}".into(), 2)]);
    let mut t = term(20, 3);
    feed(&mut t, "\u{1F1FB}x");
    assert_eq!(layout(&t), [("\u{1F1FB}".into(), 1), ("x".into(), 1)]);
    let mut t = term(20, 3);
    feed(&mut t, "\u{1F1FB}\u{1F1F3}\u{1F1FB}");
    assert_eq!(
        layout(&t),
        [("\u{1F1FB}\u{1F1F3}".into(), 2), ("\u{1F1FB}".into(), 1)]
    );
    let mut t = term(20, 3);
    feed(&mut t, "a\u{200D}\u{1F469}");
    assert_eq!(
        layout(&t),
        [("a\u{200D}".into(), 1), ("\u{1F469}".into(), 2)]
    );
    // At the start of a line nothing joins.
    let mut t = term(20, 3);
    feed(&mut t, "\u{1F44D}\r\n\u{1F3FD}");
    assert_eq!(text(&t, 1), "\u{1F3FD}");
    // VS15 leaves a character as it is; VS16 after a wide emoji too.
    let mut t = term(20, 3);
    feed(&mut t, "\u{2764}\u{FE0E}\u{1F600}\u{FE0F}");
    assert_eq!(
        layout(&t),
        [
            ("\u{2764}\u{FE0E}".into(), 1),
            ("\u{1F600}\u{FE0F}".into(), 2)
        ]
    );
    // VS16 after ordinary text does nothing.
    let mut t = term(20, 3);
    feed(&mut t, "a\u{FE0F}b");
    assert_eq!(layout(&t), [("a\u{FE0F}".into(), 1), ("b".into(), 1)]);
}

#[test]
fn emoji_widened_in_the_last_column_wraps() {
    let mut t = term(5, 3);
    feed(&mut t, "abcd\u{2764}\u{FE0F}x");
    assert_eq!(screen(&t), ["abcd", "\u{2764}\u{FE0F}x", ""]);
    assert!(cell(&t, 0, 4).flags.contains(Flags::LEADING_SPACER));
    assert!(t.row(0).unwrap().is_wrapped());
    assert!(cell(&t, 1, 0).flags.contains(Flags::WIDE));
    assert_eq!(cursor(&t), (3, 1));
    assert_wide_consistent(&t);
    // A flag completed in the last column does the same.
    let mut t = term(5, 3);
    feed(&mut t, "abcd\u{1F1FB}\u{1F1F3}");
    assert_eq!(screen(&t), ["abcd", "\u{1F1FB}\u{1F1F3}", ""]);
    assert_eq!(cursor(&t), (2, 1));
    assert_wide_consistent(&t);
    // Without autowrap it stays narrow.
    let mut t = term(5, 3);
    feed(&mut t, "\x1b[?7labcd\u{2764}\u{FE0F}");
    assert_eq!(screen(&t), ["abcd\u{2764}\u{FE0F}", "", ""]);
    assert_wide_consistent(&t);
    // Widening in the second to last column sets the pending wrap.
    let mut t = term(5, 3);
    feed(&mut t, "abc\u{2764}\u{FE0F}x");
    assert_eq!(screen(&t), ["abc\u{2764}\u{FE0F}", "x", ""]);
    assert_wide_consistent(&t);
}

#[test]
fn widening_splits_the_wide_char_it_overlaps() {
    // Print over the left half of a CJK character, then widen.
    let mut t = term(10, 3);
    feed(&mut t, "a\u{65E5}b\x1b[1;2H\u{2764}\u{FE0F}");
    assert_eq!(
        screen(&t),
        ["a\u{2764}\u{FE0F}b"]
            .into_iter()
            .map(String::from)
            .chain(["".into(), "".into()])
            .collect::<Vec<_>>()
    );
    assert_wide_consistent(&t);
    // Hyperlinks carry over to the spacer.
    let mut t = term(10, 3);
    feed(
        &mut t,
        "\x1b]8;;http://x\x1b\\\u{2764}\u{FE0F}\x1b]8;;\x1b\\",
    );
    let row = t.row(0).unwrap();
    for x in 0..2 {
        let e = row.extra(&row.cells()[x]).expect("link");
        assert_eq!(e.hyperlink.as_ref().unwrap().uri, "http://x");
    }
    assert!(row.zerowidth(1).is_empty());
}

#[test]
fn per_codepoint_width_quirk_keeps_the_old_layout() {
    let mut t = term_with(20, 3, |c| c.quirks.per_codepoint_width = true);
    feed(
        &mut t,
        "\u{1F44D}\u{1F3FD}\u{2764}\u{FE0F}\u{1F1FB}\u{1F1F3}",
    );
    assert_eq!(cursor(&t), (7, 0));
}

// ----- wide characters --------------------------------------------------------

#[test]
fn rep_repeats_a_wide_character() {
    let mut t = term(10, 3);
    feed(&mut t, "中\x1b[2b");
    assert_eq!(text(&t, 0), "中中中");
}

#[test]
fn cpr_after_a_wide_character_wraps() {
    let mut t = term(5, 4);
    feed(&mut t, "abcd中");
    assert_eq!(ask(&mut t, "\x1b[6n"), "\x1b[2;3R");
}

#[test]
fn writing_over_the_second_half_of_a_wide_character() {
    let mut t = term(10, 3);
    feed(&mut t, "中\x1b[1;2Hx");
    assert_eq!(text(&t, 0), " x");
    assert_wide_consistent(&t);
}

#[test]
fn ech_on_half_a_wide_character_erases_it() {
    let mut t = term(10, 3);
    feed(&mut t, "a中b\x1b[1;3H\x1b[X");
    assert_eq!(text(&t, 0), "a  b");
    assert_wide_consistent(&t);
}

#[test]
fn combining_mark_after_a_wide_character_at_the_margin() {
    let mut t = term(4, 3);
    feed(&mut t, "ab中\u{301}");
    assert_eq!(text(&t, 0), "ab中\u{301}");
}

#[test]
fn wide_character_at_the_margin_without_autowrap_is_dropped() {
    let mut t = term(5, 3);
    feed(&mut t, "\x1b[?7labcd中x");
    assert_eq!(text(&t, 0), "abcdx");
    assert_wide_consistent(&t);
}

#[test]
fn kitty_placeholders_take_one_cell_each() {
    let mut t = term(10, 3);
    feed(
        &mut t,
        "\x1b[38;5;42m\u{10EEEE}\u{0305}\u{0305}\u{10EEEE}\u{0305}\u{030D}\u{10EEEE}",
    );
    assert_eq!(cursor(&t), (3, 0));
}

/// Random text, edits and resizes never leave half of a wide character.
#[test]
fn random_edits_keep_wide_characters_whole() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rnd = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let chars = [
        "a",
        "b",
        "中",
        "文",
        "\u{301}",
        "\u{FE0F}",
        "\u{200D}",
        "👍",
        "🏽",
        "❤",
        "🇺",
        "🇸",
        "#",
        " ",
        "😀",
        "\u{1F469}",
        "\u{1F4BB}",
        "\t",
    ];
    let seqs = [
        "\x1b[@",
        "\x1b[2@",
        "\x1b[P",
        "\x1b[3P",
        "\x1b[X",
        "\x1b[2X",
        "\x1b[K",
        "\x1b[1K",
        "\x1b[2K",
        "\x1b[J",
        "\x1b[1J",
        "\x1b[L",
        "\x1b[M",
        "\x1b[C",
        "\x1b[D",
        "\x1b[A",
        "\x1b[B",
        "\r",
        "\n",
        "\x08",
        "\x1b[4h",
        "\x1b[4l",
        "\x1b[?7l",
        "\x1b[?7h",
        "\x1b[3b",
        "\x1b[S",
        "\x1b[T",
        "\x1b[2;4r",
        "\x1b[r",
        "\x1bM",
        "\x1b7",
        "\x1b8",
        "\x1b[?1049h",
        "\x1b[?1049l",
    ];
    for case in 0..3000 {
        let cols = rnd(12) as usize + 2;
        let lines = rnd(5) as usize + 1;
        let mut t = Terminal::new(
            cols,
            lines,
            Config {
                scrollback: 50,
                ..Config::default()
            },
        );
        let mut log = String::new();
        for _ in 0..60 {
            let s: String = match rnd(10) {
                0..=4 => chars[rnd(chars.len() as u64) as usize].to_string(),
                5..=7 => seqs[rnd(seqs.len() as u64) as usize].to_string(),
                8 => format!(
                    "\x1b[{};{}H",
                    rnd(lines as u64 + 1) + 1,
                    rnd(cols as u64 + 1) + 1
                ),
                _ => {
                    let c = rnd(12) as usize + 2;
                    let l = rnd(5) as usize + 1;
                    t.resize(c, l);
                    format!("<resize {c}x{l}>")
                }
            };
            if !s.starts_with("<resize") {
                feed(&mut t, &s);
            }
            log.push_str(&s.escape_debug().to_string());
            let first = -(t.history_len() as i32);
            for line in first..t.lines() as i32 {
                let cells = t.row(line).unwrap().cells();
                for x in 0..cells.len() {
                    let f = cells[x].flags;
                    let ok = (!f.contains(Flags::WIDE)
                        || (x + 1 < cells.len()
                            && cells[x + 1].flags.contains(Flags::WIDE_SPACER)))
                        && (!f.contains(Flags::WIDE_SPACER)
                            || (x > 0 && cells[x - 1].flags.contains(Flags::WIDE)));
                    assert!(
                        ok,
                        "case {case} {cols}x{lines}: broken wide char at {line},{x}\n  input: {log}"
                    );
                }
            }
        }
    }
}
