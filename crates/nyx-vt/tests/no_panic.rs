//! Seeded robustness tests: random, mostly hostile byte streams must never
//! panic, under every configuration, however the input is split; and the
//! way input is split must never change the result.

use std::time::{Duration, Instant};

use nyx_vt::{
    Config, DeleteTarget, Flags, GraphicsCommand, GraphicsContext, GraphicsHandler,
    GraphicsProtocol, Point, Quirks, Scroll, SelectionKind, Side, Terminal,
};

// ----- randomness -------------------------------------------------------

struct Rng {
    state: u64,
    /// Generate zero-width characters (see `random_splits_with_marks`).
    marks: bool,
}

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            marks: true,
        }
    }

    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

// ----- input generation ---------------------------------------------------

fn number(rng: &mut Rng) -> String {
    match rng.below(10) {
        0 => String::new(),
        1 => "0".into(),
        2 => "65535".into(),
        3 => "65536".into(),
        4 => "99999999999999999999".into(),
        5 => format!("{}", rng.below(5000)),
        _ => format!("{}", rng.below(30)),
    }
}

fn params(rng: &mut Rng) -> String {
    let n = if rng.chance(5) {
        40 + rng.below(40)
    } else {
        rng.below(5)
    };
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push(if rng.chance(20) { ':' } else { ';' });
        }
        s.push_str(&number(rng));
    }
    s
}

fn utf8_garbage(rng: &mut Rng, out: &mut Vec<u8>) {
    let pieces: &[&[u8]] = &[
        b"\x80",
        b"\xbf",
        b"\xc0\xaf",
        b"\xc1\xbf",
        b"\xe0\x80\x80",
        b"\xe0\x9f\xbf",
        b"\xed\xa0\x80",
        b"\xed\xbf\xbf",
        b"\xf0\x80\x80\x80",
        b"\xf4\x90\x80\x80",
        b"\xf5\x80",
        b"\xff",
        b"\xfe",
        b"\xc3",
        b"\xe2\x82",
        b"\xf0\x9f\x98",
        b"\xc2\x9b",
        b"\xc2\x9d",
        b"\xc2\x90",
        b"\xc2\x9f",
        b"\xc2\x9c",
        b"\xc2\x84",
        b"\xc2\x85",
        b"\xc2\x8d",
        b"\xc2\x98",
        b"\xc2\x9e",
        b"\xc2\x9a",
    ];
    out.extend_from_slice(rng.pick(pieces));
}

