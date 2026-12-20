//! The terminal layer of `nyx edit`: what is drawn for narrow windows and
//! control characters on the bars, colouring while typing in a big file,
//! the input decoder on split and broken input, and incremental frames
//! against a full redraw (through nyx-vt's terminal model).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Code, Decoder, Event, Key, Mods, Mouse, MouseKind};
use nyx_edit::view::Screen;

fn editor(name: &str, text: &str, w: usize, h: usize) -> Editor {
    let doc = Doc::from_bytes(PathBuf::from(name), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(w, h);
    ed
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

const BAR: nyx_vt::Color = nyx_vt::Color::rgb(0x1F, 0x22, 0x2B);

struct Term {
    term: nyx_vt::Terminal,
    screen: Screen,
}

impl Term {
    fn new(w: usize, h: usize) -> Term {
        Term { term: nyx_vt::Terminal::new(w, h, nyx_vt::Config::default()), screen: Screen::new("~/src".into()) }
    }
    fn draw(&mut self, ed: &mut Editor) -> Vec<u8> {
        let mut out = Vec::new();
        self.screen.draw(ed, &mut out);
        self.term.advance(&out);
        out
    }
    fn dump(&self) -> Vec<String> {
        (0..self.term.lines())
            .map(|y| {
                self.term
                    .viewport_row(y)
                    .cells()
                    .iter()
                    .map(|c| format!("{}{:?}{:?}{:?}", c.ch, c.fg, c.bg, c.flags))
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    }
    fn row(&self, y: usize) -> String {
        let mut s = String::new();
        for cell in self.term.viewport_row(y).cells() {
            if !cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
                s.push(cell.ch);
            }
        }
        s.trim_end().to_string()
    }
    fn bg(&self, x: usize, y: usize) -> nyx_vt::Color {
        self.term.viewport_row(y).cells()[x].bg
    }
}

// ----- drawing ------------------------------------------------------------------

/// The mouse held down while the text gets shorter from the keyboard, then
/// moved: the selection stays within the text and the status line draws.
#[test]
fn a_drag_after_the_text_got_shorter_stays_in_the_text() {
    let mut ed = editor("a.txt", "hello world\n", 40, 6);
    let mut t = Term::new(40, 6);
    t.draw(&mut ed);
    let mouse = |ed: &mut Editor, kind, col, row| {
        ed.handle(Event::Mouse(Mouse { kind, button: 0, col, row, mods: Mods::NONE }), Instant::now());
    };
    // Pressed past the end of line 1, held.
    mouse(&mut ed, MouseKind::Press, 30, 1);
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Backspace, Mods::NONE);
    mouse(&mut ed, MouseKind::Drag, 2, 1);
    t.draw(&mut ed);
    let len = ed.doc.rope.len_chars();
    assert!(ed.sel.anchor <= len && ed.sel.head <= len, "{:?} in {len} chars", ed.sel);
    assert!(t.row(5).contains("Ln 1, Col 1"), "{:?}", t.row(5));
    key(&mut ed, Code::Char('x'), Mods::NONE);
    assert_eq!(ed.doc.rope.to_string(), "x");
}

/// Emoji sequences take one two-cell cluster in NyX's terminal: the cursor
/// after one lands right after it.
#[test]
fn emoji_sequences_measure_as_the_terminal_draws_them() {
    for s in ["👍🏽", "👨\u{200d}👩\u{200d}👧", "❤\u{fe0f}", "🏳\u{fe0f}\u{200d}🌈", "1\u{fe0f}\u{20e3}", "🇫🇷"] {
        let mut ed = editor("a.txt", &format!("{s}x\n"), 40, 5);
        key(&mut ed, Code::End, Mods::NONE);
        let mut t = Term::new(40, 5);
        t.draw(&mut ed);
        let cells = t.term.viewport_row(1).cells();
        let x_at = (0..40).find(|&i| cells[i].ch == 'x').unwrap();
        assert_eq!(t.term.cursor().col, x_at + 1, "{s:?}");
    }
}

/// A tab in the find query is drawn as `^I`, two cells, and measured so:
/// the status row stays one row and the screen does not scroll.
#[test]
fn a_tab_in_the_find_query_stays_on_the_status_row() {
    let mut ed = editor("a.txt", "a\tb\n", 40, 6);
    let mut t = Term::new(40, 6);
    t.draw(&mut ed);
    key(&mut ed, Code::Char('a'), Mods::CMD);
    key(&mut ed, Code::Left, Mods::SHIFT); // select "a\tb", not the line break
    key(&mut ed, Code::Char('f'), Mods::CMD); // the query is the selection
    assert_eq!(ed.find.query, "a\tb");
    t.draw(&mut ed);
    assert!(t.row(0).starts_with(" a.txt"), "the screen scrolled: row 0 is {:?}", t.row(0));
    assert!(t.row(5).starts_with(" Find  a^Ib"), "{:?}", t.row(5));
    assert!(t.row(5).ends_with("1 of 1"), "{:?}", t.row(5));
    // The field's cursor is after what is drawn.
    let c = t.term.cursor();
    assert_eq!((c.line, c.col), (5, " Find  a^Ib".len()));
}

/// A tab in the file name is measured as drawn on the title row: no bar
/// cell spills onto the first text row.
#[test]
fn a_tab_in_the_file_name_stays_on_the_title_row() {
    let mut ed = editor("a\tb.txt", "one\ntwo\nthree\n", 40, 6);
    let mut t = Term::new(40, 6);
    t.draw(&mut ed);
    key(&mut ed, Code::Down, Mods::NONE);
    key(&mut ed, Code::Down, Mods::NONE);
    t.draw(&mut ed);
    key(&mut ed, Code::Char('x'), Mods::NONE); // only the title, line 3 and the status redraw
    t.draw(&mut ed);
    assert_eq!(t.row(1), "   1  one");
    assert_eq!(t.bg(0, 1), nyx_vt::Color::DEFAULT, "row 1 got a stray title-bar cell");
    assert!(t.row(0).starts_with(" a^Ib.txt"), "{:?}", t.row(0));
    assert!(t.row(0).ends_with("Plain Text"), "{:?}", t.row(0));
}

/// A window narrower than the line numbers: everything is cut to the
/// window, the bars keep their rows and the text rows stay blank.
#[test]
fn a_window_narrower_than_the_gutter_is_clipped() {
    for w in 1..8 {
        let mut ed = editor("a.txt", "hello\nworld\n", w, 5);
        let mut t = Term::new(w, 5);
        t.draw(&mut ed);
        assert_eq!(t.bg(0, 0), BAR, "w={w}: row 0 is not the title bar: {:?}", t.row(0));
        assert_eq!(t.bg(0, 4), BAR, "w={w}: row 4 is not the status bar: {:?}", t.row(4));
        assert_eq!(t.bg(0, 1), nyx_vt::Color::DEFAULT, "w={w}: row 1: {:?}", t.row(1));
        assert!(t.term.cursor().col < w, "w={w}");
        // Typing and moving keep it so.
        key(&mut ed, Code::Char('x'), Mods::NONE);
        key(&mut ed, Code::End, Mods::NONE);
        t.draw(&mut ed);
        assert_eq!(t.bg(0, 0), BAR, "w={w}: after typing: {:?}", t.row(0));
        assert_eq!(t.bg(0, 4), BAR, "w={w}: after typing: {:?}", t.row(4));
    }
}

// ----- colouring -----------------------------------------------------------------

/// Typing far below the coloured part of a big file does not colour the
/// lines in between on the spot, keystroke after keystroke: that waits for
/// the background work. (About 115 ms a key when it did, in release.)
#[test]
fn typing_far_down_a_big_file_does_not_wait_for_colouring() {
    let unit = include_str!("../src/editor.rs");
    let mut text = String::new();
    while text.lines().count() < 100_000 {
        text.push_str(unit);
    }
    assert!(text.len() < nyx_edit::highlight::MAX_FILE_BYTES);
    let mut ed = editor("big.rs", &text, 120, 40);
    ed.hl.wait_ready();
    key(&mut ed, Code::Down, Mods::CMD);
    let mut screen = Screen::new(String::new());
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let mut worst = Duration::ZERO;
    // Between keys the event loop colours in the background, a slice at a
    // time, as NyX's does: each slice moves the coloured part on, but the
    // frame still must not try to parse its way down to the view.
    for (i, c) in "abcdefghijklmnopqrst".chars().enumerate() {
        if i % 2 == 1 {
            let rope = ed.doc.rope.clone();
            ed.hl.work(&rope, Duration::from_millis(4));
        }
        let t = Instant::now();
        key(&mut ed, Code::Char(c), Mods::NONE);
        out.clear();
        screen.draw(&mut ed, &mut out);
        worst = worst.max(t.elapsed());
    }
    // About a millisecond on an M-series Mac in release (one frame may
    // spend `CATCH_UP`); the bound leaves room for a loaded machine and
    // debug builds.
    let bound = if cfg!(debug_assertions) { 400 } else { 40 };
    assert!(worst < Duration::from_millis(bound), "a keystroke took {worst:?}");
}

// ----- input decoder -------------------------------------------------------------

#[test]
fn esc_esc_split_from_the_rest_of_a_csi_is_esc_then_the_key() {
    let mut d = Decoder::new();
    let mut out = d.feed(b"\x1b\x1b");
    out.extend(d.feed(b"[A"));
    assert_eq!(out, vec![Event::Key(Key::plain(Code::Esc)), Event::Key(Key::plain(Code::Up))]);
    // Alone, once no more comes, it is Alt+Esc.
    let mut d = Decoder::new();
    assert!(d.feed(b"\x1b\x1b").is_empty());
    assert!(d.has_pending());
    assert_eq!(d.flush(), vec![Event::Key(Key::new(Code::Esc, Mods::ALT))]);
}

#[test]
fn a_letter_after_a_broken_utf8_lead_is_kept() {
    let mut d = Decoder::new();
    let mut out = d.feed(b"\xe6a");
    out.extend(d.flush()); // the editor flushes after 25 ms of quiet
    assert_eq!(out, vec![Event::Key(Key::plain(Code::Char('a')))]);
    // A lead cut short at the end of a read, flushed: dropped alone.
    let mut d = Decoder::new();
    let mut out = d.feed(b"b\xe6\x97");
    out.extend(d.flush());
    assert_eq!(out, vec![Event::Key(Key::plain(Code::Char('b')))]);
    // A character split across reads still arrives whole.
    let mut d = Decoder::new();
    let mut out = d.feed(b"\xe6\x97");
    out.extend(d.feed(b"\xa5x"));
    assert_eq!(out, vec![Event::Key(Key::plain(Code::Char('日'))), Event::Key(Key::plain(Code::Char('x')))]);
}

#[test]
fn a_long_csi_split_across_reads_is_dropped_whole() {
    let mut seq = b"\x1b[".to_vec();
    for _ in 0..40 {
        seq.extend_from_slice(b"1;");
    }
    seq.extend_from_slice(b"1u");
    for cut in [3, 66, 70, 82] {
        let mut d = Decoder::new();
        let mut out = d.feed(&seq[..cut]);
        out.extend(d.feed(&seq[cut..]));
        out.extend(d.feed(b"x"));
        assert_eq!(out, vec![Event::Key(Key::plain(Code::Char('x')))], "cut at {cut}");
    }
    // Its tail in three reads, and a key right after it in the last.
    let mut d = Decoder::new();
    let mut out = d.feed(&seq[..70]);
    out.extend(d.feed(&seq[70..75]));
    let mut last = seq[75..].to_vec();
    last.extend_from_slice(b"\x1b[A");
    out.extend(d.feed(&last));
    assert_eq!(out, vec![Event::Key(Key::plain(Code::Up))]);
}

// ----- incremental frames ---------------------------------------------------------

/// Incremental vs fresh draw.
fn same_as_fresh(ed: &mut Editor, t: &mut Term, what: &str) {
    let out = t.draw(ed);
    if std::env::var("TRACE").is_ok() { eprintln!("   out {:?}", String::from_utf8_lossy(&out)); }
    let mut f = Term::new(ed.width, ed.height);
    f.draw(ed);
    let (a, b) = (t.dump(), f.dump());
    for y in 0..a.len() {
        assert_eq!(a[y], b[y], "{what}: row {y} differs:\n inc  {:?}\n full {:?}", t.row(y), f.row(y));
    }
    let (ca, cb) = (t.term.cursor(), f.term.cursor());
    let (va, vb) = (t.term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR), f.term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR));
    assert_eq!(va, vb, "{what}: cursor visibility");
    if !va { return; }
    assert_eq!((ca.line, ca.col, t.term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR)), (cb.line, cb.col, f.term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR)), "{what}: cursor");
}

