//! Terminal-level tests through the public API, with the default (xterm)
//! configuration unless a test says otherwise.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use nyx_vt::{
    ClipboardKind, Config, CursorShape, DeleteTarget, Event, Flags, GraphicsCommand,
    GraphicsContext, GraphicsHandler, GraphicsProtocol, Point, Rgb, Scroll, SelectionKind,
    SemanticMark, Side, TermMode, Terminal, Terminator, UnderlineStyle,
};

// ----- helpers ----------------------------------------------------------

fn term(cols: usize, lines: usize) -> Terminal {
    Terminal::new(cols, lines, Config::default())
}

fn term_with(cols: usize, lines: usize, f: impl FnOnce(&mut Config)) -> Terminal {
    let mut c = Config::default();
    f(&mut c);
    Terminal::new(cols, lines, c)
}

fn feed(t: &mut Terminal, s: &str) {
    t.advance(s.as_bytes());
}

/// Feed `s` and return the reply bytes as a string.
fn ask(t: &mut Terminal, s: &str) -> String {
    t.take_replies();
    feed(t, s);
    String::from_utf8(t.take_replies()).unwrap()
}

fn events(t: &mut Terminal) -> Vec<Event> {
    t.drain_events().collect()
}

/// Text of `line` without wide-character spacers, trailing blanks trimmed.
fn text(t: &Terminal, line: i32) -> String {
    let row = t.row(line).expect("row exists");
    let mut s = String::new();
    for (x, c) in row.cells().iter().enumerate() {
        if c.flags
            .intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER)
        {
            continue;
        }
        s.push(c.ch);
        s.extend(row.zerowidth(x));
    }
    s.trim_end_matches(' ').to_string()
}

fn screen(t: &Terminal) -> Vec<String> {
    (0..t.lines() as i32).map(|y| text(t, y)).collect()
}

fn cursor(t: &Terminal) -> (usize, usize) {
    let c = t.cursor();
    (c.col, c.line)
}

fn cell(t: &Terminal, line: i32, col: usize) -> nyx_vt::Cell {
    *t.cell(Point::new(line, col)).expect("cell exists")
}

/// Every wide character is followed by its spacer and every spacer follows
/// a wide character.
fn assert_wide_consistent(t: &Terminal) {
    let first = -(t.history_len() as i32);
    for line in first..t.lines() as i32 {
        let cells = t.row(line).unwrap().cells();
        for x in 0..cells.len() {
            let f = cells[x].flags;
            if f.contains(Flags::WIDE) {
                assert!(
                    x + 1 < cells.len() && cells[x + 1].flags.contains(Flags::WIDE_SPACER),
                    "wide char without spacer at {line},{x}"
                );
            }
            if f.contains(Flags::WIDE_SPACER) {
                assert!(
                    x > 0 && cells[x - 1].flags.contains(Flags::WIDE),
                    "spacer without wide char at {line},{x}"
                );
            }
        }
    }
}

fn select(
    t: &mut Terminal,
    kind: SelectionKind,
    a: (i32, usize, Side),
    b: (i32, usize, Side),
) -> Option<String> {
    t.start_selection(kind, Point::new(a.0, a.1), a.2);
    t.update_selection(Point::new(b.0, b.1), b.2);
    t.selection_to_string()
}

fn damaged_rows(t: &Terminal) -> Option<Vec<usize>> {
    match t.damage() {
        nyx_vt::Damage::Full => None,
        nyx_vt::Damage::Rows(r) => Some(r.collect()),
    }
}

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

// ----- OSC --------------------------------------------------------------

#[test]
fn titles_and_icon_name() {
    let mut t = term(80, 24);
    assert_eq!(t.title(), None);
    feed(&mut t, "\x1b]0;zero\x07");
    assert_eq!(events(&mut t), vec![Event::Title("zero".into())]);
    feed(&mut t, "\x1b]2;two;with;semicolons\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("two;with;semicolons".into())]
    );
    assert_eq!(t.title(), Some("two;with;semicolons"));
    feed(&mut t, "\x1b]1;icon\x07");
    assert_eq!(events(&mut t), vec![Event::IconName("icon".into())]);
    assert_eq!(
        t.title(),
        Some("two;with;semicolons"),
        "OSC 1 leaves the title"
    );
    feed(&mut t, "\x1b]2;caf\u{e9} \u{1F600}\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("caf\u{e9} \u{1F600}".into())]
    );

    // An empty title resets it.
    feed(&mut t, "\x1b]2;\x07");
    assert_eq!(events(&mut t), vec![Event::ResetTitle]);
    assert_eq!(t.title(), None);
    feed(&mut t, "\x1b]0;\x1b\\");
    assert_eq!(events(&mut t), vec![Event::ResetTitle]);

    // RIS resets a set title.
    feed(&mut t, "\x1b]2;x\x07");
    events(&mut t);
    feed(&mut t, "\x1bc");
    assert!(events(&mut t).contains(&Event::ResetTitle));
    assert_eq!(t.title(), None);
}

#[test]
fn title_stack() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b]2;one\x07\x1b[22t\x1b]2;two\x07");
    events(&mut t);
    feed(&mut t, "\x1b[23t");
    assert_eq!(events(&mut t), vec![Event::Title("one".into())]);
    assert_eq!(t.title(), Some("one"));
    // Popping an empty stack does nothing.
    feed(&mut t, "\x1b[23t");
    assert!(events(&mut t).is_empty());
    assert_eq!(t.title(), Some("one"));

    // A title pushed while unset pops back to "no title".
    let mut t = term(80, 24);
    feed(&mut t, "\x1b[22;0t\x1b]2;temp\x07\x1b[23;0t");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("temp".into()), Event::ResetTitle]
    );
    assert_eq!(t.title(), None);

    // Nested pushes pop in reverse order.
    feed(
        &mut t,
        "\x1b]2;a\x07\x1b[22t\x1b]2;b\x07\x1b[22t\x1b]2;c\x07",
    );
    events(&mut t);
    feed(&mut t, "\x1b[23t\x1b[23t");
    assert_eq!(
        events(&mut t),
        vec![Event::Title("b".into()), Event::Title("a".into())]
    );
}

#[test]
fn title_stack_is_bounded() {
    // A pushed title is stored cut to a few KiB, on a character boundary.
    let mut t = term(80, 24);
    let long = "\u{e9}".repeat(100_000);
    feed(
        &mut t,
        &format!("\x1b]2;{long}\x07\x1b[22t\x1b]2;x\x07\x1b[23t"),
    );
    let popped = t.title().expect("title restored");
    assert!(popped.len() <= 4096, "{}", popped.len());
    assert!(!popped.is_empty());
    assert!(popped.chars().all(|c| c == '\u{e9}'));

    // Only the most recent pushes are kept.
    let mut t = term(80, 24);
    for i in 0..20 {
        feed(&mut t, &format!("\x1b]2;t{i}\x07\x1b[22t"));
    }
    events(&mut t);
    for _ in 0..20 {
        feed(&mut t, "\x1b[23t");
    }
    let popped: Vec<Event> = events(&mut t);
    assert_eq!(popped.len(), 10);
    assert_eq!(popped[0], Event::Title("t19".into()));
    assert_eq!(popped[9], Event::Title("t10".into()));
}

#[test]
fn osc7_working_directory() {
    let mut t = term(80, 24);
    feed(
        &mut t,
        "\x1b]7;file://host.example/home/me/my%20dir%2Fx\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![Event::CwdChanged("/home/me/my dir/x".into())]
    );
    assert_eq!(t.cwd(), Some("/home/me/my dir/x"));
    feed(&mut t, "\x1b]7;file:///tmp/%e2%9c%93\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::CwdChanged("/tmp/\u{2713}".into())]
    );
    // A bare path is accepted too.
    feed(&mut t, "\x1b]7;/srv\x07");
    assert_eq!(t.cwd(), Some("/srv"));
    events(&mut t);
    // A URL without a path, or another scheme, is ignored.
    feed(
        &mut t,
        "\x1b]7;file://host\x07\x1b]7;http://x/y\x07\x1b]7;\x07",
    );
    assert!(events(&mut t).is_empty());
    assert_eq!(t.cwd(), Some("/srv"));
    // A broken escape is kept literally.
    feed(&mut t, "\x1b]7;file:///a%zzb%4\x07");
    assert_eq!(t.cwd(), Some("/a%zzb%4"));
    // iTerm2's CurrentDir.
    events(&mut t);
    feed(&mut t, "\x1b]1337;CurrentDir=/var/log\x07");
    assert_eq!(events(&mut t), vec![Event::CwdChanged("/var/log".into())]);
    assert_eq!(t.cwd(), Some("/var/log"));
}