fn text_char(rng: &mut Rng) -> char {
    let ranges: &[(u32, u32)] = &[
        (0x20, 0x7e),
        (0xa0, 0x2ff),
        (0x300, 0x36f),   // combining marks
        (0x1100, 0x115f), // wide Hangul jamo
        (0x200b, 0x200f), // zero-width
        (0x2500, 0x257f),
        (0x3000, 0x30ff), // wide CJK punctuation, kana
        (0x4e00, 0x4e80),
        (0xfe00, 0xfe0f), // variation selectors
        (0xff00, 0xff60),
        (0x1f300, 0x1f64f), // emoji
        (0x1f1e6, 0x1f1ff), // regional indicators
        (0xe0000, 0xe007f), // tags
        (0x10fff0, 0x10ffff),
    ];
    let (lo, hi) = *rng.pick(ranges);
    let c = char::from_u32(lo + rng.below((hi - lo + 1) as usize) as u32).unwrap_or('?');
    if !rng.marks && nyx_vt::unicode::width(c) == 0 {
        'm'
    } else {
        c
    }
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=";

fn terminator(rng: &mut Rng, out: &mut Vec<u8>) {
    match rng.below(8) {
        0 => out.push(0x07),
        1 => out.push(0x18),
        2 => out.push(0x1a),
        3 => out.extend_from_slice(b"\xc2\x9c"),
        4 => out.push(0x1b),
        5 => {}
        _ => out.extend_from_slice(b"\x1b\\"),
    }
}

fn fragment(rng: &mut Rng, out: &mut Vec<u8>) {
    match rng.below(24) {
        0..=3 => {
            let n = 1 + rng.below(40);
            for _ in 0..n {
                let c = if rng.chance(60) {
                    (b'a' + rng.below(26) as u8) as char
                } else {
                    text_char(rng)
                };
                out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
        4 => utf8_garbage(rng, out),
        5 => out.push(rng.below(0x20) as u8),
        6 => out.push(0x80 + rng.below(0x20) as u8),
        7 | 8 => {
            // CSI with any private marker, intermediates and final.
            out.extend_from_slice(if rng.chance(90) {
                b"\x1b["
            } else {
                b"\xc2\x9b"
            });
            if rng.chance(40) {
                out.push(*rng.pick(b"?>=<!"));
            }
            out.extend_from_slice(params(rng).as_bytes());
            if rng.chance(15) {
                out.push(*rng.pick(b" !\"#$%&'*+"));
            }
            if rng.chance(3) {
                out.push(rng.below(0x20) as u8);
            }
            out.push(*rng.pick(b"@ABCDEFGHIJKLMPSTXZ`abcdefghlmnpqrstuxyJK"));
        }
        9 => {
            let modes = [
                "1", "5", "6", "7", "12", "25", "47", "66", "1000", "1002", "1003", "1004", "1005",
                "1006", "1015", "1016", "1047", "1048", "1049", "2004", "2026", "2048", "4", "20",
            ];
            let m = rng.pick(&modes);
            let hl = if rng.chance(50) { "h" } else { "l" };
            let p = if m.len() <= 2 && (m == &"4" || m == &"20") {
                ""
            } else {
                "?"
            };
            out.extend_from_slice(format!("\x1b[{p}{m}{hl}").as_bytes());
        }
        10 => {
            let finals = b"78DEHMNOZc=>no\\";
            out.push(0x1b);
            if rng.chance(30) {
                out.push(*rng.pick(b"#()*+ %"));
            }
            out.push(*rng.pick(finals));
        }
        11 | 12 => {
            // OSC.
            out.extend_from_slice(if rng.chance(90) {
                b"\x1b]"
            } else {
                b"\xc2\x9d"
            });
            let num = rng.pick(&[
                "0",
                "1",
                "2",
                "4",
                "7",
                "8",
                "9",
                "10",
                "11",
                "12",
                "52",
                "104",
                "110",
                "111",
                "112",
                "133",
                "777",
                "1337",
                "",
                "x",
                "99999999999",
            ]);
            out.extend_from_slice(num.as_bytes());
            out.push(b';');
            let body: &str = rng.pick(&[
                "title",
                "",
                "1;?",
                "1;#ff0000;2;?",
                "300;?",
                "rgb:1/2/3",
                "?;?;?",
                "file://h/a%20b",
                "file://h",
                "id=1;http://x/",
                ";",
                "c;?",
                "c;aGVsbG8=",
                "p;!!",
                "A",
                "B",
                "C",
                "D;1",
                "D;x",
                "notify;t;b",
                "4;1;50",
                "CurrentDir=/tmp",
                "File=inline=1:AAAA",
                "SetUserVar=a=b",
            ]);
            out.extend_from_slice(body.as_bytes());
            if rng.chance(5) {
                utf8_garbage(rng, out);
            }
            terminator(rng, out);
        }
        13 => {
            // DCS: requests, sixel, unknown.
            out.extend_from_slice(if rng.chance(90) {
                b"\x1bP"
            } else {
                b"\xc2\x90"
            });
            let head: &str = rng.pick(&["$q", "+q", "0;1;0q", "q", "1$t", "", "1000p"]);
            out.extend_from_slice(head.as_bytes());
            let body: &str = rng.pick(&[
                "m",
                "r",
                " q",
                "\"q",
                "\"p",
                "x",
                "544e;436f;524742",
                "zz",
                "#0;2;1;2;3#0~~-!20~$",
            ]);
            out.extend_from_slice(body.as_bytes());
            terminator(rng, out);
        }
        14 => {
            // Kitty graphics.
            out.extend_from_slice(if rng.chance(90) {
                b"\x1b_G"
            } else {
                b"\xc2\x9fG"
            });
            out.extend_from_slice(b"a=T,f=100,i=");
            out.extend_from_slice(number(rng).as_bytes());
            out.push(b';');
            for _ in 0..rng.below(300) {
                out.push(*rng.pick(B64));
            }
            terminator(rng, out);
        }
        15 => {
            // iTerm2 image.
            out.extend_from_slice(b"\x1b]1337;");
            out.extend_from_slice(rng.pick(&[
                &b"File="[..],
                b"MultipartFile=",
                b"FilePart=",
                b"Fil",
                b"SetUserVar=nyx_status_a=",
                b"SetUserVar==",
                b"SetUserVar=\xff\x1b=",
            ]));
            out.extend_from_slice(b"inline=1:");
            for _ in 0..rng.below(300) {
                out.push(*rng.pick(B64));
            }
            terminator(rng, out);
        }
        16 => {
            // SOS, PM, other APC.
            out.extend_from_slice(rng.pick(&[
                &b"\x1bX"[..],
                b"\x1b^",
                b"\x1b_x",
                b"\xc2\x98",
                b"\xc2\x9e",
            ]));
            out.extend_from_slice(b"ignored \x1b[31m stuff");
            terminator(rng, out);
        }
        17 => {
            // A very long string.
            let n = 1000 + rng.below(30_000);
            out.extend_from_slice(rng.pick(&[
                &b"\x1b]2;"[..],
                b"\x1b]8;;http://",
                b"\x1bP$q",
                b"\x1b_G",
                b"\x1b]1337;File=:",
                b"\x1b[",
                b"",
            ]));
            for i in 0..n {
                out.push(if rng.chance(1) {
                    b';'
                } else {
                    b'0' + (i % 10) as u8
                });
            }
            terminator(rng, out);
        }
        18 => {
            out.extend_from_slice(b"\x1b[");
            out.extend_from_slice(rng.pick(&[
                &b"38:2::1:2:3"[..],
                b"38;5",
                b"48;2;1",
                b"58:5",
                b"4:3",
                b"38:2:1:2:3:4:5:6:7",
                b"1;2;3;4;5;7;8;9;21;53",
                b"0",
            ]));
            out.push(b'm');
        }
        19 => {
            // Line traffic that scrolls.
            for _ in 0..rng.below(8) {
                out.extend_from_slice(rng.pick(&[
                    &b"\r\n"[..],
                    b"\n",
                    b"\x1bD",
                    b"\x1bM",
                    b"\x1bE",
                    b"\x0b",
                    b"\t",
                ]));
            }
        }
        20 => {
            let r = format!("\x1b[{};{}r", rng.below(30), rng.below(30));
            out.extend_from_slice(r.as_bytes());
        }
        21 => out.extend_from_slice(rng.pick(&[
            &b"\x1b[2J"[..],
            b"\x1b[3J",
            b"\x1b[1J",
            b"\x1b[J",
            b"\x1b[?J",
            b"\x1b#8",
            b"\x1b[!p",
            b"\x1bc",
        ])),
        22 => {
            // Repeat of a wide or narrow char, bounded.
            let c = text_char(rng);
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            out.extend_from_slice(format!("\x1b[{}b", rng.below(500)).as_bytes());
        }
        _ => out.push(if rng.marks {
            rng.below(256)
        } else {
            rng.below(128)
        } as u8),
    }
}

fn soup(rng: &mut Rng, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 64);
    while out.len() < len {
        fragment(rng, &mut out);
    }
    out
}

// ----- graphics handler -----------------------------------------------------

/// Answers every payload with commands derived from its length, including
/// placements far outside the screen.
struct Chaos {
    seed: u64,
    len: usize,
}

impl GraphicsHandler for Chaos {
    fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext) {
        assert!(ctx.cols >= 1 && ctx.lines >= 1);
        assert!(ctx.cursor.0 < ctx.cols && ctx.cursor.1 < ctx.lines);
        self.seed = self.seed.wrapping_add(protocol as u64 + 1);
        self.len = 0;
    }

    fn data(&mut self, chunk: &[u8]) {
        self.len += chunk.len();
    }

    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        if aborted {
            return;
        }
        let mut rng = Rng::new(self.seed ^ self.len as u64);
        for _ in 0..rng.below(3) + 1 {
            let image_id = rng.below(4) as u32;
            let cmd = match rng.below(6) {
                0 | 1 => GraphicsCommand::Place {
                    image_id,
                    placement_id: rng.below(3) as u32,
                    cols: rng.below(100) as u16,
                    rows: rng.below(40) as u16,
                    offset_px: (rng.below(100) as u16, 0),
                    z: rng.below(5) as i32 - 2,
                    move_cursor: rng.chance(50),
                },
                2 => GraphicsCommand::PlaceAt {
                    image_id,
                    placement_id: rng.below(3) as u32,
                    col: rng.below(70000) as u16,
                    line: rng.below(70000) as u16,
                    cols: u16::MAX,
                    rows: u16::MAX,
                    z: i32::MIN,
                },
                3 => {
                    let (c, l) = (rng.below(100) as u16, rng.below(100) as u16);
                    GraphicsCommand::Delete(*rng.pick(&[
                        DeleteTarget::All,
                        DeleteTarget::Image(image_id),
                        DeleteTarget::Placement {
                            image_id,
                            placement_id: 1,
                        },
                        DeleteTarget::AtCell(c, l),
                        DeleteTarget::Row(u16::MAX),
                        DeleteTarget::Column(3),
                        DeleteTarget::ZIndex(0),
                    ]))
                }
                4 => GraphicsCommand::Reply(b"\x1b_Gi=1;OK\x1b\\".to_vec()),
                _ => GraphicsCommand::Reply(Vec::new()),
            };
            out.push(cmd);
        }
    }
}

