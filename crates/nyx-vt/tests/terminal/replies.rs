use super::*;

// ----- replies ----------------------------------------------------------

#[test]
fn device_attributes() {
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1b[c"), "\x1b[?62;22;52c");
    assert_eq!(ask(&mut t, "\x1b[0c"), "\x1b[?62;22;52c");
    // DECID (ESC Z) answers like DA1.
    assert_eq!(ask(&mut t, "\x1bZ"), "\x1b[?62;22;52c");

    // DA2 gives a fixed xterm patch level: vim turns on SGR mouse reports
    // only from 277 up.
    assert_eq!(ask(&mut t, "\x1b[>c"), "\x1b[>1;277;0c");
    assert_eq!(ask(&mut t, "\x1b[>0c"), "\x1b[>1;277;0c");

    assert_eq!(ask(&mut t, "\x1b[=c"), "\x1bP!|00000000\x1b\\");
    // Non-zero parameters are not requests.
    assert_eq!(ask(&mut t, "\x1b[1c\x1b[>1c\x1b[=1c"), "");
    assert!(!t.has_replies());
}

#[test]
fn xtversion() {
    let mut t = term(80, 24);
    let v = format!("nyx-vt({})", env!("CARGO_PKG_VERSION"));
    assert_eq!(ask(&mut t, "\x1b[>q"), format!("\x1bP>|{v}\x1b\\"));
    assert_eq!(ask(&mut t, "\x1b[>0q"), format!("\x1bP>|{v}\x1b\\"));

    let mut t = term_with(80, 24, |c| c.version_string = "host 1.2".into());
    assert_eq!(ask(&mut t, "\x1b[>q"), "\x1bP>|host 1.2\x1b\\");
}

#[test]
fn device_status_reports() {
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1b[5n"), "\x1b[0n");
    assert_eq!(ask(&mut t, "\x1b[6n"), "\x1b[1;1R");
    assert_eq!(ask(&mut t, "\x1b[7;12H\x1b[6n"), "\x1b[7;12R");
    assert_eq!(ask(&mut t, "\x1b[?6n"), "\x1b[?7;12R");

    // Under DECOM the report is relative to the scrolling region.
    feed(&mut t, "\x1b[5;10r\x1b[?6h\x1b[2;3H");
    assert_eq!(cursor(&t), (2, 5));
    assert_eq!(ask(&mut t, "\x1b[6n"), "\x1b[2;3R");
    assert_eq!(ask(&mut t, "\x1b[?6n"), "\x1b[?2;3R");
    // CUP is clamped to the region in origin mode.
    feed(&mut t, "\x1b[99;99H");
    assert_eq!(cursor(&t), (79, 9));
    assert_eq!(ask(&mut t, "\x1b[6n"), "\x1b[6;80R");
    feed(&mut t, "\x1b[?6l");
    assert_eq!(ask(&mut t, "\x1b[6n"), "\x1b[1;1R");
}

#[test]
fn decrqm_private_and_ansi() {
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1b[?25$p"), "\x1b[?25;1$y");
    assert_eq!(ask(&mut t, "\x1b[?7$p"), "\x1b[?7;1$y");
    assert_eq!(ask(&mut t, "\x1b[?1049$p"), "\x1b[?1049;2$y");
    assert_eq!(ask(&mut t, "\x1b[?2004$p"), "\x1b[?2004;2$y");
    assert_eq!(ask(&mut t, "\x1b[?9999$p"), "\x1b[?9999;0$y");
    feed(&mut t, "\x1b[?25l\x1b[?1049h\x1b[?2004h\x1b[?1006h");
    assert_eq!(ask(&mut t, "\x1b[?25$p"), "\x1b[?25;2$y");
    assert_eq!(ask(&mut t, "\x1b[?1049$p"), "\x1b[?1049;1$y");
    assert_eq!(ask(&mut t, "\x1b[?47$p"), "\x1b[?47;1$y");
    assert_eq!(ask(&mut t, "\x1b[?2004$p"), "\x1b[?2004;1$y");
    assert_eq!(ask(&mut t, "\x1b[?1006$p"), "\x1b[?1006;1$y");
    // ?12 reflects the effective blinking (config default: off).
    assert_eq!(ask(&mut t, "\x1b[?12$p"), "\x1b[?12;2$y");
    feed(&mut t, "\x1b[?12h");
    assert_eq!(ask(&mut t, "\x1b[?12$p"), "\x1b[?12;1$y");

    assert_eq!(ask(&mut t, "\x1b[4$p"), "\x1b[4;2$y");
    assert_eq!(ask(&mut t, "\x1b[20$p"), "\x1b[20;2$y");
    feed(&mut t, "\x1b[4;20h");
    assert_eq!(ask(&mut t, "\x1b[4$p"), "\x1b[4;1$y");
    assert_eq!(ask(&mut t, "\x1b[20$p"), "\x1b[20;1$y");
    assert_eq!(ask(&mut t, "\x1b[99$p"), "\x1b[99;0$y");
    // A private mode number asked as ANSI is a different mode.
    assert_eq!(ask(&mut t, "\x1b[25$p"), "\x1b[25;0$y");
}

/// The editor killed -9 at its question (no `?5522l`, no `?1049l`), or
/// `cat` of a file holding `ESC[?1049h ESC[?5522h`: the shell comes back
/// with `nyx setup zsh`'s marks, which are `133;C` and `133;D` only.
#[test]
fn a_finished_command_ends_the_editor_mode() {
    let mut t = term(20, 4);
    feed(&mut t, "\x1b[?1049h\x1b[?5522h");
    assert!(t.mode().contains(TermMode::EDITOR | TermMode::ALT_SCREEN));
    feed(&mut t, "\x1b]133;D;137\x07$ ");
    assert!(!t.mode().contains(TermMode::EDITOR), "still in the editor mode at the prompt");
}

#[test]
fn editor_mode() {
    let mut t = term(80, 24);
    assert!(!t.mode().contains(TermMode::EDITOR));
    assert_eq!(ask(&mut t, "\x1b[?5522$p"), "\x1b[?5522;2$y");
    feed(&mut t, "\x1b[?5522h");
    assert!(t.mode().contains(TermMode::EDITOR));
    assert_eq!(ask(&mut t, "\x1b[?5522$p"), "\x1b[?5522;1$y");
    // Kept when the alternate screen is entered.
    feed(&mut t, "\x1b[?1049h");
    assert!(t.mode().contains(TermMode::EDITOR));
    feed(&mut t, "\x1b[?5522l");
    assert!(!t.mode().contains(TermMode::EDITOR));
    assert_eq!(ask(&mut t, "\x1b[?5522$p"), "\x1b[?5522;2$y");
    feed(&mut t, "\x1b[?1049l");
    // Leaving the alternate screen clears it, however it is left: an
    // editor killed before it could clear the mode leaves no trace.
    for leave in ["\x1b[?1049l", "\x1b[?1047l", "\x1b[?47l"] {
        let enter = leave.replace('l', "h");
        feed(&mut t, &format!("{enter}\x1b[?5522h"));
        assert!(t.mode().contains(TermMode::EDITOR));
        feed(&mut t, leave);
        assert!(!t.mode().contains(TermMode::EDITOR), "{leave:?}");
    }
    // So do a soft reset and a prompt mark.
    feed(&mut t, "\x1b[?5522h\x1b[!p");
    assert!(!t.mode().contains(TermMode::EDITOR));
    feed(&mut t, "\x1b[?5522h\x1b]133;A\x07");
    assert!(!t.mode().contains(TermMode::EDITOR));
    // A shell integration that sends only C and D: a command started or
    // finished means the editor is gone (killed -9 at its question).
    for mark in ["C", "D", "D;137"] {
        feed(&mut t, &format!("\x1b[?1049h\x1b[?5522h\x1b]133;{mark}\x07"));
        assert!(t.mode().contains(TermMode::ALT_SCREEN));
        assert!(!t.mode().contains(TermMode::EDITOR), "{mark}");
        feed(&mut t, "\x1b[?1049l");
    }
    // RIS clears it.
    feed(&mut t, "\x1b[?5522h\x1bc");
    assert!(!t.mode().contains(TermMode::EDITOR));
    // The ANSI mode of the same number is not it.
    feed(&mut t, "\x1b[5522h");
    assert!(!t.mode().contains(TermMode::EDITOR));
}

#[test]
fn osc52_copy_of_megabytes() {
    let mut t = term(80, 24);
    let text = "x".repeat(3 << 20);
    let mut b64 = String::new();
    // Base64 of "xxx" is "eHh4"; 3 MB of 'x' is a whole number of groups.
    for _ in 0..(text.len() / 3) {
        b64.push_str("eHh4");
    }
    feed(&mut t, &format!("\x1b]52;c;{b64}\x07"));
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardStore {
            clipboard: ClipboardKind::Clipboard,
            text
        }]
    );
}

#[test]
fn decrqss() {
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1bP$qm\x1b\\"), "\x1bP1$r0m\x1b\\");
    feed(&mut t, "\x1b[1;3;4:3;31;102;38:5:200m");
    assert_eq!(
        ask(&mut t, "\x1bP$qm\x1b\\"),
        "\x1bP1$r0;1;3;4:3;38:5:200;102m\x1b\\"
    );
    feed(&mut t, "\x1b[0;48;2;1;2;3;58:5:9m");
    assert_eq!(
        ask(&mut t, "\x1bP$qm\x1b\\"),
        "\x1bP1$r0;48:2::1:2:3;58:5:9m\x1b\\"
    );

    assert_eq!(ask(&mut t, "\x1bP$qr\x1b\\"), "\x1bP1$r1;24r\x1b\\");
    feed(&mut t, "\x1b[3;10r");
    assert_eq!(ask(&mut t, "\x1bP$qr\x1b\\"), "\x1bP1$r3;10r\x1b\\");

    // Default cursor: steady block.
    assert_eq!(ask(&mut t, "\x1bP$q q\x1b\\"), "\x1bP1$r2 q\x1b\\");
    feed(&mut t, "\x1b[5 q");
    assert_eq!(ask(&mut t, "\x1bP$q q\x1b\\"), "\x1bP1$r5 q\x1b\\");
    feed(&mut t, "\x1b[4 q");
    assert_eq!(ask(&mut t, "\x1bP$q q\x1b\\"), "\x1bP1$r4 q\x1b\\");

    assert_eq!(ask(&mut t, "\x1bP$q\"q\x1b\\"), "\x1bP1$r0\"q\x1b\\");
    assert_eq!(ask(&mut t, "\x1bP$qx\x1b\\"), "\x1bP0$r\x1b\\");
    // BEL does not end a DCS: it is part of the data, which makes this an
    // unknown request.
    assert_eq!(ask(&mut t, "\x1bP$qr\x07\x1b\\"), "\x1bP0$r\x1b\\");
}

#[test]
fn window_size_reports() {
    let mut t = term(80, 24);
    t.set_cell_size_px(10, 20);
    assert_eq!(ask(&mut t, "\x1b[14t"), "\x1b[4;480;800t");
    assert_eq!(ask(&mut t, "\x1b[16t"), "\x1b[6;20;10t");
    assert_eq!(ask(&mut t, "\x1b[18t"), "\x1b[8;24;80t");
    t.resize(100, 30);
    assert_eq!(ask(&mut t, "\x1b[14t"), "\x1b[4;600;1000t");
    assert_eq!(ask(&mut t, "\x1b[18t"), "\x1b[8;30;100t");
    // In-band resize reports (?2048) on enable and on each resize.
    assert_eq!(ask(&mut t, "\x1b[?2048h"), "\x1b[48;30;100;600;1000t");
    t.resize(50, 10);
    assert_eq!(
        String::from_utf8(t.take_replies()).unwrap(),
        "\x1b[48;10;50;200;500t"
    );
}

#[test]
fn kitty_keyboard_off_by_default() {
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1b[?u"), "");
    feed(&mut t, "\x1b[>1u\x1b[=3u");
    assert_eq!(t.keyboard_flags(), 0);
    assert_eq!(ask(&mut t, "\x1b[?u"), "");
    // `CSI u` alone is still SCORC.
    feed(&mut t, "\x1b[2;3H\x1b[s\x1b[H\x1b[u");
    assert_eq!(cursor(&t), (2, 1));
}

fn kitty_term() -> Terminal {
    term_with(80, 24, |c| c.kitty_keyboard = true)
}

#[test]
fn kitty_keyboard_flags() {
    let mut t = kitty_term();
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?0u");
    feed(&mut t, "\x1b[>5u");
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?5u");
    assert_eq!(t.keyboard_flags(), 5);
    // `=` changes the current (top) flags: 1 set, 2 or, 3 and-not.
    feed(&mut t, "\x1b[=2;2u");
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?7u");
    feed(&mut t, "\x1b[=5;3u");
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?2u");
    feed(&mut t, "\x1b[=24u");
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?24u");
    feed(&mut t, "\x1b[=1;9u");
    assert_eq!(t.keyboard_flags(), 24, "unknown mode is ignored");
    // Push another level; popping returns to the one below.
    feed(&mut t, "\x1b[>1u");
    assert_eq!(t.keyboard_flags(), 1);
    feed(&mut t, "\x1b[<u");
    assert_eq!(t.keyboard_flags(), 24);
    feed(&mut t, "\x1b[<u");
    assert_eq!(t.keyboard_flags(), 0);
    // Popping an empty stack is harmless.
    feed(&mut t, "\x1b[<5u");
    assert_eq!(ask(&mut t, "\x1b[?u"), "\x1b[?0u");
    // `=` with nothing pushed still sets the current flags.
    feed(&mut t, "\x1b[=3u");
    assert_eq!(t.keyboard_flags(), 3);
    feed(&mut t, "\x1b[<u");
    assert_eq!(t.keyboard_flags(), 0);
    // Unknown bits are masked off.
    feed(&mut t, "\x1b[>255u");
    assert_eq!(t.keyboard_flags(), 31);
    // Pop several at once.
    feed(&mut t, "\x1b[>1u\x1b[>2u\x1b[<2u");
    assert_eq!(t.keyboard_flags(), 31);
    feed(&mut t, "\x1b[<u");
    // Each screen has its own stack.
    feed(&mut t, "\x1b[>4u\x1b[?1049h");
    assert_eq!(t.keyboard_flags(), 0);
    feed(&mut t, "\x1b[>8u");
    assert_eq!(t.keyboard_flags(), 8);
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.keyboard_flags(), 4);
}

#[test]
fn kitty_keyboard_stack_is_bounded() {
    let mut t = kitty_term();
    for i in 0..100u8 {
        feed(&mut t, &format!("\x1b[>{}u", i % 32));
    }
    assert_eq!(t.keyboard_flags(), 99 % 32);
    // Popping everything empties it even though more were pushed.
    feed(&mut t, "\x1b[<1000u");
    assert_eq!(t.keyboard_flags(), 0);
}

#[test]
fn osc_color_queries_echo_terminator() {
    let mut t = term(80, 24);
    assert_eq!(
        ask(&mut t, "\x1b]4;1;?\x07"),
        "\x1b]4;1;rgb:cdcd/0000/0000\x07"
    );
    assert_eq!(
        ask(&mut t, "\x1b]4;1;?\x1b\\"),
        "\x1b]4;1;rgb:cdcd/0000/0000\x1b\\"
    );
    assert_eq!(
        ask(&mut t, "\x1b]4;0;?;255;?\x07"),
        "\x1b]4;0;rgb:0000/0000/0000\x07\x1b]4;255;rgb:eeee/eeee/eeee\x07"
    );
    assert_eq!(
        ask(&mut t, "\x1b]10;?\x07"),
        "\x1b]10;rgb:d8d8/d8d8/d8d8\x07"
    );
    assert_eq!(
        ask(&mut t, "\x1b]11;?\x1b\\"),
        "\x1b]11;rgb:1818/1818/1818\x1b\\"
    );
    // No cursor colour: the foreground is reported.
    assert_eq!(
        ask(&mut t, "\x1b]12;?\x07"),
        "\x1b]12;rgb:d8d8/d8d8/d8d8\x07"
    );
    // Following arguments address the next dynamic colours.
    assert_eq!(
        ask(&mut t, "\x1b]10;?;?\x07"),
        "\x1b]10;rgb:d8d8/d8d8/d8d8\x07\x1b]11;rgb:1818/1818/1818\x07"
    );
    assert!(events(&mut t).is_empty(), "queries change nothing");
}

#[test]
fn osc_color_set_and_reset() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b]4;1;#102030;2;rgb:ff/00/80\x07");
    assert_eq!(events(&mut t), vec![Event::ColorsChanged]);
    assert_eq!(t.palette().indexed(1), Rgb::new(0x10, 0x20, 0x30));
    assert_eq!(t.palette().indexed(2), Rgb::new(0xff, 0, 0x80));
    assert_eq!(
        ask(&mut t, "\x1b]4;1;?\x07"),
        "\x1b]4;1;rgb:1010/2020/3030\x07"
    );
    feed(&mut t, "\x1b]104;1\x07");
    assert_eq!(events(&mut t), vec![Event::ColorsChanged]);
    assert_eq!(t.palette().indexed(1), Rgb::new(0xcd, 0, 0));
    assert_eq!(t.palette().indexed(2), Rgb::new(0xff, 0, 0x80));
    feed(&mut t, "\x1b]104\x07");
    assert_eq!(t.palette().indexed(2), Rgb::new(0, 0xcd, 0));
    assert_eq!(t.palette().indexed_override(2), None);

    feed(
        &mut t,
        "\x1b]10;#010203\x07\x1b]11;rgb:a/b/c\x1b\\\x1b]12;#ff0000\x07",
    );
    assert_eq!(t.palette().foreground(), Rgb::new(1, 2, 3));
    assert_eq!(t.palette().background(), Rgb::new(0xaa, 0xbb, 0xcc));
    assert_eq!(t.palette().cursor(), Some(Rgb::new(0xff, 0, 0)));
    assert_eq!(
        ask(&mut t, "\x1b]12;?\x07"),
        "\x1b]12;rgb:ffff/0000/0000\x07"
    );
    events(&mut t);
    feed(&mut t, "\x1b]110\x07");
    assert_eq!(t.palette().foreground(), Rgb::new(0xd8, 0xd8, 0xd8));
    assert_eq!(t.palette().background(), Rgb::new(0xaa, 0xbb, 0xcc));
    feed(&mut t, "\x1b]111\x07");
    assert_eq!(t.palette().background(), Rgb::new(0x18, 0x18, 0x18));
    feed(&mut t, "\x1b]112\x07");
    assert_eq!(t.palette().cursor(), None);
    assert_eq!(events(&mut t), vec![Event::ColorsChanged; 3]);

    // Invalid specs change nothing.
    feed(
        &mut t,
        "\x1b]4;1;bogus\x07\x1b]10;#12\x07\x1b]4;300;#ffffff\x07",
    );
    assert!(events(&mut t).is_empty());
    assert_eq!(t.palette().indexed(1), Rgb::new(0xcd, 0, 0));
}

#[test]
fn osc52_clipboard_takes_a_large_cut() {
    // 20 MiB of base64, past the limit for other strings, in 1 MiB reads.
    let mut t = term(80, 24);
    t.advance(b"\x1b]52;c;");
    let chunk = "QUFB".repeat(1 << 18);
    for _ in 0..20 {
        t.advance(chunk.as_bytes());
    }
    t.advance(b"\x07");
    let got: Vec<usize> = events(&mut t)
        .into_iter()
        .filter_map(|e| match e {
            Event::ClipboardStore { text, .. } => {
                assert!(text.bytes().all(|b| b == b'A'));
                Some(text.len())
            }
            _ => None,
        })
        .collect();
    assert_eq!(got, [15 << 20]);
}

#[test]
fn osc52_clipboard() {
    // Reads are refused by default.
    let mut t = term(80, 24);
    assert_eq!(ask(&mut t, "\x1b]52;c;?\x07"), "");
    assert!(events(&mut t).is_empty());

    feed(&mut t, "\x1b]52;c;aGVsbG8=\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardStore {
            clipboard: ClipboardKind::Clipboard,
            text: "hello".into()
        }]
    );
    feed(&mut t, "\x1b]52;p;d29ybGQ=\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardStore {
            clipboard: ClipboardKind::Primary,
            text: "world".into()
        }]
    );
    feed(&mut t, "\x1b]52;s0;eA==\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardStore {
            clipboard: ClipboardKind::Other(b's'),
            text: "x".into()
        }]
    );
    // An empty selection parameter means the clipboard.
    feed(&mut t, "\x1b]52;;eQ==\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardStore {
            clipboard: ClipboardKind::Clipboard,
            text: "y".into()
        }]
    );
    // Not base64, or not UTF-8: ignored.
    feed(&mut t, "\x1b]52;c;!!!\x07\x1b]52;c;/w==\x07");
    assert!(events(&mut t).is_empty());

    let mut t = term_with(80, 24, |c| c.allow_clipboard_read = true);
    feed(&mut t, "\x1b]52;c;?\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardLoad {
            clipboard: ClipboardKind::Clipboard,
            terminator: Terminator::St
        }]
    );
    feed(&mut t, "\x1b]52;p;?\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::ClipboardLoad {
            clipboard: ClipboardKind::Primary,
            terminator: Terminator::Bel
        }]
    );
    assert!(!t.has_replies());
    t.clipboard_reply(ClipboardKind::Primary, "hi", Terminator::Bel);
    assert_eq!(
        String::from_utf8(t.take_replies()).unwrap(),
        "\x1b]52;p;aGk=\x07"
    );
    t.clipboard_reply(ClipboardKind::Clipboard, "", Terminator::St);
    assert_eq!(
        String::from_utf8(t.take_replies()).unwrap(),
        "\x1b]52;c;\x1b\\"
    );

    let mut t = term_with(80, 24, |c| c.allow_clipboard_write = false);
    feed(&mut t, "\x1b]52;c;aGVsbG8=\x07");
    assert!(events(&mut t).is_empty());
}
