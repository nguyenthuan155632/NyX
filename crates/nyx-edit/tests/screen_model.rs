//! The screen against an independent model. Random edits,
//! moves, wheel scrolls and resizes (down to 1×1), each frame drawn
//! incrementally into nyx-vt's terminal; every text row must read as the
//! model lays the line out (gutter, tabs to stops, controls as ^X, wide
//! characters as two cells, a character cut by an edge as blanks), the
//! bars must stay on their rows and the terminal's cursor must be at the
//! insertion point. Lines are not wrapped here.

use std::time::Instant;

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Mode, Options};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use nyx_edit::view::Screen;

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Cells of `c` (not a tab) as the model sees them.
fn cells(c: char) -> usize {
    match c as u32 {
        0..=0x1f | 0x7f => 2,
        0x3000..=0x303e | 0x3041..=0x33ff | 0x4e00..=0x9fff | 0xff01..=0xff60 => 2,
        _ => 1,
    }
}

fn glyph(c: char) -> String {
    match c as u32 {
        n @ 0..=0x1f => format!("^{}", (n as u8 + 0x40) as char),
        0x7f => "^?".into(),
        _ => c.to_string(),
    }
}

/// The text row for `line` as the model draws it.
fn model_row(ed: &Editor, line: usize) -> String {
    let gutter = ed.gutter();
    if ed.width <= gutter {
        return String::new();
    }
    let mut s = format!(" {:>w$}  ", line + 1, w = gutter - 3);
    let text = nyx_edit::text::line_text(&ed.doc.rope, line);
    let (left, cols) = (ed.left, ed.text_cols());
    let mut col = 0;
    for c in text.chars() {
        if col >= left + cols {
            break;
        }
        let w = if c == '\t' { ed.tab() - col % ed.tab() } else { cells(c) };
        if col + w <= left {
            col += w;
            continue;
        }
        if col < left || col + w > left + cols || c == '\t' {
            let visible = (col + w).min(left + cols) - col.max(left);
            s.extend(std::iter::repeat_n(' ', visible));
        } else {
            s.push_str(&glyph(c));
        }
        col += w;
    }
    s.truncate(s.trim_end().len());
    s
}

fn screen_row(term: &nyx_vt::Terminal, y: usize) -> String {
    let mut s = String::new();
    for cell in term.viewport_row(y).cells() {
        if cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
            continue;
        }
        s.push(cell.ch);
    }
    s.truncate(s.trim_end().len());
    s
}

const TEXTS: &[&str] = &[
    "plain\n\tTabbed\tline\nwide 日本語のテキスト here\nctrl\x01\x1b\x7f chars\n\n",
    "a\n",
    "",
    "x\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\tx\n日本日本日本日本日本日本日本日本日本日本日本日本日本日本日本日本日本日本\n",
];