// ----- exercising the read side ----------------------------------------------

fn exercise(t: &mut Terminal, rng: &mut Rng, now: Instant) {
    let (cols, lines) = (t.cols(), t.lines());
    let c = t.cursor();
    assert!(
        c.col < cols && c.line < lines,
        "cursor {c:?} outside {cols}x{lines}"
    );
    assert!(t.display_offset() <= t.history_len());
    let hist = t.history_len() as i32;
    for line in -hist..lines as i32 {
        let row = t.row(line).expect("row in range");
        assert_eq!(row.cells().len(), cols);
        for (x, cell) in row.cells().iter().enumerate() {
            let _ = row.extra(cell);
            let _ = row.zerowidth(x);
            let _ = cell.flags.contains(Flags::WIDE_SPACER);
        }
        let _ = row.content_len();
        let _ = row.mark();
    }
    assert!(t.row(-hist - 1).is_none());
    assert!(t.row(lines as i32).is_none());
    for y in 0..lines {
        assert_eq!(t.viewport_row(y).cells().len(), cols);
    }
    if let nyx_vt::Damage::Rows(rows) = t.damage() {
        for y in rows {
            assert!(y < lines);
        }
    }
    for (y, p) in t.visible_placements() {
        assert!(y < lines as i64 && y + i64::from(p.rows.max(1)) > 0);
    }
    let _ = t.placements().len();
    let _ = t.semantic_marks();
    for _ in 0..3 {
        let p = Point::new(
            rng.below(lines + hist as usize + 4) as i32 - hist - 2,
            rng.below(cols + 2),
        );
        if let Some(l) = t.link_at(p) {
            assert!(!l.uri.is_empty());
            assert!(l.start <= l.end);
        }
        let _ = t.cell(p);
        let _ = t.cell_extra(p);
    }
    if rng.chance(30) {
        let kind = *rng.pick(&[
            SelectionKind::Simple,
            SelectionKind::Block,
            SelectionKind::Semantic,
            SelectionKind::Lines,
        ]);
        let side = |r: &mut Rng| {
            if r.chance(50) {
                Side::Left
            } else {
                Side::Right
            }
        };
        let a = Point::new(
            rng.below(lines + hist as usize + 2) as i32 - hist - 1,
            rng.below(cols + 2),
        );
        let s = side(rng);
        t.start_selection(kind, a, s);
        let b = Point::new(
            rng.below(lines + hist as usize + 2) as i32 - hist - 1,
            rng.below(cols + 2),
        );
        let s = side(rng);
        t.update_selection(b, s);
    }
    if let Some(r) = t.selection_range() {
        assert!(r.start.line <= r.end.line);
        let _ = t.selection_to_string();
    }
    let _ = t.title();
    let _ = t.cwd();
    let _ = t.keyboard_flags();
    let _ = t.mode();
    let _ = t.sync_deadline();
    let _ = t.sync_pending(now);
    let _ = t.take_replies();
    let _ = t.drain_events().count();
    if rng.chance(50) {
        t.reset_damage();
    }
}