#[test]
fn osc8_hyperlinks() {
    let mut t = term(20, 3);
    feed(
        &mut t,
        "ab\x1b]8;id=x;http://e.com/\x07link\x1b]8;;\x07 after",
    );
    for col in 0..12 {
        let link = t
            .cell_extra(Point::new(0, col))
            .and_then(|e| e.hyperlink.clone());
        if (2..6).contains(&col) {
            let link = link.expect("linked cell");
            assert_eq!(link.uri, "http://e.com/");
            assert_eq!(link.id.as_deref(), Some("x"));
        } else {
            assert!(link.is_none(), "col {col} must not be linked");
        }
    }
    // Without an id; the link survives a line wrap.
    feed(
        &mut t,
        "\r\n\x1b]8;;https://w/\x1b\\0123456789012345678901\x1b]8;;\x1b\\",
    );
    let l = t
        .cell_extra(Point::new(2, 1))
        .unwrap()
        .hyperlink
        .clone()
        .unwrap();
    assert_eq!(l.uri, "https://w/");
    assert_eq!(l.id, None);
    assert!(
        t.cell_extra(Point::new(2, 2))
            .and_then(|e| e.hyperlink.clone())
            .is_none()
    );
}

#[test]
fn osc133_semantic_marks() {
    let mut t = term(20, 6);
    feed(
        &mut t,
        "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::CommandStarted { abs_row: 1 },
            Event::CommandFinished { exit: Some(0) }
        ]
    );
    assert_eq!(
        t.semantic_marks(),
        vec![
            (0, SemanticMark::PromptStart),
            (1, SemanticMark::OutputStart),
            (2, SemanticMark::CommandEnd(Some(0))),
        ]
    );
    assert_eq!(t.row(0).unwrap().mark(), SemanticMark::PromptStart);
    // A prompt start replaces another mark on the same row.
    feed(&mut t, "\x1b]133;A\x1b\\");
    assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    feed(
        &mut t,
        "\r\n\x1b]133;D\x07\r\n\x1b]133;D;-2\x07\r\n\x1b]133;D;abc\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::CommandFinished { exit: None },
            Event::CommandFinished { exit: Some(-2) },
            Event::CommandFinished { exit: None },
        ]
    );
    assert_eq!(t.row(4).unwrap().mark(), SemanticMark::CommandEnd(Some(-2)));
    // Marks scroll into history with their rows.
    feed(&mut t, "\r\n\n\n");
    let marks = t.semantic_marks();
    assert_eq!(marks[0], (-3, SemanticMark::PromptStart));
    assert_eq!(marks.len(), 6);
    // Unknown kinds are ignored.
    feed(&mut t, "\x1b]133;Z\x07");
    assert_eq!(t.semantic_marks().len(), 6);
}

#[test]
fn osc133_command_start_tells_its_absolute_row() {
    let mut t = term(20, 3);
    // Two whole commands in one read, the second once rows scrolled off.
    feed(
        &mut t,
        "\x1b]133;C\x07a\r\nb\r\n\x1b]133;D;0\x07\r\nc\r\n\x1b]133;C\x07d\r\n",
    );
    let starts: Vec<u64> = events(&mut t)
        .into_iter()
        .filter_map(|e| match e {
            Event::CommandStarted { abs_row } => Some(abs_row),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [0, 4]);
    assert_eq!(t.abs_line(t.cursor().line as i32), 5);
}

/// A mark on a later row of a wrapped line survives a reflow: it goes to
/// the row that now holds the start of the row it was on, or to the line's
/// first row when that is where the text before it now fits.
#[test]
fn osc133_mark_on_a_wrapped_row_survives_reflow() {
    let mut t = term(4, 3);
    feed(&mut t, "abcde\x1b]133;B\x07fgh");
    assert_eq!(t.semantic_marks(), vec![(1, SemanticMark::InputStart)]);
    t.resize(2, 3);
    // "abcdefgh" in rows "ab" "cd" "ef" "gh": "efgh" starts on "ef".
    let marks = t.semantic_marks();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0].1, SemanticMark::InputStart);
    let row = t.row(marks[0].0).unwrap();
    assert_eq!(row.cells()[0].ch, 'e');

    let mut t = term(4, 3);
    feed(&mut t, "abcde\x1b]133;B\x07f");
    t.resize(8, 3);
    assert_eq!(t.semantic_marks(), vec![(0, SemanticMark::InputStart)]);

    // A line with marks on both its rows keeps both when they stay apart
    // (a prompt the shell does not redraw, so it is rewrapped).
    let mut t = term(4, 3);
    feed(&mut t, "\x1b]133;A;redraw=0\x07abcde\x1b]133;B\x07fgh");
    t.resize(2, 4);
    let marks = t.semantic_marks();
    assert_eq!(marks.len(), 2, "{marks:?}");
    assert_eq!(marks[0].1, SemanticMark::PromptStart);
    assert_eq!(t.row(marks[0].0).unwrap().cells()[0].ch, 'a');
    assert_eq!(marks[1].1, SemanticMark::InputStart);
    assert_eq!(t.row(marks[1].0).unwrap().cells()[0].ch, 'e');
}

/// A command without output leaves its output start and its end on the
/// same row, where the next prompt goes: the end is what the row keeps.
#[test]
fn osc133_command_end_replaces_an_empty_output() {
    let mut t = term(20, 6);
    feed(&mut t, "\x1b]133;D;0\x07$ true\r\n\x1b]133;C\x07\x1b]133;D;0\x07$ ");
    assert_eq!(
        t.semantic_marks(),
        vec![(0, SemanticMark::CommandEnd(Some(0))), (1, SemanticMark::CommandEnd(Some(0)))]
    );
    // Neither replaces a prompt start, and a second end keeps the first.
    feed(&mut t, "\r\n\x1b]133;A\x07\x1b]133;D;1\x07\r\n\x1b]133;D;2\x07\x1b]133;D;3\x07");
    assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    assert_eq!(t.row(3).unwrap().mark(), SemanticMark::CommandEnd(Some(2)));
    // An output start does not replace an end.
    feed(&mut t, "\x1b]133;C\x07");
    assert_eq!(t.row(3).unwrap().mark(), SemanticMark::CommandEnd(Some(2)));
}

#[test]
fn user_vars() {
    let mut t = term(20, 4);
    // "hi there" and an empty value (clear), BEL and ST terminated.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=aGkgdGhlcmU=\x07\x1b]1337;SetUserVar=b=\x1b\\",
    );
    assert_eq!(
        events(&mut t),
        vec![
            Event::UserVar {
                name: "a".into(),
                value: "hi there".into()
            },
            Event::UserVar {
                name: "b".into(),
                value: String::new()
            },
        ]
    );
    // The newest value of a name replaces a pending one.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=MQ==\x07\x1b]1337;SetUserVar=a=Mg==\x07",
    );
    assert_eq!(
        events(&mut t),
        vec![Event::UserVar {
            name: "a".into(),
            value: "2".into()
        }]
    );
    // Bad base64, not UTF-8, no value, no name: ignored, and printed nothing.
    feed(
        &mut t,
        "\x1b]1337;SetUserVar=a=!!\x07\x1b]1337;SetUserVar=a=/w==\x07\
         \x1b]1337;SetUserVar=a\x07\x1b]1337;SetUserVar==aGk=\x07",
    );
    assert_eq!(events(&mut t), vec![]);
    assert_eq!(t.cursor().col, 0);
    // Too long a name or value.
    let name = "n".repeat(nyx_vt::USER_VAR_NAME_MAX + 1);
    feed(&mut t, &format!("\x1b]1337;SetUserVar={name}=aGk=\x07"));
    let value = nyx_vt::base64::encode(&vec![b'x'; nyx_vt::USER_VAR_VALUE_MAX + 1]);
    feed(&mut t, &format!("\x1b]1337;SetUserVar=a={value}\x07"));
    assert_eq!(events(&mut t), vec![]);
    let value = nyx_vt::base64::encode(&vec![b'x'; nyx_vt::USER_VAR_VALUE_MAX]);
    feed(&mut t, &format!("\x1b]1337;SetUserVar=a={value}\x07"));
    assert_eq!(events(&mut t).len(), 1);
}

#[test]
fn notifications() {
    let mut t = term(80, 24);
    feed(&mut t, "\x1b]9;build done\x07");
    assert_eq!(
        events(&mut t),
        vec![Event::Notification {
            title: String::new(),
            body: "build done".into()
        }]
    );
    // ConEmu progress reports are not notifications.
    feed(&mut t, "\x1b]9;4;1;50\x07");
    assert!(events(&mut t).is_empty());
    feed(&mut t, "\x1b]777;notify;Title;Body; with semicolon\x1b\\");
    assert_eq!(
        events(&mut t),
        vec![Event::Notification {
            title: "Title".into(),
            body: "Body; with semicolon".into()
        }]
    );
    feed(&mut t, "\x1b]777;other;x;y\x07");
    assert!(events(&mut t).is_empty());
}

