//! Incremental colouring through the editor. Random edits
//! (pastes of the tokens that open and close nested contexts, typing,
//! deletes, undo and redo), with spans asked for here and there and
//! background work in slices, must end with every line coloured exactly
//! as a fresh highlighter colours the final text.

use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::highlight::Highlighter;
use nyx_edit::input::{Code, Event, Key, Mods};

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const CASES: &[(&str, &str, &[&str])] = &[
    (
        "a.html",
        "<html>\n<head>\n<style>\nbody { color: red; }\n</style>\n<script>\nlet a = `x ${1} y`;\n</script>\n</head>\n<body>\n<p class=\"x\">hi</p>\n</body>\n</html>\n",
        &["<script>", "</script>", "<style>", "</style>", "<!--", "-->", "\"", "`", "${", "}", "\n", "/*", "*/"],
    ),
    (
        "a.js",
        "const a = 1;\nfunction f(x) {\n  return `t ${x} u`;\n}\n// c\nlet r = /a+b/g;\n",
        &["/*", "*/", "`", "${", "}", "\"", "'", "/", "\n", "//"],
    ),
    (
        "a.md",
        "# Title\n\ntext *em* and **bold**\n\n```rust\nfn main() {}\n```\n\n- item\n> quote\n",
        &["```", "```rust\n", "\n", "*", "`", "<!--", "-->", "# ", "\n\n"],
    ),
    (
        "a.py",
        "def f(x):\n    \"\"\"doc\n    more\"\"\"\n    return x  # c\n\ns = f'{x} y'\n",
        &["\"\"\"", "'''", "\"", "'", "#", "\n", "f'", "{", "}"],
    ),
];

#[test]
fn incremental_colours_equal_a_fresh_highlighter() {
    let mut failures = Vec::new();
    for (name, text, tokens) in CASES {
        for seed in 1..25u64 {
            let mut r = Rng(seed * 2654435761 + name.len() as u64);
            let doc = Doc::from_bytes((*name).into(), text.as_bytes().to_vec()).unwrap();
            let mut ed = Editor::new(doc, Options::default());
            ed.resize(80, 12);
            assert!(ed.hl.wait_ready());
            for _ in 0..120 {
                let len = ed.doc.rope.len_chars();
                // Somewhere random.
                if r.n(2) == 0 {
                    let a = r.n(len + 1);
                    let b = if r.n(4) == 0 { r.n(len + 1) } else { a };
                    ed.sel = nyx_edit::editor::Sel { anchor: a, head: b };
                }
                let e = match r.n(8) {
                    0..=2 => Event::Paste(tokens[r.n(tokens.len())].to_string()),
                    3 => Event::Key(Key::new(Code::Char('x'), Mods::NONE)),
                    4 => Event::Key(Key::new(Code::Backspace, Mods::NONE)),
                    5 => Event::Key(Key::new(Code::Delete, Mods::NONE)),
                    6 => Event::Key(Key::new(Code::Char('z'), Mods::CMD)),
                    _ => Event::Key(Key::new(Code::Char('z'), Mods::CMD | Mods::SHIFT)),
                };
                ed.handle(e, Instant::now());
                let rope = ed.doc.rope.clone();
                match r.n(3) {
                    0 => {
                        let lines = rope.len_lines();
                        for _ in 0..3 {
                            let _ = ed.hl.spans(&rope, r.n(lines));
                        }
                    }
                    1 => {
                        ed.hl.work(&rope, Duration::from_micros(200));
                    }
                    _ => {}
                }
            }
            let rope = ed.doc.rope.clone();
            while ed.hl.work(&rope, Duration::from_millis(50)) {}
            let mut fresh = Highlighter::new(ed.lang, rope.len_bytes());
            assert!(fresh.wait_ready());
            for line in 0..rope.len_lines() {
                let got = ed.hl.spans(&rope, line).map(|s| s.to_vec());
                let want = fresh.spans(&rope, line).map(|s| s.to_vec());
                if got != want {
                    failures.push(format!("{name} seed {seed} line {line}: {:?}", rope.line(line).to_string()));
                    break;
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