const SIZES: &[(usize, usize)] = &[
    (1, 1),
    (1, 7),
    (9, 1),
    (2, 2),
    (3, 5),
    (10, 4),
    (17, 6),
    (40, 12),
    (80, 24),
    (0, 0),
];

fn configs() -> Vec<Config> {
    let all = Quirks {
        index_keeps_pending_wrap: true,
        last_column_write_clears_wrap: true,
        drop_stray_c1_bytes: true,
        delete_lines_at_top_saves_history: true,
        clear_screen_always_saves_a_row: true,
        cursor_motion_ignores_margins: true,
        resize_lines_first: true,
        ignore_c1_controls: true,
        restore_keeps_origin_mode: true,
        cbt_needs_tab_stop: true,
        origin_reset_keeps_cursor: true,
        locking_shift_is_global: true,
        edits_keep_wide_halves: true,
        per_codepoint_width: true,
        mouse_reset_keeps_other_modes: true,
        edits_keep_cursor: true,
        tab_wraps_at_margin: true,
        alt_screen_keeps_own_cursor: true,
        rep_after_controls: true,
    };
    let mut quirky = Config {
        quirks: all,
        kitty_keyboard: true,
        allow_clipboard_read: true,
        scrollback: 50,
        ..Config::default()
    };
    quirky.max_string_len = 4096;
    vec![
        Config::default(),
        Config {
            scrollback: 3,
            kitty_keyboard: true,
            ..Config::default()
        },
        quirky,
        Config {
            scrollback: 0,
            max_string_len: 16,
            ..Config::default()
        },
    ]
}

