//! Model-based property test of soft wrap: random text, random window
//! sizes, random events; invariants checked after every step against the
//! screen as nyx-vt shows it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Mode, Options};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use nyx_edit::text;
use nyx_edit::view::Screen;
use nyx_edit::wrap;
use unicode_segmentation::UnicodeSegmentation;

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

struct Term {
    term: nyx_vt::Terminal,
    screen: Screen,
}

impl Term {
    fn new(w: usize, h: usize) -> Term {
        Term { term: nyx_vt::Terminal::new(w, h, nyx_vt::Config::default()), screen: Screen::new("~".into()) }
    }
    fn draw(&mut self, ed: &mut Editor) {
        let mut out = Vec::new();
        self.screen.draw(ed, &mut out);
        self.term.advance(&out);
    }
    fn cell(&self, x: usize, y: usize) -> nyx_vt::Cell {
        self.term.viewport_row(y).cells()[x]
    }
    fn row(&self, y: usize) -> String {
        let mut s = String::new();
        for cell in self.term.viewport_row(y).cells() {
            if !cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
                s.push(cell.ch);
            }
        }
        s
    }
}

const PIECES: &[&str] = &[
    "a", "word ", "x", " ", "  ", "\t", "\n", "\n\n", "日本語", "e\u{301}", "👨\u{200d}👩\u{200d}👧", "🇻🇳🇫🇷", "👍🏽",
    "Averyveryverylongwordthatdoesnotfitanywhere", "        ", "    indented text that goes on and on ", "\r\n",
    "\x1b", "z", "abc def ghi jkl mno pqr stu vwx yz ",
];

fn random_text(r: &mut Rng) -> String {
    let n = r.below(40);
    (0..n).map(|_| PIECES[r.below(PIECES.len())]).collect()
}

fn key(ed: &mut Editor, code: Code, mods: Mods, now: Instant) {
    ed.handle(Event::Key(Key::new(code, mods)), now);
}

fn random_event(r: &mut Rng, ed: &Editor, now: Instant) -> Event {
    let codes = [
        Code::Left, Code::Right, Code::Up, Code::Down, Code::Home, Code::End, Code::PageUp, Code::PageDown,
        Code::Backspace, Code::Delete, Code::Enter, Code::Tab, Code::Esc, Code::Char('a'), Code::Char(' '),
        Code::Char('日'),
    ];
    let mods = [Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CMD, Mods(Mods::SHIFT.0 | Mods::ALT.0), Mods(Mods::SHIFT.0 | Mods::CMD.0)];
    let _ = now;
    match r.below(20) {
        0..=10 => Event::Key(Key::new(codes[r.below(codes.len())], mods[r.below(mods.len())])),
        11 => Event::Paste(PIECES[r.below(PIECES.len())].to_string()),
        12 => Event::Key(Key::new(Code::Char(['z', 'z', 'f', 'g', 'l', 'a', 'x', 'c'][r.below(8)]), Mods::CMD)),
        13 => Event::Key(Key::new(Code::Char('z'), Mods::ALT)),
        14 => Event::Key(Key::new(Code::Char('z'), Mods(Mods::CMD.0 | Mods::SHIFT.0))),
        _ => {
            let kind = [
                MouseKind::Press, MouseKind::Drag, MouseKind::Release, MouseKind::WheelUp, MouseKind::WheelDown,
                MouseKind::WheelLeft, MouseKind::WheelRight,
            ][r.below(7)];
            Event::Mouse(Mouse { kind, button: 0, col: r.below(ed.width + 2), row: r.below(ed.height + 2), mods: if r.below(5) == 0 { Mods::SHIFT } else { Mods::NONE } })
        }
    }
}

fn on_boundary(ed: &Editor, pos: usize) -> bool {
    let rope = &ed.doc.rope;
    if pos > rope.len_chars() {
        return false;
    }
    let line = rope.char_to_line(pos);
    let t = text::line_text(rope, line);
    let b = text::char_to_byte(&t, pos - rope.line_to_char(line));
    b == t.len() || t.grapheme_indices(true).any(|(i, _)| i == b)
}

/// The line number shown at or above screen row `y` (1-based text rows).
fn shown_line(t: &Term, ed: &Editor, y: usize) -> Option<usize> {
    let g = ed.gutter();
    for yy in (1..=y).rev() {
        let num: String = t.row(yy).chars().take(g).collect();
        if let Ok(n) = num.trim().parse::<usize>() {
            return Some(n - 1);
        }
    }
    // The first row shown continues the top line.
    Some(ed.top)
}