/// The text rows match those of a brand-new editor on the same text and
/// view, its colours computed from scratch.
fn same_as_new_editor(ed: &mut Editor, t: &mut Term, what: &str) {
    let text: String = ed.rope().to_string();
    let mut fresh = editor(FUZZ_FILE, &text, ed.width, ed.height);
    fresh.hl.wait_ready();
    while fresh.hl.work(&fresh.doc.rope, std::time::Duration::from_millis(50)) {}
    // Let the old one finish too: colours may lag, but not be wrong once done.
    while ed.hl.work(&ed.doc.rope, std::time::Duration::from_millis(50)) {}
    t.draw(ed);
    fresh.sel = ed.sel;
    fresh.wrap = ed.wrap;
    fresh.top = ed.top;
    fresh.top_row = ed.top_row;
    fresh.left = ed.left;
    fresh.mode = ed.mode.clone();
    fresh.find.query = ed.find.query.clone();
    fresh.find.matches = ed.find.matches.clone();
    fresh.find.capped = ed.find.capped;
    fresh.find.current = ed.find.current;
    let mut f = Term::new(ed.width, ed.height);
    f.draw(&mut fresh);
    let (a, b) = (t.dump(), f.dump());
    for y in 1..a.len().saturating_sub(1) {
        assert_eq!(a[y], b[y], "{what}: text row {y} differs from a new editor's:\n inc  {:?}\n new  {:?}", t.row(y), f.row(y));
    }
}