fn run(seed: u64, config: Config, graphics: bool, steps: usize) {
    let mut rng = Rng::new(seed);
    let (c, l) = *rng.pick(SIZES);
    let mut t = Terminal::new(c, l, config);
    t.set_cell_size_px(rng.below(30) as u16, rng.below(30) as u16);
    if graphics {
        t.set_graphics_handler(Some(Box::new(Chaos { seed, len: 0 })));
    }
    let start = Instant::now();
    for step in 0..steps {
        let len = 32 + rng.below(400);
        let input = soup(&mut rng, len);
        match rng.below(4) {
            0 => t.advance(&input),
            1 => {
                for b in &input {
                    t.advance(std::slice::from_ref(b));
                }
            }
            _ => {
                let mut rest = &input[..];
                while !rest.is_empty() {
                    let k = 1 + rng.below(rest.len().min(64));
                    t.advance(&rest[..k]);
                    rest = &rest[k..];
                }
            }
        }
        if rng.chance(15) {
            let (c, l) = *rng.pick(SIZES);
            t.resize(c, l);
        }
        if rng.chance(10) {
            t.scroll_display(*rng.pick(&[
                Scroll::Delta(3),
                Scroll::Delta(-1),
                Scroll::PageUp,
                Scroll::PageDown,
                Scroll::Top,
                Scroll::Bottom,
            ]));
        }
        if rng.chance(3) {
            t.set_scrollback(rng.below(20));
        }
        if rng.chance(3) {
            t.clear_history();
        }
        let now = start + Duration::from_millis(step as u64 * 40);
        exercise(&mut t, &mut rng, now);
    }
    // Shrinking to nothing and growing back after all that.
    t.resize(1, 1);
    exercise(&mut t, &mut rng, Instant::now());
    t.resize(80, 24);
    exercise(&mut t, &mut rng, Instant::now());
}

