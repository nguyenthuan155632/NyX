//! Differential tests: nyx-vt against the unmodified crates.io
//! alacritty_terminal 0.26.0.
//!
//! Everything both engines model is compared cell by cell (character,
//! zero-width characters, colours, the attribute flags both track, wide
//! character layout, soft-wrap flags, underline colour, hyperlinks) over
//! the whole scrollback and screen, plus the cursor, cursor shape, modes,
//! titles, bells, clipboard stores and reply bytes.
//!
//! Where nyx-vt deliberately follows xterm instead of alacritty, the nyx
//! side runs with the matching `Quirks` switch (see `common::alacritty_quirks`)
//! or the case is excluded below with a comment naming the specification.

mod common;

use common::{Pair, Rng, random_splits};

/// Feed `input` whole, byte at a time and split at every position; each
/// must match alacritty fed the same input whole.
fn check_all_splits(name: &str, input: &[u8], cols: usize, lines: usize) {
    let mut whole = Pair::new(cols, lines);
    whole.feed(input);
    whole.assert_same(&format!(
        "[{name}] whole: {:?}",
        String::from_utf8_lossy(input)
    ));

    let mut bytewise = Pair::new(cols, lines);
    let splits: Vec<usize> = (1..input.len()).collect();
    bytewise.feed_split(input, &splits, &[]);
    bytewise.assert_same(&format!("[{name}] byte at a time"));

    for k in 1..input.len() {
        let mut p = Pair::new(cols, lines);
        p.feed_split(input, &[k], &[]);
        if let Some(d) = p.diff() {
            panic!(
                "[{name}] split at {k}: {:?}\n{d}",
                String::from_utf8_lossy(input)
            );
        }
    }
}

// ----- benchmark files ------------------------------------------------------

fn bench_file(name: &str) -> Option<Vec<u8>> {
    let dir = std::env::var_os("NYX_BENCH_DATA")?;
    let path = std::path::Path::new(&dir).join(format!("{name}.txt"));
    let data = std::fs::read(&path).ok()?;
    // Debug builds are slow; the whole files run in release.
    let limit = if cfg!(debug_assertions) {
        256 << 10
    } else {
        usize::MAX
    };
    Some(data[..data.len().min(limit)].to_vec())
}

fn run_bench_file(name: &str) {
    let Some(data) = bench_file(name) else {
        eprintln!("skipping {name}: set NYX_BENCH_DATA to the benchmark data directory");
        return;
    };
    for &(cols, lines) in &[(94, 29), (211, 53)] {
        let mut rng = Rng(0x5eed ^ data.len() as u64 ^ cols as u64);
        let mut p = Pair::with_scrollback(cols, lines, 10_000);
        // Random chunk sizes on the nyx side, 64 KiB on the alacritty side;
        // compare every few megabytes.
        let mut pos = 0;
        let mut next_check = 4 << 20;
        while pos < data.len() {
            let mut end = (pos + 1 + rng.below(1 << 17)).min(data.len());
            // Chunk ends are alacritty split points too (see below).
            while end < data.len() && data[end - 1] >= 0x80 {
                end += 1;
            }
            let chunk = &data[pos..end];
            let splits = random_splits(&mut rng, chunk.len(), 8);
            // vte 0.15 loses the character after a UTF-8 sequence completed
            // across two `advance` calls (e.g. "\xce" | "\xac x" drops the
            // space), so the alacritty side is only split after ASCII bytes.
            let ala: Vec<usize> = (1..chunk.len())
                .filter(|&i| i % 65536 == 0)
                .map(|i| {
                    (i..chunk.len())
                        .find(|&j| chunk[j - 1] < 0x80)
                        .unwrap_or(chunk.len())
                })
                .filter(|&i| i < chunk.len())
                .collect();
            p.feed_split(chunk, &splits, &ala);
            pos = end;
            if pos >= next_check || pos == data.len() {
                if let Some(d) = p.diff() {
                    panic!("[{name} {cols}x{lines}] after {pos} bytes:\n{d}");
                }
                next_check += 4 << 20;
            }
        }
    }
}

#[test]
fn bench_ascii() {
    run_bench_file("ascii");
}

#[test]
fn bench_color() {
    run_bench_file("color");
}

#[test]
fn bench_unicode() {
    run_bench_file("unicode");
}

#[test]
fn bench_seq() {
    run_bench_file("seq");
}