#[test]
fn osc_cancelled_and_unknown() {
    let mut t = term(20, 3);
    feed(&mut t, "\x1b]2;foo\x18bar");
    assert!(events(&mut t).is_empty());
    assert_eq!(t.title(), None);
    assert_eq!(text(&t, 0), "bar");
    feed(&mut t, "\x1b]2;foo\x1abaz");
    assert!(events(&mut t).is_empty());
    // An OSC whose ESC is not followed by `\` still ends there; the
    // following escape sequence is carried out.
    feed(&mut t, "\r\x1b]2;t\x1b[2Cz");
    assert_eq!(events(&mut t), vec![Event::Title("t".into())]);
    assert_eq!(cursor(&t), (3, 0));

    let before = screen(&t);
    let cur = cursor(&t);
    feed(
        &mut t,
        "\x1b]5555;x\x07\x1b]abc;def\x07\x1b];\x07\x1b]\x07\x1b]99999999999999;x\x1b\\",
    );
    assert!(events(&mut t).is_empty());
    assert!(!t.has_replies());
    assert_eq!(screen(&t), before);
    assert_eq!(cursor(&t), cur);
}

#[test]
fn bell_event() {
    let mut t = term(10, 2);
    feed(&mut t, "a\x07b\x07");
    assert_eq!(events(&mut t), vec![Event::Bell, Event::Bell]);
    assert_eq!(text(&t, 0), "ab");
    // BEL ends an OSC instead of ringing.
    feed(&mut t, "\x1b]2;x\x07");
    assert_eq!(events(&mut t), vec![Event::Title("x".into())]);
}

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

// ----- selection ----------------------------------------------------------

#[test]
fn selection_simple() {
    let mut t = term(20, 3);
    feed(&mut t, "hello world\r\nsecond line");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 4, Side::Right)
        )
        .as_deref(),
        Some("hello")
    );
    // Reversed anchors.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 10, Side::Right),
            (0, 6, Side::Left)
        )
        .as_deref(),
        Some("world")
    );
    // Starting on the right half of a cell excludes it.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 4, Side::Right),
            (1, 5, Side::Left)
        )
        .as_deref(),
        Some(" world\nsecon")
    );
    // A click without movement selects nothing.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 3, Side::Left),
            (0, 3, Side::Left)
        ),
        None
    );
    let r = t.selection_range();
    assert_eq!(r, None);
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 1, Side::Left),
        (1, 2, Side::Right),
    );
    let r = t.selection_range().unwrap();
    assert_eq!(
        (r.start, r.end, r.block),
        (Point::new(0, 1), Point::new(1, 2), false)
    );
    assert!(r.contains(Point::new(0, 19)));
    assert!(!r.contains(Point::new(1, 3)));
    t.clear_selection();
    assert!(!t.has_selection());
    assert_eq!(t.selection_to_string(), None);
}

#[test]
fn selection_semantic() {
    let mut t = term(30, 3);
    feed(&mut t, "foo bar,baz (qux) \u{4e2d}\u{6587}x end");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 5, Side::Left),
            (0, 5, Side::Left)
        )
        .as_deref(),
        Some("bar")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 9, Side::Left),
            (0, 9, Side::Left)
        )
        .as_deref(),
        Some("baz")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 14, Side::Left),
            (0, 14, Side::Left)
        )
        .as_deref(),
        Some("qux")
    );
    // Wide chars, clicked on the spacer.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 19, Side::Left),
            (0, 19, Side::Left)
        )
        .as_deref(),
        Some("\u{4e2d}\u{6587}x")
    );
    // Dragging extends by words.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 1, Side::Left),
            (0, 9, Side::Left)
        )
        .as_deref(),
        Some("foo bar,baz")
    );
    // On a separator, just that cell.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 7, Side::Left),
            (0, 7, Side::Left)
        )
        .as_deref(),
        Some(",")
    );

    let mut t = term_with(30, 3, |c| c.word_separators = "".into());
    feed(&mut t, "foo bar,baz (qux)");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (0, 5, Side::Left),
            (0, 5, Side::Left)
        )
        .as_deref(),
        Some("bar,baz")
    );

    // Words continue across a soft wrap.
    let mut t = term(5, 3);
    feed(&mut t, "ab cdefgh ij");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Semantic,
            (1, 0, Side::Left),
            (1, 0, Side::Left)
        )
        .as_deref(),
        Some("cdefgh")
    );
}

#[test]
fn selection_lines() {
    let mut t = term(5, 4);
    feed(&mut t, "abc\r\nabcdefgh\r\nxyz");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (0, 1, Side::Left),
            (0, 1, Side::Left)
        )
        .as_deref(),
        Some("abc")
    );
    // A soft-wrapped line is selected whole from either row.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (2, 0, Side::Left),
            (2, 0, Side::Left)
        )
        .as_deref(),
        Some("abcdefgh")
    );
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (1, 4, Side::Left),
            (3, 0, Side::Left)
        )
        .as_deref(),
        Some("abcdefgh\nxyz")
    );
    let r = t.selection_range().unwrap();
    assert_eq!((r.start, r.end), (Point::new(1, 0), Point::new(3, 4)));
}

#[test]
fn selection_block() {
    let mut t = term(5, 3);
    feed(&mut t, "abcde\r\nfghij\r\nklmno");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Block,
            (0, 1, Side::Left),
            (2, 3, Side::Right)
        )
        .as_deref(),
        Some("bcd\nghi\nlmn")
    );
    // Dragged right to left.
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Block,
            (2, 3, Side::Right),
            (0, 1, Side::Left)
        )
        .as_deref(),
        Some("bcd\nghi\nlmn")
    );
    let r = t.selection_range().unwrap();
    assert!(r.block);
    assert!(r.contains(Point::new(1, 2)));
    assert!(!r.contains(Point::new(1, 0)));
}

#[test]
fn selection_survives_scrolling() {
    let mut t = term(10, 3);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (1, 0, Side::Left),
            (1, 2, Side::Right)
        )
        .as_deref(),
        Some("bbb")
    );
    feed(&mut t, "\r\nddd\r\neee");
    assert!(t.has_selection());
    assert_eq!(t.selection_to_string().as_deref(), Some("bbb"));
    let r = t.selection_range().unwrap();
    assert_eq!(r.start, Point::new(-1, 0));
    // Viewing history does not change it either.
    t.scroll_display(Scroll::Top);
    assert_eq!(t.selection_to_string().as_deref(), Some("bbb"));
    t.scroll_display(Scroll::Bottom);
    // Once its lines leave the scrollback it is gone.
    let mut t = term_with(10, 2, |c| c.scrollback = 1);
    feed(&mut t, "aaa\r\nbbb");
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 0, Side::Left),
        (0, 2, Side::Right),
    );
    feed(&mut t, "\r\n");
    assert!(t.has_selection());
    feed(&mut t, "\r\n");
    assert!(!t.has_selection());
}

#[test]
fn selection_cleared_by_writes_over_it() {
    let mut t = term(10, 4);
    feed(&mut t, "aaa\r\nbbb\r\nccc");
    select(
        &mut t,
        SelectionKind::Simple,
        (1, 0, Side::Left),
        (1, 2, Side::Right),
    );
    // Writing elsewhere keeps it.
    feed(&mut t, "\x1b[3;5Hx\x1b[1;1H\x1b[K");
    assert!(t.has_selection());
    // Writing on its line clears it.
    feed(&mut t, "\x1b[2;8Hy");
    assert!(!t.has_selection());
    // So do erases and line edits.
    for edit in [
        "\x1b[2;1H\x1b[K",
        "\x1b[2;1H\x1b[X",
        "\x1b[2;1H\x1b[P",
        "\x1b[2;1H\x1b[@",
        "\x1b[2J",
        "\x1b[1;1H\x1b[M",
        "\x1b[1;1H\x1b[L",
    ] {
        let mut t = term(10, 4);
        feed(&mut t, "aaa\r\nbbb\r\nccc");
        select(
            &mut t,
            SelectionKind::Simple,
            (1, 0, Side::Left),
            (1, 2, Side::Right),
        );
        feed(&mut t, edit);
        assert!(!t.has_selection(), "{edit:?} keeps the selection");
    }
    // Resizing clears it.
    let mut t = term(10, 4);
    feed(&mut t, "aaa");
    select(
        &mut t,
        SelectionKind::Simple,
        (0, 0, Side::Left),
        (0, 2, Side::Right),
    );
    t.resize(12, 4);
    assert!(!t.has_selection());
}

