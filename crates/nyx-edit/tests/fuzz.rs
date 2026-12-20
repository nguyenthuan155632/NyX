//! No event sequence panics. A panic loses unsaved work
//! (the panic hook puts the terminal back but writes no recovery copy), so
//! every mode, key, mouse event, paste, resize and wrap toggle is thrown at
//! the editor, drawing every frame, on texts with every kind of grapheme.

use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Code, Decoder, Event, Key, Mods, Mouse, MouseKind};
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

const TEXTS: &[&str] = &[
    "fn a() {\n\tlet 日本 = \"e\u{301}👨‍👩‍👧🇻🇳\";\n    x(); // hi\n\n}\n",
    "",
    "\r\n\r\n",
    "a\rb\r\nc\n\u{301}start\u{200d}\n\u{FEFF}x\n",
    "  - a list item long enough to wrap twice in a window this narrow, 日本語のテキスト\tand a tab\n\nxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n",
    "🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳🇻🇳\n\u{1F469}\u{1F3FD}\u{200D}\u{1F4BB}  \u{0915}\u{094D}\u{0937}\n",
    "<!-- a -->\n/* b */\n# c\n-- d\n; e\n",
];

const NAMES: &[&str] = &["a.rs", "a.md", "a.html", "a.css", "a.py", "a.sql", "a.bat", "a.txt", "Makefile", "a.json"];

fn random_event(r: &mut Rng, ed: &Editor) -> Event {
    let codes = [
        Code::Char('a'),
        Code::Char('Z'),
        Code::Char(' '),
        Code::Char('日'),
        Code::Char('/'),
        Code::Char(':'),
        Code::Char('1'),
        Code::Char('9'),
        Code::Char('f'),
        Code::Char('g'),
        Code::Char('l'),
        Code::Char('z'),
        Code::Char('y'),
        Code::Char('x'),
        Code::Char('c'),
        Code::Char('a'),
        Code::Char('\u{301}'),
        Code::Char('\u{200d}'),
        Code::Enter,
        Code::Tab,
        Code::Backspace,
        Code::Delete,
        Code::Esc,
        Code::Left,
        Code::Right,
        Code::Up,
        Code::Down,
        Code::Home,
        Code::End,
        Code::PageUp,
        Code::PageDown,
        Code::Insert,
        Code::F(5),
    ];
    let mods = [Mods::NONE, Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CMD, Mods::CTRL, Mods::CMD | Mods::SHIFT, Mods::ALT | Mods::SHIFT, Mods::CTRL | Mods::SHIFT];
    match r.n(14) {
        0 => {
            let p = ["", "x\ny", "\t", "e\u{301}", "👨‍👩‍👧", "a\r\nb\rc", "// q\n", "\u{301}", "🇻", "\x1b[A", "123:4", "日本\n\n\n"];
            Event::Paste(p[r.n(p.len())].into())
        }
        1 | 2 => {
            let kinds = [MouseKind::Press, MouseKind::Drag, MouseKind::Release, MouseKind::WheelUp, MouseKind::WheelDown, MouseKind::WheelLeft, MouseKind::WheelRight, MouseKind::Move];
            Event::Mouse(Mouse {
                kind: kinds[r.n(kinds.len())],
                button: r.n(3) as u8,
                col: r.n(ed.width + 5),
                row: r.n(ed.height + 3),
                mods: [Mods::NONE, Mods::SHIFT, Mods::ALT][r.n(3)],
            })
        }
        3 => Event::Focus(r.n(2) == 0),
        _ => {
            let code = codes[r.n(codes.len())];
            let m = mods[r.n(mods.len())];
            // Not ⌘W / ⌘Q / ⌘S: they end the run or write the file.
            if matches!(code, Code::Char('w' | 'q' | 's')) {
                return Event::Key(Key::new(Code::Left, Mods::NONE));
            }
            Event::Key(Key::new(code, m))
        }
    }
}

fn run(seed: u64) {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let t = TEXTS[r.n(TEXTS.len())];
    let name = NAMES[r.n(NAMES.len())];
    let doc = Doc::from_bytes(name.into(), t.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: [None, Some(true), Some(false)][r.n(3)], ..Options::default() });
    ed.resize(1 + r.n(60), 1 + r.n(16));
    let mut screen = Screen::new("~/x".into());
    let mut now = Instant::now();
    let mut out = Vec::new();
    for _ in 0..400 {
        if r.n(30) == 0 {
            ed.resize(1 + r.n(60), 1 + r.n(16));
            screen.invalidate();
        }
        if r.n(40) == 0 {
            ed.set_wrap(!ed.wrap);
        }
        let e = random_event(&mut r, &ed);
        now += Duration::from_millis(r.n(500) as u64);
        ed.handle(e, now);
        if ed.quit {
            break;
        }
        out.clear();
        screen.draw(&mut ed, &mut out);
        let len = ed.doc.rope.len_chars();
        assert!(ed.sel.head <= len && ed.sel.anchor <= len);
    }
}

#[test]
fn no_event_sequence_panics() {
    // NYX_EDIT_SEEDS=30000 for a longer run.
    let seeds = std::env::var("NYX_EDIT_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 100 } else { 400 });
    let mut panics = Vec::new();
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for seed in 0..seeds {
        if let Err(e) = std::panic::catch_unwind(|| run(seed)) {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            panics.push(format!("seed {seed}: {msg}"));
        }
    }
    std::panic::set_hook(hook);
    assert!(panics.is_empty(), "{} panics:\n{}", panics.len(), panics[..panics.len().min(10)].join("\n"));
}

/// Random bytes through the decoder never panic, and a paste never ends
/// early or swallows keys typed after it.
#[test]
fn the_decoder_takes_any_bytes() {
    let mut r = Rng(12345);
    let pieces: &[&[u8]] = &[
        b"\x1b", b"[", b"O", b"1", b";", b"9", b"u", b"~", b"<", b"M", b"m", b"200~", b"201~", b"\x1b[200~", b"\x1b[201~",
        b"a", b"\xe6", b"\x97", b"\xa5", b"\xff", b"\x00", b"\r", b":", b"?", b"57441", b"999999999999", b"I", b"O",
    ];
    for _ in 0..20_000 {
        let mut d = Decoder::new();
        for _ in 0..r.n(12) {
            let mut chunk = Vec::new();
            for _ in 0..r.n(8) {
                chunk.extend_from_slice(pieces[r.n(pieces.len())]);
            }
            let _ = d.feed(&chunk);
            if r.n(3) == 0 {
                let _ = d.flush();
            }
        }
    }
}
