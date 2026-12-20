//! Random events on the editing core: undo and redo give back the text
//! exactly, the modified flag follows the text, the selection stays in the
//! text and the cursor on grapheme boundaries; with long lines wrapped and
//! not.

use std::fs;
use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use unicode_segmentation::UnicodeSegmentation;

const TEXTS: &[&str] = &[
    "fn a() {\n\tlet 日本 = \"e\u{301}👨‍👩‍👧🇻🇳\";\n    x(); // hi\n\n}\n",
    "",
    "no final newline\n  two  spaces\tand\ttabs",
    "\n\n\n",
    "a\r\nb\r\n\r\nc",
    "  // c1\n    // c2\n\n  code\n",
    "नमस्ते दुनिया 👍🏽 ok\n",
    "  - a list item long enough to wrap twice in a window this narrow, 日本語のテキスト\tand a tab\n\nxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n",
];

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn editor(name: &str, text: &str, wrap: bool) -> Editor {
    let doc = Doc::from_bytes(name.into(), text.as_bytes().to_vec()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(wrap), ..Options::default() });
    ed.resize(40, 10);
    ed
}

/// The cursor is on a row in view (when the window has rows for text).
fn cursor_in_view(ed: &Editor) -> bool {
    let (line, row, _) = ed.visual(ed.sel.head);
    ed.screen_row((line, row)).is_some()
}

fn text(ed: &Editor) -> String {
    ed.doc.rope.to_string()
}

/// A key, paste or mouse event, Cmd only with keys that stay in the editor.
fn random_event(r: &mut Rng, ed: &Editor) -> Event {
    let codes = [
        Code::Char('a'),
        Code::Char(' '),
        Code::Char('日'),
        Code::Char('/'),
        Code::Char('z'),
        Code::Enter,
        Code::Tab,
        Code::Backspace,
        Code::Delete,
        Code::Left,
        Code::Right,
        Code::Up,
        Code::Down,
        Code::Home,
        Code::End,
        Code::PageUp,
        Code::PageDown,
        Code::Char('x'),
        Code::Char('a'),
    ];
    let mods = [Mods::NONE, Mods::NONE, Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CMD, Mods::SHIFT | Mods::ALT];
    match r.n(12) {
        0 => {
            let pastes = ["", "x\ny", "\t", "e\u{301}", "👨‍👩‍👧", "a\r\nb", "// q\n"];
            Event::Paste(pastes[r.n(pastes.len())].to_string())
        }
        1 => {
            let kinds = [MouseKind::Press, MouseKind::Drag, MouseKind::Release];
            Event::Mouse(Mouse {
                kind: kinds[r.n(3)],
                button: 0,
                col: r.n(ed.width + 3),
                row: r.n(ed.height + 2),
                mods: if r.n(5) == 0 { Mods::SHIFT } else { Mods::NONE },
            })
        }
        _ => {
            let code = codes[r.n(codes.len())];
            let mut m = mods[r.n(mods.len())];
            // Keep Cmd to the safe commands: no save/close/find here.
            if m == Mods::CMD && matches!(code, Code::Char(c) if !matches!(c, 'z' | 'x' | 'a' | '/')) {
                m = Mods::NONE;
            }
            Event::Key(Key::new(code, m))
        }
    }
}

enum Kind {
    Move,
    Other,
}

fn undo_all(ed: &mut Editor) {
    for _ in 0..100_000 {
        ed.handle(Event::Key(Key::new(Code::Char('z'), Mods::CMD)), Instant::now());
        if ed.message.as_ref().is_some_and(|(m, _)| m == "Nothing to undo") {
            return;
        }
    }
    panic!("undo never ended");
}

fn redo_all(ed: &mut Editor) {
    for _ in 0..100_000 {
        ed.handle(Event::Key(Key::new(Code::Char('z'), Mods::CMD | Mods::SHIFT)), Instant::now());
        if ed.message.as_ref().is_some_and(|(m, _)| m == "Nothing to redo") {
            return;
        }
    }
    panic!("redo never ended");
}