#[test]
fn selection_text_rules() {
    // Soft wraps joined, hard newlines kept.
    let mut t = term(5, 4);
    feed(&mut t, "abcdefgh\r\nij");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (2, 4, Side::Right)
        )
        .as_deref(),
        Some("abcdefgh\nij")
    );
    // Trailing spaces trimmed on hard lines, kept inside text.
    let mut t = term(10, 3);
    feed(&mut t, "a  b   \r\nc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 9, Side::Right)
        )
        .as_deref(),
        Some("a  b\nc")
    );
    // A soft-wrapped row ending in spaces keeps them (they are text).
    let mut t = term(4, 3);
    feed(&mut t, "ab  cd");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 3, Side::Right)
        )
        .as_deref(),
        Some("ab  cd")
    );
    // Wide chars once, combining marks kept.
    let mut t = term(10, 2);
    feed(&mut t, "\u{4e2d}\u{6587}e\u{301}!");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 9, Side::Right)
        )
        .as_deref(),
        Some("\u{4e2d}\u{6587}e\u{301}!")
    );
    // A wide char wrapped to the next row leaves no space behind.
    let mut t = term(5, 2);
    feed(&mut t, "abcd\u{4e2d}");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (1, 4, Side::Right)
        )
        .as_deref(),
        Some("abcd\u{4e2d}")
    );
    // Tabs come back as tabs.
    let mut t = term(20, 2);
    feed(&mut t, "a\tb\t\tc");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (0, 19, Side::Right)
        )
        .as_deref(),
        Some("a\tb\t\tc")
    );
    // Blank lines between text stay.
    let mut t = term(5, 4);
    feed(&mut t, "a\r\n\r\n\r\nb");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Simple,
            (0, 0, Side::Left),
            (3, 4, Side::Right)
        )
        .as_deref(),
        Some("a\n\n\nb")
    );
    // Selection reaching into history.
    let mut t = term(5, 2);
    feed(&mut t, "1\r\n2\r\n3\r\n4");
    assert_eq!(
        select(
            &mut t,
            SelectionKind::Lines,
            (-2, 0, Side::Left),
            (1, 0, Side::Left)
        )
        .as_deref(),
        Some("1\n2\n3\n4")
    );
}

// ----- links --------------------------------------------------------------

#[test]
fn url_detection() {
    let mut t = term(60, 4);
    feed(
        &mut t,
        "see https://example.com/path. or (http://e.org/a_(b)) ok",
    );
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://example.com/path");
    assert_eq!(
        (l.start, l.end, l.explicit),
        (Point::new(0, 4), Point::new(0, 27), false)
    );
    // The first and last character of the URL count, the trimmed dot not.
    assert!(t.link_at(Point::new(0, 4)).is_some());
    assert!(t.link_at(Point::new(0, 27)).is_some());
    assert!(t.link_at(Point::new(0, 28)).is_none());
    assert!(t.link_at(Point::new(0, 3)).is_none());
    let l = t.link_at(Point::new(0, 40)).unwrap();
    assert_eq!(l.uri, "http://e.org/a_(b)");
    assert_eq!(l.end, Point::new(0, 51));
    assert!(t.link_at(Point::new(0, 52)).is_none());
    // A scheme alone is not a link; neither is one glued to a word.
    feed(&mut t, "\r\nhttps:// xhttps://a.b mailto:me@x.y");
    assert!(t.link_at(Point::new(1, 2)).is_none());
    assert!(t.link_at(Point::new(1, 14)).is_none());
    assert_eq!(t.link_at(Point::new(1, 26)).unwrap().uri, "mailto:me@x.y");
    // Quotes and angle brackets end a URL.
    feed(&mut t, "\r\n<https://a.b/c>, \"http://q.r/s\"");
    assert_eq!(t.link_at(Point::new(2, 5)).unwrap().uri, "https://a.b/c");
    assert_eq!(t.link_at(Point::new(2, 22)).unwrap().uri, "http://q.r/s");
    // Out of range points.
    assert!(t.link_at(Point::new(100, 0)).is_none());
    assert!(t.link_at(Point::new(-100, 0)).is_none());
    assert!(t.link_at(Point::new(0, 1000)).is_none());
}

#[test]
fn url_across_soft_wrap() {
    let mut t = term(20, 4);
    feed(&mut t, "xx https://example.com/abcdefghij end");
    assert!(t.row(0).unwrap().is_wrapped());
    let l = t.link_at(Point::new(1, 5)).unwrap();
    assert_eq!(l.uri, "https://example.com/abcdefghij");
    assert_eq!((l.start, l.end), (Point::new(0, 3), Point::new(1, 12)));
    assert_eq!(t.link_at(Point::new(0, 3)).unwrap(), l);
    // A hard line break ends it.
    let mut t = term(20, 4);
    feed(&mut t, "xx https://example.co\r\nm/abc");
    assert_eq!(
        t.link_at(Point::new(0, 5)).unwrap().uri,
        "https://example.co"
    );
    assert!(t.link_at(Point::new(1, 1)).is_none());
}

#[test]
fn explicit_hyperlinks_found() {
    let mut t = term(10, 3);
    feed(&mut t, "a\x1b]8;;http://x.y/\x07click here\x1b]8;;\x07 b");
    let l = t.link_at(Point::new(0, 3)).unwrap();
    assert_eq!(l.uri, "http://x.y/");
    assert!(l.explicit);
    assert_eq!((l.start, l.end), (Point::new(0, 1), Point::new(1, 0)));
    assert_eq!(t.link_at(Point::new(1, 0)).unwrap(), l);
    assert!(t.link_at(Point::new(0, 0)).is_none());
    assert!(t.link_at(Point::new(1, 2)).is_none());
    // Explicit links win over URLs in their text.
    let mut t = term(40, 2);
    feed(
        &mut t,
        "\x1b]8;;http://real/\x07https://shown.example\x1b]8;;\x07",
    );
    assert_eq!(t.link_at(Point::new(0, 5)).unwrap().uri, "http://real/");
    // Two adjacent links with different targets are separate.
    let mut t = term(20, 2);
    feed(&mut t, "\x1b]8;;a:1\x07aa\x1b]8;;a:2\x07bb\x1b]8;;\x07");
    let l = t.link_at(Point::new(0, 1)).unwrap();
    assert_eq!((l.uri.as_str(), l.end), ("a:1", Point::new(0, 1)));
    let l = t.link_at(Point::new(0, 2)).unwrap();
    assert_eq!((l.uri.as_str(), l.start), ("a:2", Point::new(0, 2)));
}

// ----- images -------------------------------------------------------------

/// Protocol, cursor, alternate screen and DCS parameters of a payload.
type Begin = (GraphicsProtocol, (usize, usize), bool, Vec<u16>);

#[derive(Default, Debug)]
struct Log {
    begins: Vec<Begin>,
    data: Vec<u8>,
    ends: Vec<bool>,
    chunks: usize,
}

struct Recorder {
    log: Arc<Mutex<Log>>,
    /// Commands returned for each payload.
    answer: Vec<GraphicsCommand>,
}

impl GraphicsHandler for Recorder {
    fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext) {
        self.log.lock().unwrap().begins.push((
            protocol,
            ctx.cursor,
            ctx.alt_screen,
            ctx.dcs_params.clone(),
        ));
    }

    fn data(&mut self, chunk: &[u8]) {
        let mut l = self.log.lock().unwrap();
        l.data.extend_from_slice(chunk);
        l.chunks += 1;
    }

    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        self.log.lock().unwrap().ends.push(aborted);
        if !aborted {
            out.extend(self.answer.iter().cloned());
        }
    }
}

fn place(image_id: u32, cols: u16, rows: u16, move_cursor: bool) -> GraphicsCommand {
    GraphicsCommand::Place {
        image_id,
        placement_id: 0,
        cols,
        rows,
        offset_px: (0, 0),
        z: 0,
        move_cursor,
    }
}

fn with_handler(t: &mut Terminal, answer: Vec<GraphicsCommand>) -> Arc<Mutex<Log>> {
    let log = Arc::new(Mutex::new(Log::default()));
    t.set_graphics_handler(Some(Box::new(Recorder {
        log: log.clone(),
        answer,
    })));
    log
}

const KITTY: &str = "\x1b_Ga=T,f=100,i=1;iVBORw0KGgo=\x1b\\";
const ITERM: &str = "\x1b]1337;File=inline=1;size=8:iVBORw0KGgo=\x07";

#[test]
fn kitty_payload_streamed() {
    for bytewise in [false, true] {
        let mut t = term(20, 5);
        let log = with_handler(&mut t, vec![place(1, 2, 1, false)]);
        feed(&mut t, "ab");
        if bytewise {
            for b in KITTY.bytes() {
                t.advance(&[b]);
            }
        } else {
            feed(&mut t, KITTY);
        }
        let l = log.lock().unwrap();
        assert_eq!(
            l.begins,
            vec![(GraphicsProtocol::Kitty, (2, 0), false, vec![])]
        );
        assert_eq!(
            String::from_utf8_lossy(&l.data),
            "a=T,f=100,i=1;iVBORw0KGgo="
        );
        assert_eq!(l.ends, vec![false]);
        if bytewise {
            assert!(l.chunks >= 20, "streamed in pieces");
        }
        drop(l);
        assert_eq!(t.placements().len(), 1);
        let p = t.placements()[0];
        assert_eq!((p.image_id, p.line, p.col, p.cols, p.rows), (1, 0, 2, 2, 1));
        // Nothing was printed.
        assert_eq!(text(&t, 0), "ab");
    }
}