fn check(ed: &mut Editor, t: &mut Term, what: &str) {
    check_view(ed, t, what, true)
}

fn check_view(ed: &mut Editor, t: &mut Term, what: &str, moved: bool) {
    t.draw(ed);
    let len = ed.doc.rope.len_chars();
    assert!(ed.sel.head <= len && ed.sel.anchor <= len, "{what}: selection out of the text");
    assert!(on_boundary(ed, ed.sel.head), "{what}: head not on a grapheme boundary");
    assert!(on_boundary(ed, ed.sel.anchor), "{what}: anchor not on a grapheme boundary");
    // Layouts: rows advance, start on boundaries, fit.
    if ed.wrap {
        let cols = ed.text_cols();
        for line in 0..ed.doc.rope.len_lines().min(50) {
            let s = text::line_text(&ed.doc.rope, line).into_owned();
            let l = wrap::layout(&s, cols, ed.tab());
            assert_eq!(l.starts[0], 0);
            let bounds: Vec<usize> = s.grapheme_indices(true).map(|(i, _)| i).chain([s.len()]).collect();
            for r in 0..l.rows() {
                let range = l.range(r, s.len());
                assert!(bounds.contains(&range.start), "{what}: row starts inside a grapheme {s:?}");
                assert!(r == 0 || range.start > l.starts[r - 1], "{what}: rows do not advance {s:?} {:?}", l.starts);
            }
        }
    }
    let rows = ed.text_rows();
    if ed.mode == Mode::Edit && ed.height >= 3 && ed.width > ed.gutter() + 1 {
        let (line, row, x) = ed.visual(ed.sel.head);
        let y = ed.screen_row((line, row));
        if y.is_none() && !moved {
            return;
        }
        assert!(y.is_some(), "{what}: cursor row not in view (line {line} row {row}, top {:?})", (ed.top, ed.top_row));
        let y = y.unwrap();
        assert!(y < rows);
        let shows = t.term.mode().contains(nyx_vt::TermMode::SHOW_CURSOR);
        if x >= ed.left && x - ed.left < ed.text_cols() {
            assert!(shows, "{what}: cursor hidden though in view");
            let c = t.term.cursor();
            assert_eq!(c.line, y + 1, "{what}: cursor screen row");
            assert!(c.col < ed.width, "{what}: cursor past the window");
            // The screen row belongs to the cursor's line.
            assert_eq!(shown_line(t, ed, c.line), Some(line), "{what}: cursor on a row of another line");
            // The cell holds the grapheme at the cursor.
            let rope = &ed.doc.rope;
            let s = text::line_text(rope, line);
            let b = text::char_to_byte(&s, ed.sel.head - rope.line_to_char(line));
            if let Some(g) = s[b..].graphemes(true).next() {
                let ch = g.chars().next().unwrap();
                if g != "\t" && text::control_glyph(ch).is_none() && ch != ' ' && text::grapheme_width(g, 0, 4) > 0 && x + text::grapheme_width(g, 0, 4) <= ed.left + ed.text_cols() {
                    let cell = t.cell(c.col, c.line);
                    if !matches!(ed.mode, Mode::Edit) {
                    } else if ed.sel.is_empty() {
                        assert_eq!(cell.ch, ch, "{what}: the cell under the cursor shows {:?}, the text has {g:?}", cell.ch);
                    }
                }
            }
        }
    }
}