#[test]
fn random_edits_undo_and_redo_round_trip() {
    for (ti, t) in TEXTS.iter().enumerate() {
        for seed in 1..40u64 {
            let mut r = Rng(seed * 7919 + ti as u64);
            let name = ["a.rs", "a.css", "a.py", "a.txt", "a.html"][r.n(5)];
            let mut ed = editor(name, t, seed % 2 == 0);
            let original = text(&ed);
            let mut now = Instant::now();
            for _ in 0..300 {
                let e = random_event(&mut r, &ed);
                // Moves always bring the cursor into view.
                let e_kind = match e {
                    Event::Key(Key { code, mods })
                        if mods.base() == Mods::NONE
                            && matches!(
                                code,
                                Code::Left | Code::Right | Code::Up | Code::Down | Code::Home | Code::End | Code::PageUp | Code::PageDown
                            ) =>
                    {
                        Kind::Move
                    }
                    _ => Kind::Other,
                };
                now += Duration::from_millis(r.n(600) as u64);
                ed.handle(e, now);
                let len = ed.doc.rope.len_chars();
                assert!(ed.sel.anchor <= len && ed.sel.head <= len, "selection out of range");
                if matches!(e_kind, Kind::Move) {
                    assert!(cursor_in_view(&ed), "seed {seed} text {ti}: the cursor is out of view");
                }
            }
            redo_all(&mut ed);
            let fin = text(&ed);
            undo_all(&mut ed);
            assert_eq!(text(&ed), original, "seed {seed} text {ti}");
            assert!(!ed.modified());
            redo_all(&mut ed);
            assert_eq!(text(&ed), fin, "seed {seed} text {ti}");
        }
    }
}

/// When the text differs from what was saved, the file must show as modified.
#[test]
fn modified_flag_follows_saves() {
    let dir = std::env::temp_dir().join(format!("nyx-prop-core-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for seed in 1..60u64 {
        let mut r = Rng(seed * 104729);
        let path = dir.join("f.rs");
        fs::write(&path, TEXTS[0]).unwrap();
        let mut ed = Editor::new(Doc::open(&path).unwrap(), Options { wrap: Some(seed % 2 == 0), ..Options::default() });
        ed.resize(40, 10);
        let mut saved = text(&ed);
        for _ in 0..200 {
            if r.n(15) == 0 {
                assert!(ed.save());
                saved = text(&ed);
            } else {
                let e = random_event(&mut r, &ed);
                ed.handle(e, Instant::now());
            }
            if text(&ed) != saved {
                assert!(ed.modified(), "seed {seed}: text differs from the saved file but not modified");
            }
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// Plain moves never leave the cursor inside a grapheme cluster.
#[test]
fn moves_keep_the_cursor_on_grapheme_boundaries() {
    let moves = [
        (Code::Left, Mods::NONE),
        (Code::Right, Mods::NONE),
        (Code::Up, Mods::NONE),
        (Code::Down, Mods::NONE),
        (Code::Left, Mods::ALT),
        (Code::Right, Mods::ALT),
        (Code::Home, Mods::NONE),
        (Code::End, Mods::NONE),
        (Code::PageUp, Mods::NONE),
        (Code::PageDown, Mods::NONE),
    ];
    let mut bad = Vec::new();
    for (t, wrap) in TEXTS.iter().flat_map(|t| [(t, false), (t, true)]) {
        let mut r = Rng(99);
        let mut ed = editor("a.txt", t, wrap);
        for _ in 0..2000 {
            let (c, m) = moves[r.n(moves.len())];
            ed.handle(Event::Key(Key::new(c, m)), Instant::now());
            let line = ed.cursor_line();
            let start = ed.doc.rope.line_to_char(line);
            let lt: String = ed.doc.rope.line(line).into();
            let col = ed.sel.head - start;
            let byte = lt.char_indices().nth(col).map_or(lt.len(), |(i, _)| i);
            let ok = byte == lt.len() || lt.grapheme_indices(true).any(|(i, _)| i == byte);
            if !ok {
                bad.push(format!("{c:?}+{m:?} in {lt:?} at char {col}"));
            }
            assert!(cursor_in_view(&ed), "{c:?}+{m:?}: the cursor is out of view (wrap {wrap})");
        }
    }
    bad.dedup();
    assert!(bad.is_empty(), "{:#?}", &bad[..bad.len().min(10)]);
}