#[test]
fn soup_default_config() {
    for seed in 0..400 {
        run(seed, Config::default(), false, 100);
    }
}

#[test]
fn soup_all_configs_with_graphics() {
    for (i, config) in configs().into_iter().enumerate() {
        for seed in 0..150 {
            run(
                1000 * (i as u64 + 1) + seed,
                config.clone(),
                seed % 3 != 0,
                50,
            );
        }
    }
}

#[test]
fn pathological_inputs() {
    let long_params = format!("\x1b[{}m", "1;".repeat(10_000));
    let huge_numbers = format!(
        "\x1b[{}H\x1b[{}@\x1b[{}L\x1b[{}P",
        "9".repeat(1000),
        "9".repeat(50),
        "65535",
        "65535"
    );
    let deep_osc = format!("\x1b]{}\x07", ";".repeat(100_000));
    let marks = format!("a{}", "\u{301}".repeat(10_000));
    let wide_flood = "\u{4e2d}".repeat(5000);
    let flood_lines = "x\n".repeat(20_000);
    let inputs: Vec<Vec<u8>> = vec![
        long_params.into_bytes(),
        huge_numbers.into_bytes(),
        deep_osc.into_bytes(),
        marks.into_bytes(),
        wide_flood.into_bytes(),
        flood_lines.into_bytes(),
        vec![0x1b; 10_000],
        vec![0xff; 10_000],
        vec![0x9b; 10_000],
        "\u{9b}".repeat(5000).into_bytes(),
        b"\x1b[65535b".to_vec(),
        b"\x1b[1;1r\x1b[2;1r\x1b[0;0r\x1b[65535;65535r\x1b[5;3r".to_vec(),
        b"\x1b[?6h\x1b[65535;65535H\x1b[65535A\x1b[65535B\x1b[65535C\x1b[65535D\x1b[65535E\x1b[65535F\x1b[65535Z\x1b[65535I".to_vec(),
        b"\x1b[>65535u\x1b[=65535;65535u\x1b[<65535u\x1b[22t\x1b[23t\x1b[23t".to_vec(),
    ];
    for config in configs() {
        for &(c, l) in SIZES {
            for input in &inputs {
                let mut t = Terminal::new(c, l, config.clone());
                t.set_graphics_handler(Some(Box::new(Chaos { seed: 1, len: 0 })));
                t.advance(input);
                let mut rng = Rng::new(c as u64 * 31 + l as u64);
                exercise(&mut t, &mut rng, Instant::now());
            }
        }
    }
}

/// A flood of user variables between two drains stays bounded.
#[test]
fn user_var_flood_is_bounded() {
    let mut t = Terminal::new(10, 4, Config::default());
    let mut input = Vec::new();
    for i in 0..5000 {
        input.extend_from_slice(format!("\x1b]1337;SetUserVar=v{i}=aGk=\x07").as_bytes());
        input.extend_from_slice(b"\x1b]1337;SetUserVar=same=aGk=\x07");
    }
    let big = "A".repeat(nyx_vt::USER_VAR_VALUE_MAX * 2);
    input.extend_from_slice(format!("\x1b]1337;SetUserVar=big={big}\x07").as_bytes());
    let long_name = "n".repeat(10_000);
    input.extend_from_slice(format!("\x1b]1337;SetUserVar={long_name}=aGk=\x07").as_bytes());
    t.advance(&input);
    let events: Vec<_> = t.drain_events().collect();
    assert!(events.len() <= nyx_vt::USER_VAR_PENDING_MAX);
    assert!(events.iter().all(|e| match e {
        nyx_vt::Event::UserVar { name, value } => {
            name.len() <= nyx_vt::USER_VAR_NAME_MAX && value.len() <= nyx_vt::USER_VAR_VALUE_MAX
        }
        _ => false,
    }));
}

// ----- split invariance -------------------------------------------------------

/// A cell as (char, fg bits, bg bits, flags, side data).
type CellSnap = (char, u32, u32, u16, Option<nyx_vt::CellExtra>);