#[test]
fn screen_matches_the_model_through_edits_and_resizes() {
    let mut failures = Vec::new();
    for (ti, t) in TEXTS.iter().enumerate() {
        for seed in 1..40u64 {
            let mut r = Rng(seed * 40503 + ti as u64);
            let doc = Doc::from_bytes("a.rs".into(), t.as_bytes().to_vec()).unwrap();
            let mut ed = Editor::new(doc, Options { wrap: Some(false), ..Options::default() });
            let (mut w, mut h) = (40, 10);
            ed.resize(w, h);
            let mut term = nyx_vt::Terminal::new(w, h, nyx_vt::Config::default());
            let mut screen = Screen::new("~".into());
            for step in 0..200 {
                let what = match r.n(16) {
                    0 => {
                        // A resize, sometimes tiny.
                        let sizes = [(1, 1), (2, 3), (3, 3), (9, 4), (10, 5), (12, 3), (25, 7), (40, 10), (80, 24)];
                        (w, h) = if r.n(2) == 0 { sizes[r.n(sizes.len())] } else { (1 + r.n(90), 1 + r.n(30)) };
                        ed.resize(w, h);
                        term.resize(w, h);
                        screen.invalidate();
                        format!("resize {w}x{h}")
                    }
                    1 => {
                        let kind = [MouseKind::WheelUp, MouseKind::WheelDown, MouseKind::WheelLeft, MouseKind::WheelRight][r.n(4)];
                        ed.handle(Event::Mouse(Mouse { kind, button: 0, col: 5, row: 2, mods: Mods::NONE }), Instant::now());
                        format!("{kind:?}")
                    }
                    2 => {
                        let p = ["\t", "日本", "x\ny", "\x02", "abcdefghijklmnopqrstuvwxyz0123456789"][r.n(5)];
                        ed.handle(Event::Paste(p.into()), Instant::now());
                        format!("paste {p:?}")
                    }
                    _ => {
                        let codes = [
                            Code::Char('a'),
                            Code::Char('日'),
                            Code::Enter,
                            Code::Backspace,
                            Code::Left,
                            Code::Right,
                            Code::Up,
                            Code::Down,
                            Code::Home,
                            Code::End,
                            Code::PageDown,
                            Code::PageUp,
                            Code::Tab,
                        ];
                        let c = codes[r.n(codes.len())];
                        let m = if r.n(4) == 0 { Mods::SHIFT } else { Mods::NONE };
                        ed.handle(Event::Key(Key::new(c, m)), Instant::now());
                        format!("{c:?} {m:?}")
                    }
                };
                let mut out = Vec::new();
                screen.draw(&mut ed, &mut out);
                term.advance(&out);
                if h < 3 {
                    continue;
                }
                // Text rows.
                for (line, y) in (ed.top..).zip(1..h - 1) {
                    let want = if line < ed.doc.rope.len_lines() { model_row(&ed, line) } else { String::new() };
                    let got = screen_row(&term, y);
                    if got != want {
                        failures.push(format!(
                            "text {ti} seed {seed} step {step} after {what} ({w}x{h}, left {}): row {y}\n  got  {got:?}\n  want {want:?}",
                            ed.left
                        ));
                        break;
                    }
                }
                // The cursor.
                if ed.mode == Mode::Edit {
                    let (l, _, col) = ed.visual(ed.sel.head);
                    let x = ed.gutter() + col;
                    if l >= ed.top && l - ed.top < h - 2 && col >= ed.left && x - ed.left < w && col < ed.left + ed.text_cols() {
                        let c = term.cursor();
                        if (c.line, c.col) != (1 + l - ed.top, x - ed.left) {
                            failures.push(format!(
                                "text {ti} seed {seed} step {step} after {what}: cursor at {:?}, want {:?}",
                                (c.line, c.col),
                                (1 + l - ed.top, x - ed.left)
                            ));
                        }
                    }
                }
                if failures.len() > 20 {
                    break;
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
}

/// A cell as compared: character, colours, attributes and combining marks.
type Seen = (char, nyx_vt::Color, nyx_vt::Color, u16, String);

/// Every cell of `term`.
fn cells_of(term: &nyx_vt::Terminal, h: usize) -> Vec<Vec<Seen>> {
    (0..h)
        .map(|y| {
            let row = term.viewport_row(y);
            row.cells()
                .iter()
                .map(|c| {
                    let marks = row.extra(c).map(|e| format!("{e:?}")).unwrap_or_default();
                    (c.ch, c.fg, c.bg, c.flags.0, marks)
                })
                .collect()
        })
        .collect()
}

const COLOURED: &[(&str, &str)] = &[
    (
        "a.csv",
        "id,name,price,date,note\n1,alpha,2.50,2026-01-01,\"quoted, text\"\n2,beta,3.75,2026-02-02,plain\n3,gamma  spaced,4.00,2026-03-03,\"multi\"\"quote\"\n",
    ),
    (
        "a.rs",
        "fn main() {\n    let x = \"text\"; // note\n\tif x.len() > 2 {\n        println!(\"{x} 日本\");\n    }\n}\n/* long comment\n   over lines */\n",
    ),
    ("a.md", "# Title\n\nSome *emph* and **bold** text that runs long enough to wrap around the edge.\n\n- item one\n  - nested item with `code`\n"),
];

/// Frames drawn one after another, row by row and with scroll regions,
/// must leave the terminal exactly as one full frame drawn into a fresh
/// terminal does: every cell, and the cursor.
#[test]
fn incremental_frames_equal_a_full_repaint() {
    let mut failures = Vec::new();
    let mut scrolled = 0;
    for (ci, (name, base)) in COLOURED.iter().enumerate() {
        // Enough lines to scroll through.
        let text: String = (0..12).map(|_| *base).collect();
        for seed in 1..25u64 {
            let mut r = Rng(seed * 7919 + ci as u64);
            let doc = Doc::from_bytes((*name).into(), text.as_bytes().to_vec()).unwrap();
            let mut ed = Editor::new(doc, Options { wrap: Some(r.n(2) == 0), ..Options::default() });
            let (mut w, mut h) = (40, 12);
            ed.resize(w, h);
            ed.hl.wait_ready();
            let mut term = nyx_vt::Terminal::new(w, h, nyx_vt::Config::default());
            let mut screen = Screen::new("~".into());
            for step in 0..150 {
                let what = match r.n(20) {
                    0 => {
                        let sizes = [(1, 1), (9, 4), (12, 3), (25, 7), (40, 12), (60, 20)];
                        (w, h) = sizes[r.n(sizes.len())];
                        ed.resize(w, h);
                        term.resize(w, h);
                        screen.invalidate();
                        format!("resize {w}x{h}")
                    }
                    1 => {
                        let on = !ed.wrap;
                        ed.set_wrap(on);
                        format!("wrap {on}")
                    }
                    2 => {
                        ed.hl.work(&ed.doc.rope, std::time::Duration::from_micros(200));
                        "colour".into()
                    }
                    3 => {
                        ed.handle(Event::Key(Key::new(Code::Char('f'), Mods::CMD)), Instant::now());
                        ed.handle(Event::Paste(["a", "te", "x"][r.n(3)].into()), Instant::now());
                        "find".into()
                    }
                    4 => {
                        let p = ["\"", "/*", "*/", "日本", "x\ny", ",,", "  "][r.n(7)];
                        ed.handle(Event::Paste(p.into()), Instant::now());
                        format!("paste {p:?}")
                    }
                    5..=11 => {
                        // Wheel reports, several in one go now and then.
                        let kind = [MouseKind::WheelUp, MouseKind::WheelDown, MouseKind::WheelDown, MouseKind::WheelLeft, MouseKind::WheelRight][r.n(5)];
                        let n = 1 + r.n(4);
                        for _ in 0..n {
                            ed.handle(Event::Mouse(Mouse { kind, button: 0, col: 5, row: 2, mods: Mods::NONE }), Instant::now());
                        }
                        format!("{n} x {kind:?}")
                    }
                    _ => {
                        let codes = [
                            Code::Char('a'),
                            Code::Enter,
                            Code::Backspace,
                            Code::Up,
                            Code::Down,
                            Code::Right,
                            Code::End,
                            Code::PageDown,
                            Code::PageUp,
                            Code::Esc,
                            Code::Tab,
                        ];
                        let c = codes[r.n(codes.len())];
                        let m = if r.n(3) == 0 { Mods::SHIFT } else { Mods::NONE };
                        ed.handle(Event::Key(Key::new(c, m)), Instant::now());
                        format!("{c:?} {m:?}")
                    }
                };
                let mut out = Vec::new();
                screen.draw(&mut ed, &mut out);
                term.advance(&out);
                if out.windows(4).any(|w| w == b"S\x1b[r" || w == b"T\x1b[r") {
                    scrolled += 1;
                }
                let mut fresh = nyx_vt::Terminal::new(w, h, nyx_vt::Config::default());
                let mut out = Vec::new();
                Screen::new("~".into()).draw(&mut ed, &mut out);
                fresh.advance(&out);
                let (got, want) = (cells_of(&term, h), cells_of(&fresh, h));
                if let Some(y) = (0..h).find(|&y| got[y] != want[y]) {
                    let row = |c: &Vec<Seen>| c.iter().map(|c| c.0).collect::<String>();
                    let x = (0..w).find(|&x| got[y][x] != want[y][x]).unwrap();
                    failures.push(format!(
                        "{name} seed {seed} step {step} after {what} ({w}x{h}, wrap {}): row {y} col {x}\n  got  {:?}\n  want {:?}\n  cell {:?} vs {:?}",
                        ed.wrap,
                        row(&got[y]),
                        row(&want[y]),
                        got[y][x],
                        want[y][x]
                    ));
                }
                let (a, b) = (term.cursor(), fresh.cursor());
                let hidden = |c: &nyx_vt::CursorState| c.shape == nyx_vt::CursorShape::Hidden;
                if hidden(&a) != hidden(&b) || (!hidden(&b) && (a.line, a.col) != (b.line, b.col)) {
                    failures.push(format!(
                        "{name} seed {seed} step {step} after {what}: cursor {:?} vs {:?}",
                        (a.line, a.col, hidden(&a)),
                        (b.line, b.col, hidden(&b))
                    ));
                }
                if failures.len() > 20 {
                    break;
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures[..failures.len().min(8)].join("\n"));
    // Scroll regions were used.
    assert!(scrolled > 100, "{scrolled} frames scrolled");
}