fn run(seed: u64) {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let text = random_text(&mut r);
    let doc = Doc::from_bytes(PathBuf::from("/nonexistent/nyx/a.txt"), text.into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(true), ..Options::default() });
    let (mut w, mut h) = (7 + r.below(40), 1 + r.below(12));
    ed.resize(w, h);
    let mut t = Term::new(w, h);
    let mut now = Instant::now();
    for step in 0..250 {
        now += Duration::from_millis(if r.below(4) == 0 { 50 } else { 1000 });
        let (head0, version0) = (ed.sel.head, ed.version);
        if std::env::var("TRACE").is_ok() {
            eprintln!("step {step}: sel {:?} top {:?} visual {:?} text {:?} mode {:?}", ed.sel, (ed.top, ed.top_row), ed.visual(ed.sel.head), ed.doc.rope.to_string(), ed.mode);
        }
        let what = if r.below(25) == 0 {
            w = 7 + r.below(40);
            h = 1 + r.below(12);
            ed.resize(w, h);
            t.term.resize(w, h);
            t.screen.invalidate();
            format!("resize {w}x{h}")
        } else {
            let e = random_event(&mut r, &ed, now);
            let s = format!("{e:?}");
            ed.handle(e, now);
            if ed.quit {
                break;
            }
            s
        };
        let what = format!("seed {seed} step {step}: {what} (wrap {}, {}x{}, text {:?})", ed.wrap, ed.width, ed.height, ed.doc.rope.to_string().chars().take(300).collect::<String>());
        let moved = (ed.sel.head != head0 || ed.version != version0 || what.contains("resize")) && !what.contains("Char('a'), mods: Mods(8)") && !what.contains("Char('a'), mods: Mods(9)");
        check_view(&mut ed, &mut t, &what, moved);
        // Probes that put everything back.
        if ed.mode == Mode::Edit && ed.sel.is_empty() && ed.height >= 3 && ed.width > ed.gutter() + 1 {
            let saved = (ed.sel, ed.top, ed.top_row, ed.left);
            // ↓ then ↑ comes back.
            let before = ed.sel.head;
            let vb = ed.visual(before);
            key(&mut ed, Code::Down, Mods::NONE, now);
            let vd = ed.visual(ed.sel.head);
            let down = ed.sel.head;
            key(&mut ed, Code::Up, Mods::NONE, now);
            let (l0, _, _) = ed.visual(before);
            let fresh_goal = ["Left", "Right", "Home", "End", "Paste", "Press", "Char('a'), mods: Mods(0)", "Char(' '), mods: Mods(0)"].iter().any(|k| what.contains(k)) && !what.contains("Mods(8)");
            if fresh_goal && down != before && down != ed.doc.rope.len_chars() && ed.doc.rope.char_to_line(down) == l0 {
                assert_eq!(ed.sel.head, before, "{what}: ↓ then ↑ (down went to {down}) from {vb:?} to {vd:?} back at {:?}", ed.visual(ed.sel.head));
            }
            (ed.sel, ed.top, ed.top_row, ed.left) = saved;
            // Click on a cell with a character: the cursor lands on that cell.
            t.draw(&mut ed);
            let g = ed.gutter();
            let mut cells = Vec::new();
            for y in 1..=ed.text_rows() {
                for x in g..ed.width {
                    let c = t.cell(x, y);
                    if c.ch != ' ' && !c.flags.contains(nyx_vt::Flags::WIDE_SPACER) && c.ch != '^' && c.ch != '\u{FFFD}' && !(x > g && t.cell(x - 1, y).ch == '^') {
                        cells.push((x, y));
                    }
                }
            }
            if !cells.is_empty() {
                let (x, y) = cells[r.below(cells.len())];
                let at = now + Duration::from_secs(5);
                ed.handle(Event::Mouse(Mouse { kind: MouseKind::Press, button: 0, col: x, row: y, mods: Mods::NONE }), at);
                ed.handle(Event::Mouse(Mouse { kind: MouseKind::Release, button: 0, col: x, row: y, mods: Mods::NONE }), at);
                t.draw(&mut ed);
                let c = t.term.cursor();
                assert_eq!((c.col, c.line), (x, y), "{what}: click at {x},{y} put the cursor at {},{}", c.col, c.line);
                now = at + Duration::from_secs(5);
            }
            (ed.sel, ed.top, ed.top_row, ed.left) = saved;
            // Wrap off and on keeps the position and shows it.
            let head = ed.sel.head;
            key(&mut ed, Code::Char('z'), Mods::ALT, now);
            check(&mut ed, &mut t, &format!("{what} + toggle"));
            key(&mut ed, Code::Char('z'), Mods::ALT, now);
            check(&mut ed, &mut t, &format!("{what} + toggle back"));
            assert_eq!(ed.sel.head, head);
            (ed.sel, ed.top, ed.top_row, ed.left) = saved;
            check_view(&mut ed, &mut t, &format!("{what} + restored"), false);
        }
    }
}

#[test]
fn wrap_model() {
    let seeds: u64 = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(200);
    let only: Option<u64> = std::env::var("SEED").ok().and_then(|s| s.parse().ok());
    for seed in 1..=seeds {
        if only.is_some_and(|s| s != seed) {
            continue;
        }
        run(seed);
    }
}