#[derive(PartialEq, Debug)]
struct Snapshot {
    /// Cells, wrap flag and mark of every row, history included.
    rows: Vec<(Vec<CellSnap>, bool, nyx_vt::SemanticMark)>,
    cursor: nyx_vt::CursorState,
    mode: nyx_vt::TermMode,
    title: Option<String>,
    cwd: Option<String>,
    flags: u8,
    history: usize,
    placements: Vec<nyx_vt::Placement>,
    replies: Vec<u8>,
    events: Vec<nyx_vt::Event>,
}

fn snapshot(t: &mut Terminal) -> Snapshot {
    let hist = t.history_len() as i32;
    let rows = (-hist..t.lines() as i32)
        .map(|line| {
            let row = t.row(line).unwrap();
            let cells = row
                .cells()
                .iter()
                .map(|c| {
                    (
                        c.ch,
                        c.fg.to_bits(),
                        c.bg.to_bits(),
                        c.flags.0,
                        row.extra(c).cloned(),
                    )
                })
                .collect();
            (cells, row.is_wrapped(), row.mark())
        })
        .collect();
    Snapshot {
        rows,
        cursor: t.cursor(),
        mode: t.mode(),
        title: t.title().map(str::to_string),
        cwd: t.cwd().map(str::to_string),
        flags: t.keyboard_flags(),
        history: t.history_len(),
        placements: t.placements().to_vec(),
        replies: t.take_replies(),
        events: t.drain_events().collect(),
    }
}

/// Places one image per payload; the snapshot compares placements.
struct Placer;

impl GraphicsHandler for Placer {
    fn begin(&mut self, _: GraphicsProtocol, _: &GraphicsContext) {}
    fn data(&mut self, _: &[u8]) {}
    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        if !aborted {
            out.push(GraphicsCommand::Place {
                image_id: 1,
                placement_id: 0,
                cols: 2,
                rows: 2,
                offset_px: (0, 0),
                z: 0,
                move_cursor: true,
            });
        }
    }
}

fn new_term(config: &Config) -> Terminal {
    let mut t = Terminal::new(7, 4, config.clone());
    t.set_graphics_handler(Some(Box::new(Placer)));
    t
}

const TRICKY: &[&[u8]] = &[
    b"\x1b]2;split title\x1b\\after",
    b"\x1b]2;bel title\x07after",
    b"\x1b]0;a\x1b]2;b\x1b\\c",
    b"\x1b]8;id=9;http://example.com/x\x1b\\link\x1b]8;;\x1b\\ tail",
    b"\x1b]4;1;?\x1b\\\x1b]10;?\x07\x1b]4;2;#123456\x1b\\",
    b"\x1b]52;c;aGVsbG8gd29ybGQ=\x1b\\",
    b"\x1b]133;A\x1b\\$ \x1b]133;B\x07ls\r\n\x1b]133;D;3\x1b\\",
    b"\x1bP$qm\x1b\\\x1bP$q\"q\x1b\\\x1bP+q544e\x1b\\",
    b"\x1bPq#0;2;0;0;0#0~~~\x1b\\x",
    b"\x1b_Ga=T,f=100;iVBORw0KGgo=\x1b\\img",
    b"\x1b]1337;File=inline=1:iVBORw0KGgo=\x07img",
    b"\x1b]1337;CurrentDir=/tmp/x\x1b\\",
    b"\x1b]1337;SetUserVar=nyx_status_x=aGkKdGhlcmU=\x07\x1b]1337;SetUserVar=nyx_status_x=\x1b\\",
    b"\x1b]2;cancelled\x18text\x1b]2;sub\x1amore",
    b"\x1b[38;2;10;20;30;48:5:100;4:3mcolour\x1b[0m",
    b"\x1b[12;34;56;78;90;100;110;120;130;140;150;160;170;180;190;200;210m.",
    b"\x1b[3;5r\x1b[?6h\x1b[2;3H\x1b[6n\x1b[?6l\x1b[r",
    b"\x1b[>1u\x1b[=6;2u\x1b[?u\x1b[<u",
    "h\u{e9}llo \u{4e2d}\u{6587} \u{1F600}\u{301} e\u{301}\u{302}".as_bytes(),
    "\u{9b}2C\u{9d}2;c1\x07\u{85}x\u{84}y".as_bytes(),
    b"\xe2\x82\xac\xe2\x82x\xf0\x9f\x98\x80\xf0\x9f\x98\xc0\xaf\xed\xa0\x80\xf4\x90\x80\x80z",
    b"\x80\x9b\x85\xc2\xff abc",
    "abcdefg\u{4e2d}\u{301}hijk\u{4e2d}\u{4e2d}\u{4e2d}\u{4e2d}lmn".as_bytes(),
    b"abcdefgh\x1b[4h\x1b[1;2HXY\x1b[4l\x1b[2@\x1b[3P\x1b[2X",
    b"\x1b#8\x1b[2;2H\x1b[1J\x1b[3;3H\x1b[0J",
    b"\x1b(0lqqk\x1b(B\x1b)0\x0eabc\x0fabc",
    b"line1\r\nline2\r\nline3\r\nline4\r\nline5\r\nline6\x1b[2J\x1b[3J",
    b"\x1b[?1049hALT\x1b[?1049lmain",
    b"\x1b[?2026hsync\x1b[?2026l",
    b"x\x1b[5bz\x1b[3b",
    b"\x1bXsos \x1b[31m\x1b\\\x1b^pm\x1b\\\x1b_other\x1b\\ok",
];