#[test]
fn iterm_payload_streamed() {
    for bytewise in [false, true] {
        let mut t = term(20, 5);
        let log = with_handler(&mut t, vec![place(7, 3, 2, true)]);
        feed(&mut t, "\r\nxy");
        if bytewise {
            for b in ITERM.bytes() {
                t.advance(&[b]);
            }
        } else {
            feed(&mut t, ITERM);
        }
        let l = log.lock().unwrap();
        assert_eq!(
            l.begins,
            vec![(GraphicsProtocol::Iterm2, (2, 1), false, vec![])]
        );
        assert_eq!(
            String::from_utf8_lossy(&l.data),
            "File=inline=1;size=8:iVBORw0KGgo="
        );
        assert_eq!(l.ends, vec![false]);
        drop(l);
        let p = t.placements()[0];
        assert_eq!((p.image_id, p.line, p.col, p.cols, p.rows), (7, 1, 2, 3, 2));
        // The cursor moved to the image's last row, past its right edge.
        assert_eq!(cursor(&t), (5, 2));
        assert!(events(&mut t).is_empty());
    }
}

#[test]
fn sixel_payload_streamed() {
    let mut t = term(20, 5);
    let log = with_handler(&mut t, vec![]);
    feed(&mut t, "\x1bP0;1;0q\"1;1;2;2#0~~\x1b\\");
    let l = log.lock().unwrap();
    assert_eq!(
        l.begins,
        vec![(GraphicsProtocol::Sixel, (0, 0), false, vec![0, 1, 0])]
    );
    assert_eq!(String::from_utf8_lossy(&l.data), "\"1;1;2;2#0~~");
    assert_eq!(l.ends, vec![false]);
}

#[test]
fn graphics_abort_and_no_handler() {
    let mut t = term(20, 5);
    let log = with_handler(&mut t, vec![place(1, 1, 1, false)]);
    feed(&mut t, "\x1b_Ga=T;abc\x18x");
    assert_eq!(log.lock().unwrap().ends, vec![true]);
    assert!(t.placements().is_empty());
    assert_eq!(text(&t, 0), "x");
    // Other APC strings do not reach the handler.
    feed(&mut t, "\x1b_Hello\x1b\\");
    assert_eq!(log.lock().unwrap().begins.len(), 1);
    // Non-image OSC 1337 does not either.
    feed(&mut t, "\x1b]1337;SetUserVar=a=Yg==\x07");
    assert_eq!(log.lock().unwrap().begins.len(), 1);

    // Without a handler payloads vanish.
    let mut t = term(20, 5);
    feed(&mut t, KITTY);
    feed(&mut t, ITERM);
    feed(&mut t, "\x1bPq#0~~\x1b\\ok");
    assert!(t.placements().is_empty());
    assert_eq!(text(&t, 0), "ok");
    assert!(events(&mut t).is_empty());
}

#[test]
fn graphics_commands() {
    let mut t = term(20, 5);
    let _log = with_handler(
        &mut t,
        vec![
            GraphicsCommand::PlaceAt {
                image_id: 2,
                placement_id: 5,
                col: 3,
                line: 4,
                cols: 1,
                rows: 1,
                z: -1,
            },
            GraphicsCommand::Reply(b"\x1b_Gi=1;OK\x1b\\".to_vec()),
        ],
    );
    assert_eq!(ask(&mut t, KITTY), "\x1b_Gi=1;OK\x1b\\");
    let p = t.placements()[0];
    assert_eq!(
        (p.image_id, p.placement_id, p.line, p.col, p.z),
        (2, 5, 4, 3, -1)
    );
    // The same ids replace the placement.
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 1);
    t.apply_graphics(place(3, 1, 1, false));
    assert_eq!(t.placements().len(), 2);
    assert_eq!(t.placements()[0].z, -1, "lowest z first");
    t.apply_graphics(GraphicsCommand::Delete(DeleteTarget::Image(2)));
    assert_eq!(t.placements().len(), 1);
    t.apply_graphics(GraphicsCommand::Delete(DeleteTarget::All));
    assert!(t.placements().is_empty());
}

#[test]
fn placements_scroll_with_text() {
    let mut t = term_with(10, 4, |c| c.scrollback = 3);
    feed(&mut t, "\x1b[3;1H");
    t.apply_graphics(place(1, 2, 2, false));
    assert_eq!(t.placements()[0].line, 2);
    let vis: Vec<i64> = t.visible_placements().map(|(y, _)| y).collect();
    assert_eq!(vis, [2]);
    feed(&mut t, "\x1b[4;1H\n");
    assert_eq!(t.placements()[0].line, 2, "anchored to its absolute line");
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [1]
    );
    feed(&mut t, "\n\n");
    // Top row above the viewport, bottom row still visible.
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [-1]
    );
    feed(&mut t, "\n");
    assert_eq!(t.visible_placements().count(), 0);
    assert_eq!(t.placements().len(), 1, "kept in scrollback");
    // Visible again when the view scrolls back.
    t.scroll_display(Scroll::Delta(2));
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [0]
    );
    t.scroll_display(Scroll::Bottom);
    // Evicted with the last of its history rows.
    feed(&mut t, "\n\n");
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\n");
    assert!(t.placements().is_empty());
}