#[test]
fn bench_cursor() {
    run_bench_file("cursor");
}

// ----- hand-written corpus ---------------------------------------------------

/// Adversarial inputs, each covering one area. Every entry is fed whole,
/// byte at a time and split at every position.
const CORPUS: &[(&str, &[u8])] = &[
    // Text, wrapping and wide characters.
    ("plain", b"hello world\r\nsecond line"),
    ("autowrap", b"0123456789abcdefghijXYZ"),
    ("wrap exact then CR LF", b"0123456789abcdefghij\r\nnext"),
    ("wrap exact then text", b"0123456789abcdefghijK"),
    ("wide", "日本語のテキスト".as_bytes()),
    ("wide at margin", "0123456789abcdefghi日本".as_bytes()),
    ("wide overwrite halves", "日本語\r\x1b[1Cx\x1b[3Gy".as_bytes()),
    ("wide overwrite first", "日本\rab".as_bytes()),
    ("combining", "e\u{301}a\u{308}\u{308}x\u{20dd}".as_bytes()),
    ("combining after wide", "日\u{301}本".as_bytes()),
    ("combining at start", "\u{301}abc".as_bytes()),
    ("combining after wrap", "0123456789abcdefghij\u{301}".as_bytes()),
    ("emoji", "🚀🔥✨ ok".as_bytes()),
    ("zwj", "👩\u{200d}💻".as_bytes()),
    ("invalid utf8", b"a\xff\xfeb\xc3(c\xe2\x82d\xf0\x9f\x98e"),
    ("surrogates", b"\xed\xa0\x80x\xed\xbf\xbf"),
    ("overlong", b"\xc0\xaf\xe0\x80\xaf\xf0\x80\x80\xaf!"),
    ("nowrap", b"\x1b[?7l0123456789abcdefghijKLMNOP\x1b[?7hq"),
    ("nowrap wide", "\x1b[?7l0123456789abcdefghi日本x".as_bytes()),
    ("insert mode", b"abcdef\r\x1b[4hXY\x1b[4lZ"),
    ("insert mode wrap", b"0123456789abcdefghij\r\x1b[4hXY\x1b[4l"),
    // Controls.
    ("bs", b"abc\x08\x08X\x08\x08\x08\x08Y"),
    ("bs at wrap", b"0123456789abcdefghij\x08X"),
    ("cr lf vt ff", b"a\x0bb\x0cc\rd\ne"),
    ("ht", b"a\tb\tc\t\t\t\td"),
    ("ht at margin", b"0123456789abcdefghij\tX"),
    ("bell", b"\x07a\x07"),
    ("nul and del", b"a\x00b\x7fc"),
    // Cursor movement.
    ("cup", b"\x1b[5;10HX\x1b[HY\x1b[;5HZ\x1b[3HW\x1b[999;999HE"),
    ("cuu cud cuf cub", b"\x1b[10;10H\x1b[3AA\x1b[2BB\x1b[4CC\x1b[20DD\x1b[0AE"),
    ("cnl cpl", b"\x1b[5;5H\x1b[2EA\x1b[3FB"),
    ("cha hpa vpa", b"\x1b[7GA\x1b[3`B\x1b[4dC\x1b[2aD\x1b[2eE"),
    ("hvp", b"\x1b[2;3fX"),
    ("decsc decrc", b"\x1b[3;4H\x1b[1;31m\x1b7\x1b[H\x1b[0mA\x1b8B"),
    ("scosc scorc", b"\x1b[3;4H\x1b[s\x1b[HA\x1b[uB"),
    ("restore without save", b"\x1b[5;5HA\x1b8B"),
    ("ind ri nel", b"\x1b[5;5H\x1bDA\x1bMB\x1bEC"),
    ("ri at top scrolls", b"top\r\n2\r\n3\x1b[H\x1bMnew"),
    // Erasing.
    ("ed0", b"aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[J"),
    // ED 1 with the cursor on the second line is excluded: alacritty does
    // not clear the first line then (`cursor.line > 1` in clear_screen),
    // while ECMA-48 8.3.39 erases from the start of the page.
    ("ed1", b"aaaaa\r\nbbbbb\r\nccccc\r\ndddd\x1b[3;3H\x1b[1J"),
    ("ed1 first line", b"aaaaa\r\nbbbbb\x1b[1;3H\x1b[1J"),
    ("ed2", b"aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[2Jx"),
    ("ed2 bg", b"aaaaa\x1b[44m\x1b[2J\x1b[0mx"),
    ("ed3", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\x1b[3Jx"),
    ("el", b"abcdefgh\x1b[4G\x1b[K\r\nabcdefgh\x1b[4G\x1b[1K\r\nabcdefgh\x1b[4G\x1b[2K"),
    ("el at wrap", b"0123456789abcdefghij\x1b[K"),
    ("el bg", b"\x1b[41mabc\x1b[42m\x1b[2K"),
    ("ech", b"abcdefgh\x1b[3G\x1b[3X\x1b[99X"),
    ("ich", b"abcdefgh\x1b[3G\x1b[2@\x1b[99@"),
    ("dch", b"abcdefgh\x1b[3G\x1b[2P"),
    // DCH with a count beyond the right margin is compared only up to
    // "everything from the cursor": alacritty then also clears cells left
    // of the cursor (it clears the last `count` cells of the row), while
    // ECMA-48 8.3.26 only removes characters from the active position on.
    ("dch to margin", b"abcdefgh\x1b[3G\x1b[18P"),
    ("il dl", b"1\r\n2\r\n3\r\n4\r\n5\x1b[2;1H\x1b[2L\x1b[4;1H\x1b[1M"),
    ("il dl outside region", b"1\r\n2\r\n3\r\n4\r\n5\x1b[2;3r\x1b[5;1H\x1b[L\x1b[M"),
    ("rep", b"ab\x1b[3bc\x1b[b"),
    ("rep wide", "日\x1b[2b".as_bytes()),
    // Scrolling.
    ("scroll into history", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\n11"),
    ("su sd", b"1\r\n2\r\n3\r\n4\r\n5\x1b[2S\x1b[1T"),
    ("region scroll", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[2;4r\x1b[4;1H\n\n\nX"),
    ("region from top", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[1;3r\x1b[3;1H\n\n\nX\x1b[r"),
    ("region su sd", b"1\r\n2\r\n3\r\n4\r\n5\r\n6\x1b[2;5r\x1b[2S\x1b[3T\x1b[r"),
    ("region invalid", b"\x1b[5;2rX\x1b[3;3rY"),
    ("origin mode", b"\x1b[3;6r\x1b[?6h\x1b[HA\x1b[10;1HB\x1b[?6lC\x1b[r"),
    // Tabs.
    ("tab stops", b"\x1b[3g\x1b[5GH\x1bH\x1b[1G\tX\x1b[0g\x1b[1G\tY"),
    // CBT right after printing in the last column is not compared:
    // alacritty keeps the pending wrap through CBT and then marks the wrong
    // cell as wrapped; xterm clears the wrap state on every cursor motion.
    ("cht cbt", b"\x1b[2IA\x1b[3G\x1b[1ZB\x1b[99IC\x1b[99I\x1b[1GD\x1b[5G\x1b[99ZE"),
    // SGR.
    ("sgr basic", b"\x1b[1mB\x1b[2mD\x1b[3mI\x1b[4mU\x1b[7mR\x1b[8mH\x1b[9mS\x1b[0mN"),
    ("sgr resets", b"\x1b[1;2;3;4;7;8;9mX\x1b[22;23;24;27;28;29mY"),
    ("sgr colors", b"\x1b[31;42mA\x1b[91;102mB\x1b[39;49mC"),
    ("sgr 256", b"\x1b[38;5;196;48;5;21mA\x1b[38:5:46mB"),
    ("sgr truecolor", b"\x1b[38;2;1;2;3;48;2;250;251;252mA\x1b[38:2::9:8:7mB\x1b[38:2:4:5:6mC"),
    // SGR 21 is "doubly underlined" (ECMA-48 8.3.117, xterm); alacritty
    // ignores it, so it is left out here and tested in the unit tests.
    ("sgr underline styles", b"\x1b[4:0mA\x1b[4:1mB\x1b[4:2mC\x1b[4:3mD\x1b[4:4mE\x1b[4:5mF\x1b[24mH"),
    ("sgr underline color", b"\x1b[4;58;2;255;0;0mA\x1b[58:5:9mB\x1b[59mC\x1b[0mD"),
    ("sgr empty", b"\x1b[1;31m\x1b[mX"),
    ("sgr bad extended", b"\x1b[38;5mA\x1b[38;2;1mB\x1b[1mC"),
    // Charsets.
    ("dec graphics", b"\x1b(0lqqk\r\nx  x\r\nmqqj\x1b(Bq"),
    ("so si", b"\x1b)0a\x0eqqq\x0fq"),
    // Modes.
    ("private modes", b"\x1b[?1h\x1b[?25l\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?1004h\x1b[?1007l"),
    ("mouse modes reset", b"\x1b[?1003h\x1b[?1005h\x1b[?1003l\x1b[?1005l"),
    ("keypad", b"\x1b=\x1b>\x1b="),
    ("alt screen", b"main\x1b[?1049halt\x1b[2;2Hzz\x1b[?1049lback"),
    ("alt screen twice", b"m\x1b[?1049h\x1b[?1049ha\x1b[?1049l\x1b[?1049l"),
    ("cursor style", b"\x1b[3 q\x1b[6 q\x1b[0 q\x1b[2 q"),
    // Reports.
    ("dsr", b"\x1b[5n\x1b[3;7H\x1b[6n"),
    ("decrqm", b"\x1b[?1$p\x1b[?7$p\x1b[4$p\x1b[20$p\x1b[?2004$p"),
    ("window ops", b"\x1b[18t\x1b[14t"),
    ("title stack", b"\x1b]2;one\x07\x1b[22t\x1b]2;two\x07\x1b[23t"),
    // `CSI = flags ; mode u` is left to the unit tests: alacritty applies it
    // but keeps reporting the old top of the stack, while the kitty
    // keyboard protocol says it changes the current (top) flags.
    ("kitty keyboard", b"\x1b[?u\x1b[>1u\x1b[?u\x1b[>3u\x1b[?u\x1b[<u\x1b[?u\x1b[<9u\x1b[?u"),
    // OSC.
    ("titles", b"\x1b]0;zero\x07\x1b]2;two\x1b\\\x1b]2;semi;colon\x07"),
    // alacritty answers colour queries through the host after the whole
    // input is processed, so a query is never followed by a change of the
    // same colour within one input here.
    ("osc 4 query", b"\x1b]4;1;?\x07\x1b]4;2;?\x1b\\"),
    ("osc 4 set query", b"\x1b]4;1;rgb:12/34/56\x07\x1b]4;1;?\x1b\\"),
    ("osc 10 11 12", b"\x1b]10;?\x07\x1b]11;#102030\x07\x1b]11;?\x07\x1b]10;?;?\x07"),
    ("osc 104 110", b"\x1b]4;3;#ffffff\x07\x1b]104;3\x07\x1b]4;3;?\x07\x1b]11;#010203\x07\x1b]111\x07\x1b]11;?\x07"),
    ("osc 8", b"\x1b]8;id=x;https://a.example/;q\x07link\x1b]8;;\x07 plain"),
    ("osc 8 no id", b"\x1b]8;;https://b.example\x1b\\L\x1b]8;;\x1b\\"),
    ("osc 52", b"\x1b]52;c;aGVsbG8=\x07\x1b]52;c;?\x07"),
    ("osc unknown", b"\x1b]999;whatever\x07x"),
    // An OSC string cancelled by CAN/SUB is dropped here (ECMA-48 8.3.6:
    // CAN means the preceding data is in error); alacritty dispatches it.
    // Covered by the unit tests instead.
    // Garbage and unknown sequences.
    ("unknown csi", b"\x1b[?999h\x1b[>5;6zA\x1b[1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20mB"),
    ("csi interrupted", b"\x1b[3\x1b[31mX"),
    ("csi with c0", b"\x1b[2\x0aJ"),
    ("esc garbage", b"\x1b\x1b\x1b[mX\x1b#Y\x1b(Z"),
    ("dcs ignored", b"\x1bP1;2|data\x1b\\X"),
    ("apc pm sos", b"\x1b_hidden\x1b\\\x1b^pm\x1b\\\x1bXsos\x1b\\X"),
    ("can sub", b"\x1b[3\x18X\x1b[4\x1aY"),
    ("decaln", b"\x1b#8"),
];

#[test]
fn corpus() {
    for &(name, input) in CORPUS {
        check_all_splits(name, input, 20, 8);
    }
}

#[test]
fn corpus_tiny_grid() {
    for &(name, input) in CORPUS {
        // These place the cursor on line 2 (or a DCH past the margin) once
        // the grid is this small; see the comments in CORPUS.
        // Scroll margins beyond a tiny screen: see the DECSTBM note in the
        // fuzzer.
        let margins = name.starts_with("region")
            || name.starts_with("origin")
            || name == "il dl outside region";
        if name.starts_with("ed1") || name.starts_with("dch") || margins {
            continue;
        }
        for (cols, lines) in [(1, 1), (2, 1), (3, 2)] {
            let mut p = Pair::new(cols, lines);
            let fed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.feed(input)));
            if fed.is_err() {
                // alacritty_terminal 0.26 indexes past the row on some inputs
                // at one column (grid/mod.rs:439). Only check that nyx-vt
                // survives them.
                eprintln!("[{name}] alacritty panicked at {cols}x{lines}");
                let mut t = nyx_vt::Terminal::new(cols, lines, Default::default());
                t.advance(input);
                continue;
            }
            p.assert_same(&format!("[{name}] at {cols}x{lines}"));
        }
    }
}

// ----- grammar fuzzer --------------------------------------------------------

const WORDS: &[&str] = &[
    "lorem",
    "ipsum",
    "日本",
    "語",
    "é",
    "e\u{301}",
    "🚀",
    "│",
    "ab",
    " ",
    "  ",
    "\t",
    "x",
    "tiếng",
    "한국어",
    "\u{200d}",
    "\u{fe0f}",
];

/// Generator state that keeps the fuzzer away from documented differences.
#[derive(Default)]
struct GenState {
    /// DECOM may be set.
    origin: bool,
    /// Resize runs either print no wide characters or use no erasing
    /// edits. alacritty reflows rows holding the lone wide halves its edits
    /// leave behind (see `Quirks::edits_keep_wide_halves`) in ways that
    /// follow no stated rule, so the two are only combined without resizes.
    narrow_only: bool,
    no_partial_edits: bool,
    /// Resize runs stay on the main screen: alacritty resizes the inactive
    /// screen with its own rules for the cursor that are not modelled.
    no_alt: bool,
    /// The alternate screen may be active (?1049h was the last of the two
    /// generated). ED 3 is not generated then: nyx-vt clears the main
    /// screen's scrollback for it like xterm, while alacritty clears only
    /// the alternate grid's (empty) history.
    alt: bool,
}

/// Move to column `x` (0-based) of the current line without CHA.
fn col_at(x: usize) -> String {
    if x == 0 {
        "\r".into()
    } else {
        format!("\r\x1b[{x}C")
    }
}

fn gen_seq(rng: &mut Rng, out: &mut Vec<u8>, cols: usize, lines: usize, st: &mut GenState) {
    let n = |rng: &mut Rng, max: usize| rng.below(max + 1).to_string();
    let s: String = match rng.below(40) {
        0..=9 => rng.pick(WORDS).to_string(),
        10 => "\r\n".into(),
        11 => "\n".into(),
        12 => "\r".into(),
        13 => format!("\x1b[{};{}H", n(rng, lines + 2), n(rng, cols + 2)),
        14 => {
            // Under DECOM alacritty adds the top margin a second time to
            // every move that keeps one coordinate (CUU, CUD, CNL, CPL, VPA,
            // VPR, CHA, HPA: they go through its absolute `goto` with the
            // current line), so only CUF, CUB and HPR are generated while
            // DECOM may be set.
            let ops: &[&str] = if st.origin {
                &["C", "D", "a"]
            } else {
                &["A", "B", "C", "D", "E", "F", "G", "d", "e", "a", "`"]
            };
            format!("\x1b[{}{}", n(rng, 5), rng.pick(ops))
        }
        15 => {
            // ICH (@) is left to CORPUS: alacritty shifts wide characters
            // apart without repair (see `Quirks::edits_keep_wide_halves`),
            // and later writes over the halves it leaves behind do not
            // follow a rule that can be stated.
            let ops: &[&str] = if st.no_partial_edits {
                &["L", "M", "S", "T", "b", "I", "Z"]
            } else {
                &["J", "K", "X", "P", "L", "M", "S", "T", "b", "I", "Z"]
            };
            let op = *rng.pick(ops);
            let p = n(rng, 3);
            if op == "Z" {
                // See the "cht cbt" corpus entry.
                // CR and CUF rather than CHA, which DECOM would upset (see
                // the cursor moves above).
                format!("{}\x1b[{p}Z", col_at(rng.below(cols)))
            } else if op == "P" && p != "0" && p != "1" {
                // See the "dch to margin" corpus entry: only counts that
                // fit between the cursor and the margin.
                let c = 1 + rng.below(cols);
                format!("{}\x1b[{}P", col_at(c - 1), 1 + rng.below(cols - c + 1))
            } else if op == "J" && p == "3" && st.alt {
                "\x1b[2J".to_string()
            } else if op == "J" && p == "1" && st.origin {
                "\x1b[0J".to_string()
            } else if op == "J" && p == "1" {
                // See the "ed1" corpus entry: keep the cursor off line 2.
                // (CUP clamps to the screen, so only lines that exist.)
                let line = match rng.below(lines.max(2) - 1) {
                    0 => 1,
                    k => k + 2,
                };
                format!("\x1b[{line};{}H\x1b[1J", n(rng, cols))
            } else {
                format!("\x1b[{p}{op}")
            }
        }
        16 => {
            let codes = [
                "0",
                "1",
                "2",
                "3",
                "4",
                "4:3",
                "7",
                "8",
                "9",
                "22",
                "24",
                "27",
                "31",
                "42",
                "93",
                "104",
                "38;5;200",
                "48;2;1;2;3",
                "38:2::4:5:6",
                "58;5;3",
                "59",
                "39",
                "49",
            ];
            let k = 1 + rng.below(3);
            let v: Vec<&str> = (0..k).map(|_| *rng.pick(&codes)).collect();
            format!("\x1b[{}m", v.join(";"))
        }
        17 => {
            // Margins stay on screen: with a bottom margin past the last
            // line alacritty clamps after validating (so "N;N+k" becomes a
            // one-line region), while xterm clamps first and then rejects a
            // region that is not at least two lines.
            let top = 1 + rng.below(lines);
            let bot = (top + rng.below(lines)).min(lines);
            format!("\x1b[{top};{bot}r")
        }
        18 => "\x1b[r".into(),
        19 => {
            let s = *rng.pick(&[
                "\x1b7", "\x1b8", "\x1bD", "\x1bM", "\x1bE", "\x1b[s", "\x1b[u", "\x1bH",
            ]);

            s.to_string()
        }
        20 => {
            let mut m = *rng.pick(&[
                "1", "7", "25", "1000", "1002", "1006", "2004", "1004", "6", "1049", "1007",
            ]);
            if m == "1049" && st.no_alt {
                m = "1007";
            }
            let hl = *rng.pick(&["h", "l"]);
            if m == "6" {
                st.origin = hl == "h";
            }
            if m == "1049" {
                st.alt = hl == "h";
            }
            format!("\x1b[?{m}{hl}")
        }
        // LNM (20) is not generated: alacritty_terminal ignores it for LF,
        // VT and FF, which ECMA-48 7.2.12 / xterm turn into CR LF. Covered
        // by the unit tests.
        // IRM is not generated: when inserted cells push a wide character
        // apart, alacritty shifts the halves without repairing them (a lone
        // spacer or a wide character cut at the margin stays behind), while
        // nyx-vt blanks the broken halves. IRM is covered by CORPUS.
        21 => format!("\x1b[{}m", rng.pick(&["1", "22", "3", "23"])),
        22 => rng
            .pick(&["\x1b(0", "\x1b(B", "\x0e", "\x0f", "\x1b)0"])
            .to_string(),
        23 => format!("\x1b]2;title {}\x07", n(rng, 99)),
        24 => format!("\x1b]8;;http://x/{}\x07", n(rng, 3)),
        25 => "\x1b]8;;\x07".into(),
        // DSR 6 is relative to the margins under DECOM (VT100, xterm) but
        // absolute in alacritty: not generated while DECOM may be set.
        26 => rng
            .pick(if st.origin {
                &[
                    "\x1b[5n",
                    "\x1b[c",
                    "\x1b[>c",
                    "\x1b[18t",
                    "\x1b[?u",
                    "\x1b[?25$p",
                ][..]
            } else {
                &[
                    "\x1b[6n",
                    "\x1b[5n",
                    "\x1b[c",
                    "\x1b[>c",
                    "\x1b[18t",
                    "\x1b[?u",
                    "\x1b[?25$p",
                ][..]
            })
            .to_string(),
        27 => format!("\x1b[{} q", n(rng, 6)),
        28 => "\x1b[3g".into(),
        29 => "\x08".into(),
        30 => "\t".into(),
        31 => "0123456789".repeat(1 + rng.below(4)),
        32 => {
            // Garbage bytes, avoiding C1 code points (see `c1_controls`).
            let mut s: String = (0..1 + rng.below(6)).map(|_| match rng.below(4) {
                0 => 0x1b,
                1 => 0x20 + rng.below(0x60) as u8,
                2 => 0x80 | rng.below(0x80) as u8,
                _ => rng.below(0x20) as u8,
            // CAN/SUB are left out for the same reason as "osc cancelled".
            }).map(|b| if matches!(b, 0x9b | 0x90 | 0x9d | 0x18 | 0x1a) { b'?' } else { b } as char)
            .collect::<String>();
            // A non-ASCII character inside an escape sequence is undefined:
            // vte stays in the escape state and skips such characters,
            // nyx-vt drops the sequence and that one character. Not compared:
            // garbage with an ESC is kept ASCII and never ends in the
            // middle of a sequence.
            // ESC n, o, N and O (LS2, LS3, SS2, SS3) are not compared:
            // alacritty only supports G0 and G1. Nor is RIS (ESC c) here:
            // it resets the title, which nyx-vt reports with
            // `Event::ResetTitle` and alacritty does silently.
            if s.contains('\x1b') {
                s = s
                    .chars()
                    .map(|c| {
                        if c.is_ascii() && !"noNOc".contains(c) {
                            c
                        } else {
                            '?'
                        }
                    })
                    .collect();
                s.push_str("\x1b\\");
            }
            s
        }
        _ => "abcdefghijklmnopqrstuvwxyz"
            .chars()
            .take(1 + rng.below(26))
            .collect(),
    };
    let s = if st.narrow_only {
        s.chars()
            .map(|c| {
                if nyx_vt::unicode::width(c) == 2 {
                    'w'
                } else {
                    c
                }
            })
            .collect()
    } else {
        s
    };
    if s.contains("\x1b[!p") {
        st.origin = false;
    }

    out.extend_from_slice(s.as_bytes());
}

fn fuzz_case(seed: u64, steps: usize, resize: bool) {
    let verbose = std::env::var("FUZZ_VERBOSE").is_ok();
    let mut rng = Rng(seed | 1);
    let (mut cols, mut lines) = (2 + rng.below(30), 1 + rng.below(12));
    let mut p = Pair::with_scrollback(cols, lines, 50);
    p.tolerate_stale_bg = resize;
    let mut log: Vec<String> = Vec::new();
    let mut st = GenState {
        narrow_only: resize && seed.is_multiple_of(2),
        no_partial_edits: resize && seed % 2 == 1,
        no_alt: resize,
        ..GenState::default()
    };
    for _ in 0..steps {
        if resize && rng.chance(3) {
            let old_cols = cols;
            // At least two columns: alacritty_terminal 0.26 can loop
            // forever, allocating, when reflowing wide characters into a
            // single column. Resizes to 1x1 are covered by the no-panic
            // tests instead.
            cols = 2 + rng.below(29);
            lines = 1 + rng.below(12);
            if cols != old_cols {
                // Reflow is compared with the cursor on a fresh line at the
                // bottom. alacritty 0.26 misplaces the cursor when the row
                // it is on gets joined to the row above (it can end up on a
                // new blank row with a pending wrap), so the cursor's own
                // logical line is kept out of reflow here; the unit tests
                // in grid.rs cover it.
                let park = b"\x1b[r\x1b[999;1H\r\n\r\n";
                log.push(format!("{:?}", String::from_utf8_lossy(park)));
                p.feed(park);
            }
            log.push(format!("resize {cols}x{lines}"));
            if std::env::var("FUZZ_TRACE").is_ok() {
                eprintln!("step resize {cols}x{lines}");
            }
            if verbose && p.diff().is_none() {
                eprintln!(
                    "before resize to {cols}x{lines}:\n{}",
                    common::dump(&p.snap_nyx())
                );
            }
            p.resize(cols, lines);
        } else {
            let mut bytes = Vec::new();
            for _ in 0..1 + rng.below(4) {
                gen_seq(&mut rng, &mut bytes, cols, lines, &mut st);
            }
            let mut splits = random_splits(&mut rng, bytes.len(), 3);
            if std::env::var("NOSPLIT").is_ok() {
                splits.clear();
            }
            log.push(format!("{:?}", String::from_utf8_lossy(&bytes)));
            if std::env::var("FUZZ_TRACE").is_ok() {
                eprintln!("step {} {cols}x{lines}", log.last().unwrap());
            }
            if verbose {
                // Feed one character at a time to find the first difference.
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if text.as_bytes() == &bytes[..] {
                    let mut prev = common::dump(&p.snap_nyx());
                    for (i, ch) in text.char_indices() {
                        let mut b = [0u8; 4];
                        p.feed(ch.encode_utf8(&mut b).as_bytes());
                        if let Some(d) = p.diff() {
                            panic!(
                                "first difference at char {i} {ch:?} of {text:?}\nbefore:\n{prev}\n{d}\nnyx:\n{}\nala:\n{}",
                                common::dump(&p.snap_nyx()),
                                common::dump(&p.snap_ala())
                            );
                        }
                        prev = common::dump(&p.snap_nyx());
                    }
                    continue;
                }
            }
            p.feed_split(&bytes, &splits, &[]);
        }
        if let Some(d) = p.diff() {
            let keep = if verbose || std::env::var("FULL_LOG").is_ok() {
                log.len()
            } else {
                12
            };
            let tail: Vec<&String> = log.iter().rev().take(keep).rev().collect();
            panic!(
                "seed {seed:#x}: mismatch after:\n{tail:#?}\n{d}\nnyx:\n{}\nala:\n{}",
                common::dump(&p.snap_nyx()),
                common::dump(&p.snap_ala())
            );
        }
    }
}

#[test]
fn fuzz_no_resize() {
    let cases = if cfg!(debug_assertions) { 100 } else { 1500 };
    for seed in 0..cases {
        fuzz_case(0x1000 + seed, 120, false);
    }
}

#[test]
fn fuzz_with_resize() {
    let cases = if cfg!(debug_assertions) { 100 } else { 1500 };
    for seed in 0..cases {
        let seed = 0x9000_0000 + seed;
        if std::env::var("FUZZ_TRACE").is_ok() {
            eprintln!("seed {seed:#x}");
        }
        if std::env::var("FUZZ_COUNT").is_ok() || REFLOW_DIVERGENCES.contains(&seed) {
            let r = std::panic::catch_unwind(|| fuzz_case(seed, 120, true));
            if let Err(e) = r {
                let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
                // A known divergence may differ, but nyx-vt must not panic.
                assert!(
                    msg.contains("mismatch after"),
                    "seed {seed:#x} panicked: {msg}"
                );
                let kind = msg
                    .lines()
                    .skip_while(|l| !l.starts_with(']'))
                    .nth(1)
                    .unwrap_or("")
                    .to_string();
                let last = msg
                    .lines()
                    .take_while(|l| !l.starts_with(']'))
                    .last()
                    .unwrap_or("")
                    .to_string();
                if !REFLOW_DIVERGENCES.contains(&seed) {
                    eprintln!("FAILED seed {seed:#x}: {kind} after {last}");
                }
            }
            continue;
        }
        fuzz_case(seed, 120, true);
    }
}

/// Resize cases whose reflow differs from alacritty 0.26 for reasons not
/// worth modelling in `Quirks`; each was inspected and falls in one of these
/// classes:
/// - which rows survive the scrollback limit when reflow adds rows to a full
///   history (alacritty truncates after the whole reflow, including rows it
///   later merges);
/// - alacritty joining a row that was not soft-wrapped onto the row above
///   when the row above ends in a blank that carried a wrap flag;
/// - the wrap flag of a row whose wrapped continuation was blank.
///
/// These seeds still run: nyx-vt must not panic on them.
const REFLOW_DIVERGENCES: &[u64] = &[
    0x900000a4, 0x9000014a, 0x9000014b, 0x9000016e, 0x90000192, 0x9000019c, 0x9000021e, 0x90000248,
    0x90000296, 0x900002d8, 0x90000315, 0x900003aa, 0x900003ea, 0x90000428, 0x90000429, 0x9000048a,
    0x9000053a, 0x90000552,
];

#[test]
#[ignore]
fn fuzz_one() {
    let seed =
        u64::from_str_radix(std::env::var("SEED").unwrap().trim_start_matches("0x"), 16).unwrap();
    fuzz_case(seed, 120, std::env::var("RESIZE").is_ok());
}