/// Back to the run's wrapping, most of the time, after a toggle.
fn return_wrap(ed: &mut Editor, wrap: bool, rng: &mut Rng) {
    if rng.below(3) != 0 && ed.wrap != wrap {
        key(ed, Code::Char('z'), Mods::ALT);
    }
}

/// The fuzz may close with ↩ (save): a file in no directory cannot be
/// saved, so nothing is written.
const FUZZ_FILE: &str = "/nonexistent/nyx-edit-fuzz/a.rs";

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

#[test]
fn incremental_equals_full_redraw() {
    fuzz_redraw(false);
}

#[test]
fn incremental_equals_full_redraw_wrapped() {
    fuzz_redraw(true);
}

fn fuzz_redraw(wrap: bool) {
    let pieces = [
        "a", "日", "😀", "e\u{301}", "\t", "\n", " ", "x", "\x1b", "\u{7f}", "\u{9b}", "\u{200b}", "ab",
        "/*", "*/", "\"", "fn ", "\n\n\n\n\n\n\n\n\n\n",
        "a sentence of a few words long enough to wrap in a narrow window ",
        "    indented words that wrap under their indentation, 日本語のテキスト",
        "Averyveryverylongwordthatdoesnotfitonanyrowatallandbreaksbetweengraphemes",
    ];
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    for seed in 1..=seeds {
        let mut rng = Rng(seed * 0x9E37_79B9);
        let (mut w, mut h) = (30 + rng.below(20), 6 + rng.below(8));
        let n = [8, 95, 997, 99][seed as usize % 4];
        let text: String = (0..n).map(|i| format!("line {i} 日本 {}\n", "x".repeat(i % 37 * (1 + i % 3)))).collect();
        let mut ed = editor(FUZZ_FILE, &text, w, h);
        ed.set_wrap(wrap);
        ed.hl.wait_ready();
        let mut t = Term::new(w, h);
        t.draw(&mut ed);
        for step in 0..300 {
            let what = match rng.below(18) {
                14 => {
                    ed.hl.work(&ed.doc.rope, std::time::Duration::from_micros(rng.below(2000) as u64));
                    "work".into()
                }
                15 => {
                    key(&mut ed, Code::Char('l'), Mods::CMD);
                    ed.handle(Event::Paste(["1", "990", "5:3", "999999"][rng.below(4)].into()), Instant::now());
                    if rng.below(2) == 0 { key(&mut ed, Code::Enter, Mods::NONE); }
                    "goto".into()
                }
                16 => {
                    key(&mut ed, Code::Char('w'), Mods::CMD);
                    if ed.quit { break; }
                    "close?".into()
                }
                17 => {
                    for _ in 0..rng.below(30) { key(&mut ed, Code::Char('q'), Mods::NONE); }
                    "type".into()
                }
                0..=3 => {
                    let p = pieces[rng.below(pieces.len())];
                    ed.handle(Event::Paste(p.to_string()), Instant::now());
                    format!("paste {p:?}")
                }
                4 => {
                    key(&mut ed, Code::Backspace, Mods::NONE);
                    "bs".into()
                }
                5 => {
                    let c = [Code::Left, Code::Right, Code::Up, Code::Down, Code::End, Code::Home, Code::PageDown, Code::PageUp]
                        [rng.below(8)];
                    let m = [Mods::NONE, Mods::NONE, Mods::SHIFT, Mods::CMD, Mods::ALT][rng.below(5)];
                    key(&mut ed, c, m);
                    format!("{c:?} {m:?}")
                }
                6 => {
                    let (c, r) = (rng.below(w + 2), rng.below(h + 2));
                    let kind = [MouseKind::Press, MouseKind::Drag, MouseKind::Release, MouseKind::WheelDown, MouseKind::WheelUp, MouseKind::WheelRight, MouseKind::WheelLeft][rng.below(7)];
                    ed.handle(Event::Mouse(Mouse { kind, button: 0, col: c, row: r, mods: Mods::NONE }), Instant::now());
                    if kind == MouseKind::Press || kind == MouseKind::Drag {
                        ed.handle(Event::Mouse(Mouse { kind: MouseKind::Drag, button: 0, col: rng.below(w + 2), row: rng.below(h + 2), mods: Mods::NONE }), Instant::now());
                        ed.handle(Event::Mouse(Mouse { kind: MouseKind::Release, button: 0, col: c, row: r, mods: Mods::NONE }), Instant::now());
                    }
                    format!("mouse {kind:?} {c},{r}")
                }
                7 => {
                    if rng.below(4) == 0 {
                        w = 10 + rng.below(60);
                        h = 1 + rng.below(16);
                    } else {
                        w = 20 + rng.below(40);
                        h = 4 + rng.below(12);
                    }
                    ed.resize(w, h);
                    t.screen.invalidate();
                    t.term.resize(w, h);
                    format!("resize {w}x{h}")
                }
                8 => {
                    key(&mut ed, Code::Char('z'), Mods::CMD);
                    "undo".into()
                }
                9 => {
                    key(&mut ed, Code::Char('f'), Mods::CMD);
                    ed.handle(Event::Paste(["x", "日", "line 1", "e"][rng.below(4)].into()), Instant::now());
                    "find".into()
                }
                10 => {
                    key(&mut ed, Code::Esc, Mods::NONE);
                    // Now and then wrapping toggled, as ⌥Z does.
                    if rng.below(6) == 0 {
                        key(&mut ed, Code::Char('z'), Mods::ALT);
                        return_wrap(&mut ed, wrap, &mut rng);
                    }
                    "esc".into()
                }
                11 => {
                    key(&mut ed, Code::Delete, Mods::ALT);
                    "del word".into()
                }
                12 => {
                    key(&mut ed, Code::Char('a'), Mods::CMD);
                    "all".into()
                }
                _ => {
                    key(&mut ed, Code::Char('x'), Mods::CMD);
                    let _ = ed.clipboard.take();
                    "cut".into()
                }
            };
            if std::env::var("TRACE").is_ok() { eprintln!("seed {seed} step {step}: {what} sel={:?} len={} mode={:?}", ed.sel, ed.rope().len_chars(), ed.mode); }
            same_as_fresh(&mut ed, &mut t, &format!("seed {seed} step {step}: {what}"));
            if step % 7 == 0 {
                same_as_new_editor(&mut ed, &mut t, &format!("seed {seed} step {step}: {what}"));
            }
        }
    }
}
