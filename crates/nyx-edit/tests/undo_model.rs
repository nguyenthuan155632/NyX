//! A model of undo and redo. Any sequence of edits and
//! moves, then undo after undo: each undo gives back exactly the text and
//! the selection as they were right before one of the earlier edits, going
//! back in order; redo then gives back the text and selection as they were
//! right after them, going forward. The modified flag is checked against
//! the text saved.

use std::fs;
use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options, Sel};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};

const TEXTS: &[&str] = &[
    "fn a() {\n\tlet 日本 = \"e\u{301}👨‍👩‍👧🇻🇳\";\n    x(); // hi\n\n}\n",
    "",
    "no final newline\n  two  spaces\tand\ttabs",
    "  // c1\n    // c2\n\n  code\n",
    "नमस्ते दुनिया 👍🏽 ok\n<!-- x -->\n",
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

type State = (String, Sel);

fn state(ed: &Editor) -> State {
    (ed.doc.rope.to_string(), ed.sel)
}

fn ev(code: Code, mods: Mods) -> Event {
    Event::Key(Key::new(code, mods))
}

/// An editing or moving event; never undo, redo, save, find or close.
fn random_event(r: &mut Rng, ed: &Editor) -> Event {
    match r.n(14) {
        0 => {
            let p = ["x\ny", "\t", "e\u{301}", "👨‍👩‍👧", "a\r\nb", "// q\n", "日本"];
            Event::Paste(p[r.n(p.len())].into())
        }
        1 => Event::Mouse(Mouse {
            kind: [MouseKind::Press, MouseKind::Drag, MouseKind::Release][r.n(3)],
            button: 0,
            col: r.n(ed.width + 2),
            row: r.n(ed.height + 1),
            mods: if r.n(4) == 0 { Mods::SHIFT } else { Mods::NONE },
        }),
        2 => ev(Code::Char(['x', '/', 'a'][r.n(3)]), Mods::CMD),
        3 => ev(Code::Tab, if r.n(2) == 0 { Mods::SHIFT } else { Mods::NONE }),
        _ => {
            let codes = [
                Code::Char('a'),
                Code::Char(' '),
                Code::Char('é'),
                Code::Char('👍'),
                Code::Enter,
                Code::Backspace,
                Code::Delete,
                Code::Left,
                Code::Right,
                Code::Up,
                Code::Down,
                Code::Home,
                Code::End,
                Code::Esc,
            ];
            let mods = [Mods::NONE, Mods::NONE, Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CMD, Mods::SHIFT | Mods::ALT];
            let code = codes[r.n(codes.len())];
            let mut m = mods[r.n(mods.len())];
            if matches!(code, Code::Char(_)) && m.base() != Mods::NONE {
                m = Mods::NONE;
            }
            ev(code, m)
        }
    }
}

#[test]
fn undo_gives_back_text_and_selection_in_order() {
    let dir = std::env::temp_dir().join(format!("nyx-undo-model-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut failures = Vec::new();
    // Each seed saves a few times; NYX_EDIT_SEEDS=60 for a longer run.
    let seeds: u64 = std::env::var("NYX_EDIT_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    for (ti, t) in TEXTS.iter().enumerate() {
        for seed in 1..=seeds {
            let mut r = Rng(seed * 6007 + ti as u64 * 31);
            let name = ["a.rs", "a.css", "a.py", "a.txt", "a.html"][r.n(5)];
            let path = dir.join(name);
            fs::write(&path, t).unwrap();
            let mut ed = Editor::new(Doc::open(&path).unwrap(), Options { wrap: Some(seed % 2 == 0), ..Options::default() });
            ed.resize(30, 8);
            let mut saved = ed.doc.rope.to_string();
            // Before and after each edit that changed the text.
            let mut pre: Vec<State> = Vec::new();
            let mut post: Vec<State> = Vec::new();
            let mut now = Instant::now();
            for _ in 0..150 {
                if r.n(25) == 0 {
                    assert!(ed.save());
                    saved = ed.doc.rope.to_string();
                    continue;
                }
                let e = random_event(&mut r, &ed);
                let before = state(&ed);
                now += Duration::from_millis(r.n(700) as u64);
                ed.handle(e.clone(), now);
                let after = state(&ed);
                if after.0 != before.0 {
                    pre.push(before);
                    post.push(after);
                }
                if ed.doc.rope != saved && !ed.modified() {
                    failures.push(format!("text {ti} seed {seed}: differs from the saved text but not modified after {e:?}"));
                }
            }
            // Undo all the way, each undo landing on an earlier `pre`.
            let mut at = pre.len();
            let mut undone = Vec::new();
            loop {
                ed.handle(ev(Code::Char('z'), Mods::CMD), now);
                if ed.message.as_ref().is_some_and(|m| m.0 == "Nothing to undo") {
                    break;
                }
                let s = state(&ed);
                match (0..at).rev().find(|&j| pre[j] == s) {
                    Some(j) => {
                        at = j;
                        undone.push(j);
                    }
                    None => {
                        let text_only = (0..at).rev().find(|&j| pre[j].0 == s.0);
                        failures.push(format!(
                            "text {ti} seed {seed} file {name}: undo gave a state not seen before an edit: sel {:?}; same text at {:?} had sel {:?}",
                            s.1,
                            text_only,
                            text_only.map(|j| pre[j].1)
                        ));
                        break;
                    }
                }
            }
            if at != 0 && !pre.is_empty() {
                failures.push(format!("text {ti} seed {seed}: undo stopped at edit {at}, not the first"));
                continue;
            }
            // Redo all the way, landing on `post` states in order.
            let mut last: Option<usize> = None;
            for &j in undone.iter().rev() {
                ed.handle(ev(Code::Char('z'), Mods::CMD | Mods::SHIFT), now);
                let s = state(&ed);
                let from = last.map_or(0, |l| l + 1);
                // The step undone landed on pre[j]: redo lands on the post
                // of the last edit before the next group's start.
                match (from..post.len()).find(|&k| post[k] == s && k >= j) {
                    Some(k) => last = Some(k),
                    None => {
                        failures.push(format!("text {ti} seed {seed}: redo gave a state not seen after an edit (sel {:?})", s.1));
                        break;
                    }
                }
            }
        }
    }
    fs::remove_dir_all(&dir).unwrap();
    failures.dedup();
    assert!(failures.is_empty(), "{} failures:\n{:#?}", failures.len(), &failures[..failures.len().min(12)]);
}