#[test]
fn placements_evicted_by_history_changes() {
    let mut t = term(10, 2);
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\n\n\n");
    assert_eq!(t.placements().len(), 1);
    t.set_scrollback(1);
    assert!(t.placements().is_empty());

    let mut t = term(10, 2);
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\n\n\n");
    t.clear_history();
    assert!(t.placements().is_empty());

    // Region scrolls move placements inside the region, and drop the ones
    // pushed out of it.
    let mut t = term(10, 5);
    feed(&mut t, "\x1b[3;1H");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2;5r\x1b[S");
    assert_eq!(t.placements()[0].line, 1);
    feed(&mut t, "\x1b[S");
    assert!(t.placements().is_empty());
}

#[test]
fn region_scrolls_cut_rows_off_placements() {
    let rows = |t: &Terminal| {
        let p = t.placements()[0];
        (p.line, p.rows, p.clip_top, p.clip_bottom)
    };
    // Inside a region: rows pushed above its top are cut, the rest stay.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[3;9r\x1b[4;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[2S");
    assert_eq!(rows(&t), (2, 3, 1, 0));
    // Back down: the cut rows stay cut; past the bottom more are cut.
    feed(&mut t, "\x1b[5T");
    assert_eq!(rows(&t), (7, 2, 1, 1));
    feed(&mut t, "\x1b[2T");
    assert!(t.placements().is_empty());

    // On the alternate screen every scroll is a region scroll.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[?1049h\x1b[3;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[10;1H\n\n\n");
    assert_eq!(rows(&t), (0, 3, 1, 0));
    assert_eq!(
        t.visible_placements().map(|(y, _)| y).collect::<Vec<_>>(),
        [0]
    );
    // Line edits shift the same way: DL on the image's first row cuts it.
    feed(&mut t, "\x1b[1;1H\x1b[M");
    assert_eq!(rows(&t), (0, 2, 2, 0));

    // A placement that also covers rows outside the region stays put.
    let mut t = term(10, 10);
    feed(&mut t, "\x1b[2;1H");
    t.apply_graphics(place(1, 1, 4, false));
    feed(&mut t, "\x1b[3;9r\x1b[3S\x1b[2T");
    assert_eq!(rows(&t), (1, 4, 0, 0));
}

#[test]
fn placements_and_erase_display() {
    // ED 2 moves rows with text into scrollback, images on them included.
    let mut t = term(10, 3);
    feed(&mut t, "text");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2J");
    assert_eq!(t.history_len(), 1);
    assert_eq!(t.placements().len(), 1);
    assert_eq!(t.visible_placements().count(), 0);
    // ED 3 drops them with the scrollback.
    feed(&mut t, "\x1b[3J");
    assert_eq!(t.history_len(), 0);
    assert!(t.placements().is_empty());

    // An image on a blank part of the screen is just cleared by ED 2.
    let mut t = term(10, 3);
    feed(&mut t, "text\r\n");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[2J");
    assert!(t.placements().is_empty());

    // ED 0 and ED 1 erase text only: images go with ED 2 and ED 3.
    let mut t = term(10, 4);
    for y in 0..4 {
        feed(&mut t, &format!("\x1b[{};1H", y + 1));
        t.apply_graphics(place(y + 1, 1, 1, false));
    }
    feed(&mut t, "\x1b[3;1H\x1b[J\x1b[1;1H\x1b[1J");
    assert_eq!(t.placements().len(), 4);

    // Scrolling a region that starts at the top renumbers the rows below
    // it; an image there stays on its row.
    let mut t = term(10, 4);
    feed(&mut t, "\x1b[4;1H");
    t.apply_graphics(place(1, 1, 1, false));
    feed(&mut t, "\x1b[1;2r\x1b[2;1H\n\n");
    assert_eq!(
        t.visible_placements()
            .map(|(row, _)| row)
            .collect::<Vec<_>>(),
        [3]
    );
}

#[test]
fn placements_per_screen() {
    let mut t = term(10, 3);
    let log = with_handler(&mut t, vec![place(1, 1, 1, false)]);
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\x1b[?1049h");
    assert!(t.placements().is_empty());
    feed(&mut t, KITTY);
    feed(&mut t, KITTY);
    assert_eq!(t.placements().len(), 2);
    assert!(
        log.lock().unwrap().begins[1].2,
        "context says alternate screen"
    );
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(t.placements().len(), 1);
    feed(&mut t, "\x1b[?1049h");
    assert!(
        t.placements().is_empty(),
        "?1049 clears the alternate screen"
    );
}

#[test]
fn placements_follow_reflow() {
    let mut t = term(10, 4);
    feed(&mut t, "abcdefghijkl\r\n");
    t.apply_graphics(place(1, 1, 1, false));
    assert_eq!(t.placements()[0].line, 2);
    t.resize(5, 4);
    // "abcdefghijkl" now takes three rows.
    assert_eq!(t.line_of_abs(t.placements()[0].line), 3);
    t.resize(20, 4);
    assert_eq!(t.line_of_abs(t.placements()[0].line), 1);
}

// ----- damage -------------------------------------------------------------

#[test]
fn damage_tracking() {
    let mut t = term(10, 5);
    assert_eq!(damaged_rows(&t), None, "everything is new");
    t.reset_damage();
    assert_eq!(damaged_rows(&t), Some(vec![0]), "the cursor row");
    feed(&mut t, "\x1b[3;1H");
    assert_eq!(
        damaged_rows(&t),
        Some(vec![0, 2]),
        "old and new cursor rows"
    );
    t.reset_damage();
    feed(&mut t, "x\x1b[5;1Hy\x1b[4;1H");
    assert_eq!(damaged_rows(&t), Some(vec![2, 3, 4]));
    t.reset_damage();
    assert_eq!(damaged_rows(&t), Some(vec![3]));
    // Scrolling damages everything.
    feed(&mut t, "\x1b[5;1H\n");
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    feed(&mut t, "\x1b[2J");
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    t.mark_fully_damaged();
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    t.scroll_display(Scroll::Delta(1));
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    // Scrolled back by 1: screen line y is drawn at viewport row y + 1.
    // The previous cursor row (screen line 4) is below the viewport now.
    feed(&mut t, "\x1b[2;1Hz");
    assert_eq!(damaged_rows(&t), Some(vec![2]));
    t.reset_damage();
    t.resize(12, 5);
    assert_eq!(damaged_rows(&t), None);
    t.reset_damage();
    feed(&mut t, "\x1b]4;1;#000000\x07");
    assert_eq!(damaged_rows(&t), None, "colour changes redraw everything");
}

// ----- synchronized output --------------------------------------------------

#[test]
fn synchronized_output() {
    let mut t = term_with(10, 3, |c| c.sync_timeout = Duration::from_millis(500));
    let now = std::time::Instant::now();
    assert!(!t.sync_pending(now));
    assert_eq!(t.sync_deadline(), None);
    feed(&mut t, "\x1b[?2026h");
    assert!(t.mode().contains(TermMode::SYNC_UPDATE));
    assert_eq!(ask(&mut t, "\x1b[?2026$p"), "\x1b[?2026;1$y");
    let deadline = t.sync_deadline().unwrap();
    assert!(t.sync_pending(deadline - Duration::from_millis(1)));
    feed(&mut t, "text\x1b[?2026l");
    assert_eq!(events(&mut t), vec![Event::SyncEnded]);
    assert!(!t.sync_pending(deadline - Duration::from_millis(1)));
    assert_eq!(t.sync_deadline(), None);
    assert!(!t.mode().contains(TermMode::SYNC_UPDATE));
    assert_eq!(ask(&mut t, "\x1b[?2026$p"), "\x1b[?2026;2$y");
    // Ending again does nothing.
    feed(&mut t, "\x1b[?2026l");
    assert!(events(&mut t).is_empty());

    // Timing out.
    feed(&mut t, "\x1b[?2026h");
    let deadline = t.sync_deadline().unwrap();
    let start = deadline - Duration::from_millis(500);
    assert!(t.sync_pending(start));
    assert!(events(&mut t).is_empty());
    assert!(!t.sync_pending(deadline));
    assert_eq!(events(&mut t), vec![Event::SyncEnded]);
    assert!(!t.mode().contains(TermMode::SYNC_UPDATE));
    assert!(!t.sync_pending(deadline + Duration::from_secs(1)));
    assert!(events(&mut t).is_empty());
    // RIS ends it too.
    feed(&mut t, "\x1b[?2026h\x1bc");
    assert_eq!(t.sync_deadline(), None);
}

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

// ----- selection and links ----------------------------------------------------

#[test]
fn selection_across_a_soft_wrap_has_no_newline() {
    let mut t = term(10, 4);
    feed(&mut t, "0123456789abcde\r\n");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(1, 9), Side::Right);
    assert_eq!(t.selection_to_string().unwrap(), "0123456789abcde");
    // A row filled exactly, then CRLF, is a hard line end.
    let mut t = term(10, 4);
    feed(&mut t, "0123456789\r\nabc");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(1, 9), Side::Right);
    assert_eq!(t.selection_to_string().unwrap(), "0123456789\nabc");
}

#[test]
fn selection_follows_its_text_into_scrollback() {
    let mut t = term(10, 3);
    feed(&mut t, "hello\r\nworld\r\n");
    t.start_selection(SelectionKind::Simple, Point::new(0, 0), Side::Left);
    t.update_selection(Point::new(0, 4), Side::Right);
    feed(&mut t, "x\r\ny\r\nz\r\n");
    assert_eq!(t.selection_to_string().as_deref(), Some("hello"));
}

#[test]
fn detected_urls_keep_query_and_balanced_parens() {
    let mut t = term(40, 3);
    feed(&mut t, "see https://example.com/a?b=c&d=e now");
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://example.com/a?b=c&d=e");
    // A markdown link: the closing paren of the link is not part of it.
    let mut t = term(60, 3);
    feed(&mut t, "[docs](https://en.wikipedia.org/wiki/Foo_(bar)).");
    let l = t.link_at(Point::new(0, 10)).unwrap();
    assert_eq!(l.uri, "https://en.wikipedia.org/wiki/Foo_(bar)");
}

// ----- prompt on a width change -------------------------------------------

/// The first row of a two-row prompt as starship draws it: pills on the
/// left, a clock right-aligned so the row is exactly `cols` wide.
fn prompt_pills(cols: usize) -> String {
    let (left, right) = ("NyX ~/nyx main", "@ 10:49");
    format!("{left}{}\x1b[2m{right}\x1b[0m", " ".repeat(cols - left.len() - right.len()))
}

fn prompt_pills_text(cols: usize) -> String {
    let (left, right) = ("NyX ~/nyx main", "@ 10:49");
    format!("{left}{}{right}", " ".repeat(cols - left.len() - right.len()))
}

/// zsh drawing the prompt at `cols`: precmd's marks (`marks`), then the
/// prompt with its leading blank row, the pill row and "❯ ".
fn zsh_prompt(cols: usize, marks: &str) -> String {
    format!("{marks}\r\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m ", prompt_pills(cols))
}

/// zsh on SIGWINCH at that prompt, as captured from zsh 5.9 with starship:
/// back up the two rows the prompt took above the cursor when it drew it,
/// erase below and draw it again for `cols`, with the line typed so far.
fn zsh_redraw(cols: usize, typed: &str) -> String {
    format!("\r\r\x1b[A\x1b[A\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m {typed}", prompt_pills(cols))
}

const ZSH_MARKS: &str = "\x1b]133;D;0\x07\x1b]133;A\x07";

/// With the shell at a marked prompt, a width change clears the prompt and
/// keeps the cursor as many rows below its start as it was, so the shell's
/// redraw lands on the prompt's first row: the clock stays on the pill row
/// at the right edge, "❯" right below it, no blank rows are added and the
/// lines above are as they were. Several width changes before one redraw
/// (a window dragged) do the same.
#[test]
fn width_change_at_a_marked_prompt_leaves_one_clean_prompt() {
    let mut t = term(60, 8);
    feed(&mut t, "out 1\r\nout 2\r\n");
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "novelty");
    assert_eq!(screen(&t)[..5], ["out 1", "out 2", "", prompt_pills_text(60).as_str(), "❯ novelty"]);
    let check = |t: &Terminal, cols: usize| {
        let mut want = vec!["out 1".to_string(), "out 2".into(), String::new(), prompt_pills_text(cols), "❯ novelty".into()];
        want.resize(8, String::new());
        assert_eq!(screen(t), want, "at {cols} columns");
        assert_eq!(cursor(t), (9, 4), "at {cols} columns");
        assert_eq!(t.history_len(), 0, "at {cols} columns");
        assert_eq!(t.row(2).unwrap().mark(), SemanticMark::PromptStart);
    };
    for cols in [40, 70, 25, 60] {
        t.resize(cols, 8);
        // Cleared, the cursor two rows below the prompt's start.
        assert_eq!(screen(&t)[..3], ["out 1", "out 2", ""]);
        assert!(screen(&t)[3..].iter().all(String::is_empty), "{:?}", screen(&t));
        assert_eq!(cursor(&t), (0, 4));
        feed(&mut t, &zsh_redraw(cols, "novelty"));
        check(&t, cols);
    }
    // Quick changes in a row, one redraw at the end.
    t.resize(30, 8);
    t.resize(45, 8);
    t.resize(26, 8);
    t.resize(50, 8);
    feed(&mut t, &zsh_redraw(50, "novelty"));
    check(&t, 50);
}