#[test]
fn split_points_do_not_change_the_result() {
    let quirky = configs().remove(2);
    for config in [
        Config {
            kitty_keyboard: true,
            ..Config::default()
        },
        quirky,
    ] {
        for input in TRICKY {
            let mut whole = new_term(&config);
            whole.advance(input);
            let expect = snapshot(&mut whole);
            // Split once at every point.
            for k in 1..input.len() {
                let mut t = new_term(&config);
                t.advance(&input[..k]);
                t.advance(&input[k..]);
                assert_eq!(
                    snapshot(&mut t),
                    expect,
                    "input {:?} split at {k}",
                    String::from_utf8_lossy(input)
                );
            }
            // Byte by byte.
            let mut t = new_term(&config);
            for b in input.iter() {
                t.advance(std::slice::from_ref(b));
            }
            assert_eq!(
                snapshot(&mut t),
                expect,
                "input {:?} byte by byte",
                String::from_utf8_lossy(input)
            );
            // With empty pieces in between.
            let mut t = new_term(&config);
            for b in input.iter() {
                t.advance(&[]);
                t.advance(std::slice::from_ref(b));
            }
            assert_eq!(snapshot(&mut t), expect);
        }
    }
}

fn random_splits(seeds: std::ops::Range<u64>, marks: bool) {
    let config = Config {
        kitty_keyboard: true,
        ..Config::default()
    };
    for seed in seeds {
        let mut rng = Rng::new(seed + 77);
        rng.marks = marks;
        let input = soup(&mut rng, 2000);
        let mut whole = new_term(&config);
        whole.advance(&input);
        let expect = snapshot(&mut whole);
        let mut t = new_term(&config);
        let mut rest = &input[..];
        while !rest.is_empty() {
            let k = 1 + rng.below(rest.len().min(17));
            t.advance(&rest[..k]);
            rest = &rest[k..];
        }
        assert_eq!(snapshot(&mut t), expect, "seed {seed}");
    }
}

#[test]
fn random_splits_of_soup_do_not_change_the_result() {
    random_splits(0..200, false);
}

// Zero-width marks right after a write to the last column must attach to
// that character however the input is split.
#[test]
fn random_splits_with_marks() {
    random_splits(0..200, true);
}

#[test]
fn split_dependent_mark_after_pending_wrap() {
    let input: &[u8] = b"\x9c\x1bN\x1b]1337;File=\x1b\xc2\x90q\x1b]1337;FilePart=\x07k\x95\x8ct\xb8\xadb\xe2\x80\x8e";
    let config = Config::default();
    let mut whole = new_term(&config);
    whole.advance(input);
    let mut split = new_term(&config);
    split.advance(&input[..37]);
    split.advance(&input[37..]);
    assert_eq!(snapshot(&mut split), snapshot(&mut whole));
}