/// The prompt at the top of an empty screen, and at the bottom of a full
/// one: no row of scrollback is lost and nothing scrolls.
#[test]
fn width_change_at_a_marked_prompt_at_the_top_or_bottom() {
    let mut t = term(60, 6);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    t.resize(40, 6);
    feed(&mut t, &zsh_redraw(40, ""));
    assert_eq!(screen(&t), ["", prompt_pills_text(40).as_str(), "❯", "", "", ""]);
    assert_eq!(cursor(&t), (2, 2));
    assert_eq!(t.history_len(), 0);

    let mut t = term(60, 6);
    for i in 0..20 {
        feed(&mut t, &format!("output line {i}\r\n"));
    }
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    let history = t.history_len();
    let before: Vec<String> = (-(history as i32)..3).map(|y| text(&t, y)).collect();
    for cols in [40, 80, 33] {
        t.resize(cols, 6);
        feed(&mut t, &zsh_redraw(cols, "ls"));
        assert_eq!(t.history_len(), history, "at {cols} columns");
        let after: Vec<String> = (-(history as i32)..3).map(|y| text(&t, y)).collect();
        assert_eq!(after, before, "at {cols} columns");
        assert_eq!(screen(&t)[3..], ["", prompt_pills_text(cols).as_str(), "❯ ls"]);
        assert_eq!(cursor(&t), (4, 5));
    }
}

/// Without a prompt start mark (no shell integration, or a shell that only
/// marks commands), with `redraw=0`, and while a command runs, rows are
/// rewrapped as before: the old prompt's clock goes to a row of its own.
#[test]
fn width_change_without_a_prompt_mark_rewraps_as_before() {
    for marks in ["", "\x1b]133;D;0\x07", "\x1b]133;A;redraw=0\x07"] {
        let mut t = term(60, 8);
        feed(&mut t, "out 1\r\n");
        feed(&mut t, &zsh_prompt(60, marks));
        feed(&mut t, "novelty");
        t.resize(40, 8);
        let pills = prompt_pills_text(60);
        assert_eq!(screen(&t)[..5], ["out 1", "", pills[..40].trim_end(), pills[40..].trim_end(), "❯ novelty"], "{marks:?}");
        assert_eq!(cursor(&t), (9, 4));
        // zsh's redraw backs up two rows, one too few: a blank row is left.
        feed(&mut t, &zsh_redraw(40, "novelty"));
        assert_eq!(screen(&t)[..5], ["out 1", "", "", prompt_pills_text(40).as_str(), "❯ novelty"], "{marks:?}");
    }

    // A command runs: its output start is the nearest mark, nothing is cleared.
    let mut t = term(60, 8);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "make\r\n\x1b]133;C\x07building\r\n");
    t.resize(40, 8);
    let pills = prompt_pills_text(60);
    // The prompt is finished: its clock stays at the right edge.
    assert_eq!(screen(&t)[..4], ["", prompt_pills_text(40).as_str(), "❯ make", "building"]);
    assert_eq!(cursor(&t), (0, 4));

    // A full-screen program on the alternate screen: the main screen is
    // rewrapped as before.
    let mut t = term(60, 8);
    feed(&mut t, &zsh_prompt(60, ZSH_MARKS));
    feed(&mut t, "\x1b[?1049h");
    t.resize(40, 8);
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(screen(&t)[..4], ["", pills[..40].trim_end(), pills[40..].trim_end(), "❯"]);
}

/// `redraw=last`: only the prompt's last line is cleared; the rows before
/// it are rewrapped.
#[test]
fn width_change_with_redraw_last_clears_only_the_last_line() {
    let mut t = term(20, 6);
    feed(&mut t, "\x1b]133;A;redraw=last\x07top line\r\n$ ");
    feed(&mut t, &"x".repeat(25));
    assert_eq!(screen(&t)[..3], ["top line", &format!("$ {}", "x".repeat(18)), "xxxxxxx"]);
    assert_eq!(cursor(&t), (7, 2));
    t.resize(10, 6);
    assert_eq!(screen(&t)[..3], ["top line", "", ""]);
    assert_eq!(cursor(&t), (0, 2));
    assert_eq!(t.row(0).unwrap().mark(), SemanticMark::PromptStart);
}

// ----- finished prompts on a width change ---------------------------------

/// starship's first prompt line: pills on coloured backgrounds, a fill of
/// default blanks and a dimmed right part ending at the last column (or one
/// blank between the parts when they do not fit side by side).
const PILLS_LEFT: &str = "\x1b[48;5;1m NyX \x1b[48;5;4m ~/workspaces/nyx \x1b[48;5;2m main \x1b[0m";
const PILLS_LEFT_TEXT: &str = " NyX  ~/workspaces/nyx  main ";
const PILLS_RIGHT: &str = "\x1b[2mtook 3s @ 14:21\x1b[0m";
const PILLS_RIGHT_TEXT: &str = "took 3s @ 14:21";

fn pill_gap(cols: usize) -> usize {
    let used = PILLS_LEFT_TEXT.len() + PILLS_RIGHT_TEXT.len();
    if used < cols { cols - used } else { 1 }
}

fn starship_pills(cols: usize) -> String {
    format!("{PILLS_LEFT}{}{PILLS_RIGHT}", " ".repeat(pill_gap(cols)))
}

/// The rows the pill line takes at `cols`, as `text` shows them.
fn starship_pills_rows(cols: usize) -> Vec<String> {
    let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(cols)));
    let chars: Vec<char> = line.chars().collect();
    chars
        .chunks(cols)
        .map(|c| c.iter().collect::<String>().trim_end().to_string())
        .collect()
}

/// precmd's marks, then the prompt as starship draws it with `add_newline`.
fn starship_prompt(cols: usize) -> String {
    format!("{ZSH_MARKS}\r\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m ", starship_pills(cols))
}

/// zsh's redraw of the prompt it is at, on SIGWINCH, after drawing it at
/// `drawn` columns: back up the rows it took above the cursor then.
fn starship_redraw(drawn: usize, cols: usize, typed: &str) -> String {
    let up = "\x1b[A".repeat(starship_pills_rows(drawn).len() + 1);
    format!("\r\r{up}\x1b[0m\x1b[J\r\n{}\r\n\x1b[1m❯\x1b[0m {typed}", starship_pills(cols))
}

/// Runs `cmd` at the prompt: Enter, preexec's mark, the output lines.
fn run_command(cmd: &str, output: usize) -> String {
    let mut s = format!("{cmd}\r\n\x1b]133;C\x07");
    for k in 0..output {
        s.push_str(&format!("{cmd} output {k}\r\n"));
    }
    s
}

/// Text of every row, history included, trailing blank rows dropped.
fn all_rows(t: &Terminal) -> Vec<String> {
    let mut rows: Vec<String> = (-(t.history_len() as i32)..t.lines() as i32)
        .map(|y| text(t, y))
        .collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    rows
}

/// Cells and wrap flags of every row, history included.
fn grid_snapshot(t: &Terminal) -> Vec<(Vec<nyx_vt::Cell>, bool)> {
    (-(t.history_len() as i32)..t.lines() as i32)
        .map(|y| {
            let row = t.row(y).unwrap();
            (row.cells().to_vec(), row.is_wrapped())
        })
        .collect()
}

const STARSHIP_COMMANDS: [(&str, usize); 4] = [("ls", 2), ("true", 0), ("make", 3), ("pwd", 1)];

/// Four finished prompts with their output, and the prompt the shell is at.
fn starship_session(cols: usize) -> Terminal {
    let mut t = term_with(cols, 10, |c| c.scrollback = 1000);
    for (cmd, output) in STARSHIP_COMMANDS {
        feed(&mut t, &starship_prompt(cols));
        feed(&mut t, &run_command(cmd, output));
    }
    feed(&mut t, &starship_prompt(cols));
    feed(&mut t, "vi");
    t
}

/// What the session shows at `cols` once the shell redrew its prompt.
fn starship_session_rows(cols: usize) -> Vec<String> {
    let mut want = Vec::new();
    let pills = starship_pills_rows(cols);
    for (cmd, output) in STARSHIP_COMMANDS {
        want.push(String::new());
        want.extend(pills.iter().cloned());
        want.push(format!("❯ {cmd}"));
        for k in 0..output {
            want.push(format!("{cmd} output {k}"));
        }
    }
    want.push(String::new());
    want.extend(pills);
    want.push("❯ vi".into());
    want
}

/// Finished prompts in scrollback and on the screen keep their right part
/// at the right edge as the width changes, with no row added or lost when
/// the parts fit side by side; too narrow for that, one blank stays between
/// them and the line wraps as usual. Styles are kept, and going back to the
/// first width gives the very same rows.
#[test]
fn width_change_keeps_finished_prompts_aligned_to_the_right_edge() {
    let mut t = starship_session(120);
    assert_eq!(all_rows(&t), starship_session_rows(120));
    assert!(t.history_len() > 0);
    let before = grid_snapshot(&t);
    let at = cursor(&t);
    let first_pills = t.row(-(t.history_len() as i32) + 1).unwrap().cells().to_vec();
    let (left, right) = (PILLS_LEFT_TEXT.len(), PILLS_RIGHT_TEXT.len());
    let mut drawn = 120;
    for widths in [&[80, 120][..], &[160, 120], &[40, 80, 160, 120]] {
        for &cols in widths {
            t.resize(cols, 10);
            feed(&mut t, &starship_redraw(drawn, cols, "vi"));
            drawn = cols;
            assert_eq!(all_rows(&t), starship_session_rows(cols), "at {cols} columns");
            assert_wide_consistent(&t);
            if left + 1 + right <= cols {
                // The oldest prompt, in scrollback: left part, blanks, right part.
                let cells = t.row(-(t.history_len() as i32) + 1).unwrap().cells();
                assert_eq!(cells[..left], first_pills[..left], "at {cols} columns");
                assert_eq!(cells[cols - right..], first_pills[120 - right..], "at {cols} columns");
                assert!(cells[left..cols - right].iter().all(|c| *c == nyx_vt::Cell::BLANK));
            }
        }
        if widths.len() == 2 {
            assert!(grid_snapshot(&t) == before, "after {widths:?}");
            assert_eq!(cursor(&t), at);
        }
    }
}

/// An empty command line (Enter, ^C) finishes the prompt too: the shell
/// sends only its next precmd's marks.
#[test]
fn width_change_keeps_a_prompt_left_by_an_empty_command_aligned() {
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &run_command("ls", 1));
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, "\r\n");
    feed(&mut t, &starship_prompt(120));
    t.resize(80, 10);
    feed(&mut t, &starship_redraw(120, 80, ""));
    let pills = &starship_pills_rows(80)[0];
    assert_eq!(screen(&t)[..9], ["", pills.as_str(), "❯ ls", "ls output 0", "", pills, "❯", "", pills]);
}

/// Output padded with blanks up to the last column is a command's, not a
/// prompt's: it rewraps as before. So do prompts without marks, and those
/// of a shell that sends no command start (its prompt's end is unknown).
#[test]
fn width_change_rewraps_padded_lines_that_are_no_finished_prompt() {
    let padded = format!("name{}size", " ".repeat(112));
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &format!("ls\r\n\x1b]133;C\x07{padded}\r\n"));
    feed(&mut t, &starship_prompt(120));
    t.resize(80, 10);
    let rows = screen(&t);
    assert_eq!(rows[3], padded[..80].trim_end());
    assert_eq!(rows[4], padded[80..]);

    let unmarked = |marks: &str| {
        let mut t = term(120, 10);
        for _ in 0..2 {
            feed(&mut t, &format!("{marks}\r\n{}\r\n❯ ls\r\nout\r\n", starship_pills(120)));
        }
        t.resize(80, 10);
        let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(120)));
        assert_eq!(all_rows(&t)[1..5], [line[..80].trim_end(), &line[80..], "❯ ls", "out"], "{marks:?}");
    };
    unmarked("");

    // A shell that marks its prompts but no command start: only the
    // prompt's first line is known, and it keeps its right part at the edge.
    let mut t = term(120, 10);
    for _ in 0..2 {
        feed(&mut t, &format!("\x1b]133;D;0\x07\x1b]133;A\x07\r\n{}\r\n❯ ls\r\n{padded}\r\n", starship_pills(120)));
    }
    t.resize(80, 10);
    assert_eq!(all_rows(&t)[1..5], [starship_pills_rows(80)[0].as_str(), "❯ ls", padded[..80].trim_end(), &padded[80..]]);
}

/// A shell that has run no command yet (a new one, Return on empty lines)
/// has sent no command start: its finished prompts are known all the same.
#[test]
fn width_change_keeps_the_prompts_of_a_shell_that_ran_nothing_aligned() {
    let mut t = term(120, 12);
    for _ in 0..3 {
        feed(&mut t, &starship_prompt(120));
        feed(&mut t, "\r\n");
    }
    feed(&mut t, &starship_prompt(120));
    // The prompt the shell is at is cleared for zsh to draw again; the
    // three above it are the terminal's to keep.
    let before = all_rows(&t)[..9].to_vec();
    for cols in [80, 160] {
        t.resize(cols, 12);
        let rows = all_rows(&t);
        let pills = starship_pills_rows(cols)[0].clone();
        let block = [String::new(), pills, "❯".to_string()];
        assert_eq!(rows[..9], [block.clone(), block.clone(), block].concat(), "{cols}");
    }
    t.resize(120, 12);
    assert_eq!(all_rows(&t)[..9], before);
}

/// The alternate screen is not reflowed: a full-screen program's rows are
/// cut as before, and its marks do not touch the main screen's prompts.
#[test]
fn width_change_leaves_the_alternate_screen_as_before() {
    let mut t = term(120, 10);
    feed(&mut t, &starship_prompt(120));
    feed(&mut t, &run_command("vim", 0));
    feed(&mut t, "\x1b[?1049h\x1b[H");
    feed(&mut t, &format!("\x1b]133;A\x07{}\r\n\x1b]133;C\x07", starship_pills(120)));
    t.resize(80, 10);
    let line = format!("{PILLS_LEFT_TEXT}{}{PILLS_RIGHT_TEXT}", " ".repeat(pill_gap(120)));
    assert_eq!(text(&t, 0), line[..80].trim_end());
    feed(&mut t, "\x1b[?1049l");
    assert_eq!(screen(&t)[..3], ["", starship_pills_rows(80)[0].as_str(), "❯ vim"]);
}

/// Wide characters on both sides of the gap stay whole; going back to the
/// first width gives the same rows.
#[test]
fn width_change_keeps_wide_characters_next_to_the_gap() {
    let left = "\x1b[48;5;4m ~/中文 \x1b[0m";
    let right = "時 14:21";
    // " ~/中文 " and "時 14:21" are 8 cells each.
    let line = |cols: usize| format!("{left}{}{right}", " ".repeat(cols - 16));
    let mut t = term(60, 8);
    feed(&mut t, &format!("{ZSH_MARKS}{}\r\n❯ ls\r\n\x1b]133;C\x07out\r\n", line(60)));
    feed(&mut t, &format!("{ZSH_MARKS}{}\r\n❯ ", line(60)));
    let before = grid_snapshot(&t);
    t.resize(30, 8);
    feed(&mut t, &format!("\r\r\x1b[A\x1b[0m\x1b[J{}\r\n❯ ", line(30)));
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), format!(" ~/中文 {}時 14:21", " ".repeat(14)));
    assert!(t.row(0).unwrap().cells()[22].flags.contains(Flags::WIDE));
    // Too narrow: one blank, then "時" goes to the next row whole.
    t.resize(10, 8);
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), " ~/中文");
    assert_eq!(text(&t, 1), "時 14:21");
    t.resize(9, 8);
    assert_wide_consistent(&t);
    assert_eq!(text(&t, 0), " ~/中文");
    assert_eq!(text(&t, 1), "時 14:21");
    t.resize(60, 8);
    feed(&mut t, &format!("\r\r\x1b[A\x1b[0m\x1b[J{}\r\n❯ ", line(60)));
    assert_eq!(grid_snapshot(&t), before);
}
