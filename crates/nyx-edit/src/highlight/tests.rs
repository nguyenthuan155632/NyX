use super::*;
use crate::lang::{self, LANGUAGES, PLAIN};
use std::collections::HashMap;
use std::path::Path;

/// xorshift64*.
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

fn lang_of(file: &str) -> &'static Language {
    lang::detect(Path::new(file), "")
}

fn ready(lang: &'static Language, bytes: usize) -> Highlighter {
    let mut h = Highlighter::new(lang, bytes);
    assert!(h.wait_ready());
    h
}

fn all_spans(lang: &'static Language, rope: &Rope) -> Vec<Vec<Span>> {
    let mut h = ready(lang, rope.len_bytes());
    // The whole file first: `spans` alone gives up on a line that takes
    // longer than `CATCH_UP`, which a busy machine can make any line do.
    while h.work(rope, Duration::from_millis(10)) {}
    (0..rope.len_lines())
        .map(|i| h.spans(rope, i).expect("in reach").to_vec())
        .collect()
}

fn style_at(spans: &[Span], text: &str, needle: &str) -> Style {
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} not in {text}"));
    spans
        .iter()
        .find(|s| s.start <= at && at + needle.len() <= s.end)
        .map(|s| s.style)
        .unwrap_or_default()
}

fn fg(c: u32) -> Option<[u8; 3]> {
    Some([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

#[test]
fn every_syntax_exists() {
    let set = two_face::syntax::extra_newlines();
    for l in LANGUAGES {
        let name = l.syntax.expect("table rows have a syntax");
        assert!(
            set.find_syntax_by_name(name).is_some(),
            "{}: no syntax named {name:?}",
            l.name
        );
    }
    // And each one opens.
    for l in LANGUAGES {
        assert!(Highlighter::new(l, 10).wait_ready(), "{}", l.name);
    }
}

#[test]
fn theme_has_no_backgrounds() {
    let t = theme();
    assert!(t.settings.background.is_none());
    assert!(t.scopes.iter().all(|s| s.style.background.is_none()));
}

#[test]
fn palette() {
    let text = "fn main() { let x = \"s\"; // c }\n";
    let rope = Rope::from_str(text);
    let spans = all_spans(lang_of("a.rs"), &rope);
    let line = text.trim_end();
    let s = &spans[0];
    assert_eq!(
        style_at(s, line, "fn"),
        Style {
            fg: fg(VIOLET),
            ..Style::default()
        }
    );
    assert_eq!(
        style_at(s, line, "let"),
        Style {
            fg: fg(VIOLET),
            ..Style::default()
        }
    );
    assert_eq!(
        style_at(s, line, "main"),
        Style {
            fg: fg(BLUE),
            ..Style::default()
        }
    );
    assert_eq!(
        style_at(s, line, "\"s\""),
        Style {
            fg: fg(MINT),
            ..Style::default()
        }
    );
    assert_eq!(
        style_at(s, line, "// c }"),
        Style {
            fg: fg(MUTED),
            bold: false,
            italic: true
        }
    );
    assert_eq!(style_at(s, line, "x"), Style::default());
    // Spans are sorted, disjoint, inside the line.
    for w in s.windows(2) {
        assert!(w[0].end <= w[1].start);
    }
    assert!(s.iter().all(|sp| sp.start < sp.end && sp.end <= line.len()));
}

#[test]
fn palette_other_languages() {
    let check = |file: &str, text: &str, needle: &str, want: Style| {
        let rope = Rope::from_str(text);
        let spans = all_spans(lang_of(file), &rope);
        let line = text.lines().next().unwrap();
        assert_eq!(style_at(&spans[0], line, needle), want, "{file}: {needle}");
    };
    let c = |c: u32| Style {
        fg: fg(c),
        ..Style::default()
    };
    check("a.py", "def f(x): return 1.5 # c\n", "def", c(VIOLET));
    check("a.py", "def f(x): return 1.5 # c\n", "1.5", c(ORANGE));
    check(
        "a.ts",
        "class C extends D { m(): number { return null } }\n",
        "C",
        c(YELLOW),
    );
    check(
        "a.ts",
        "class C extends D { m(): number { return null } }\n",
        "number",
        c(YELLOW),
    );
    check("a.go", "func F(x int) error { return nil }\n", "F", c(BLUE));
    check(
        "a.md",
        "# Title\n",
        "Title",
        Style {
            fg: fg(BLUE),
            bold: true,
            italic: false,
        },
    );
    check(
        "a.md",
        "Some **bold** and `code`\n",
        "bold",
        Style {
            fg: None,
            bold: true,
            italic: false,
        },
    );
    check("a.md", "Some **bold** and `code`\n", "code", c(MINT));
    check("a.md", "- item\n", "-", c(VIOLET));
    check("a.md", "see [x](http://y)\n", "http://y", c(BLUE));
    check("a.html", "<a href=\"z\">t</a>\n", "a", c(VIOLET));
    check("a.html", "<a href=\"z\">t</a>\n", "href", c(YELLOW));
    check("a.html", "<a href=\"z\">t</a>\n", "\"z\"", c(MINT));
    check("a.diff", "+new\n", "new", c(MINT));
    check("a.diff", "-old\n", "old", c(CORAL));
    check("a.diff", "@@ -1 +1 @@\n", "@@", c(VIOLET));
    check("a.json", "{\"k\": true}\n", "true", c(ORANGE));
    check("a.css", "a { color: red; }\n", "color", c(BLUE));
    check(
        "a.sql",
        "SELECT 1 -- c\n",
        "-- c",
        Style {
            fg: fg(MUTED),
            bold: false,
            italic: true,
        },
    );
}

#[test]
fn plain_and_huge_files_never_highlight() {
    let mut h = Highlighter::new(&PLAIN, 10);
    assert!(!h.wait_ready());
    let rope = Rope::from_str("x\n");
    assert!(h.spans(&rope, 0).is_none());
    assert!(!h.work(&rope, Duration::from_millis(1)));

    let mut h = Highlighter::new(lang_of("a.rs"), MAX_FILE_BYTES + 1);
    assert!(!h.wait_ready());
    assert!(h.spans(&Rope::from_str("fn x() {}\n"), 0).is_none());
}

#[test]
fn long_line_is_unstyled_and_keeps_state() {
    let long = format!("let s = \"{}\";", "a".repeat(MAX_LINE_BYTES));
    // The long line opens a block comment; it must not leak into the next line.
    let text = format!("fn a() {{}}\n{long} /*\nfn b() {{}}\n");
    let rope = Rope::from_str(&text);
    let spans = all_spans(lang_of("a.rs"), &rope);
    assert!(spans[1].is_empty());
    assert_eq!(
        style_at(&spans[2], "fn b() {}", "fn"),
        Style {
            fg: fg(VIOLET),
            ..Style::default()
        }
    );
}

#[test]
fn catch_up_limit_then_work() {
    // Far more than `CATCH_UP` lets `spans` parse.
    let src = rust_source(20_000);
    let rope = Rope::from_str(&src);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    let far = rope.len_lines() - 5;
    while h.highlighted_lines() < 10 {
        h.work(&rope, Duration::from_millis(1));
    }
    assert!(h.spans(&rope, far).is_none());
    // Given up: no more tries until `work` comes near.
    let t = Instant::now();
    assert!(h.spans(&rope, far + 1).is_none());
    assert!(t.elapsed() < CATCH_UP);
    // Lines already coloured still come.
    assert!(h.spans(&rope, 3).is_some());
    while h.work(&rope, Duration::from_millis(5)) {}
    let dirty = h.take_dirty().expect("work coloured lines");
    assert!(dirty.contains(&far));
    assert!(h.spans(&rope, far).is_some());
    let fresh = all_spans(lang_of("a.rs"), &rope);
    assert_eq!(h.spans(&rope, far).unwrap(), &fresh[far][..]);
}

#[test]
fn crlf_and_last_line() {
    let rope = Rope::from_str("let a = 1;\r\nlet b = 2;");
    let spans = all_spans(lang_of("a.rs"), &rope);
    assert!(spans[0].iter().all(|s| s.end <= "let a = 1;".len()));
    assert!(!spans[1].is_empty());
}

fn rust_source(lines: usize) -> String {
    let chunk = [
        "/// Docs for the thing.",
        "#[derive(Debug, Clone)]",
        "pub struct Thing<'a> {",
        "    name: &'a str, // the name",
        "    count: u32,",
        "}",
        "",
        "impl<'a> Thing<'a> {",
        "    pub fn new(name: &'a str) -> Self {",
        "        let s = \"a \\\"quoted\\\" string\";",
        "        /* block",
        "           comment */",
        "        let r = r#\"raw \"string\"\"#;",
        "        Thing { name, count: 0x1f + 3 }",
        "    }",
        "}",
    ];
    let mut out = String::new();
    let mut i = 0;
    while i < lines {
        out.push_str(chunk[i % chunk.len()]);
        out.push('\n');
        i += 1;
    }
    out
}

fn python_source() -> String {
    let chunk = [
        "import os",
        "",
        "@decorator",
        "class Thing(Base):",
        "    \"\"\"Docstring",
        "    spanning lines.\"\"\"",
        "    def run(self, x: int) -> str:",
        "        s = f\"value {x!r}\"  # comment",
        "        t = '''triple",
        "        single'''",
        "        return s + r\"\\d+\"",
    ];
    chunk
        .iter()
        .cycle()
        .take(220)
        .map(|l| format!("{l}\n"))
        .collect()
}

fn markdown_source() -> String {
    let chunk = [
        "# Heading",
        "",
        "Some **bold** and *italic* text with `code` and a [link](http://x).",
        "",
        "- item one",
        "- item two",
        "",
        "```rust",
        "fn main() { let x = \"s\"; }",
        "```",
        "",
        "> a quote",
        "<!-- comment -->",
    ];
    chunk
        .iter()
        .cycle()
        .take(220)
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Random edits through a rope; the cache and what the caller painted stay right.
fn fuzz(file: &str, text: String, seed: u64) {
    let lang = lang_of(file);
    let tokens = [
        "/*", "*/", "\"", "\"\"\"", "'''", "\n", "x", " ", "{", "}", "//", "#", "`", "```",
        "'", "<!--", "-->", "fn ", "*", "\n\n",
    ];
    let mut rng = Rng(seed);
    let mut rope = Rope::from_str(&text);
    let mut h = ready(lang, rope.len_bytes());
    // What the caller has on screen, by line.
    let mut painted: HashMap<usize, Vec<Span>> = HashMap::new();

    fn refresh(h: &mut Highlighter, rope: &Rope, painted: &mut HashMap<usize, Vec<Span>>) {
        while let Some(d) = h.take_dirty() {
            for l in d {
                if let Some(p) = painted.get_mut(&l)
                    && let Some(s) = h.spans(rope, l)
                {
                    *p = s.to_vec();
                }
            }
        }
    }

    fn shift(painted: &mut HashMap<usize, Vec<Span>>, line: usize, old: usize, new: usize) {
        *painted = painted
            .drain()
            .filter(|(l, _)| *l < line || *l >= line + old)
            .map(|(l, s)| {
                if l >= line + old {
                    (l + new - old, s)
                } else {
                    (l, s)
                }
            })
            .collect();
    }

    for _ in 0..200 {
        let chars = rope.len_chars();
        match rng.below(10) {
            0..=4 => {
                let at = rng.below(chars + 1);
                let t = tokens[rng.below(tokens.len())];
                let line = rope.char_to_line(at);
                rope.insert(at, t);
                let n = t.matches('\n').count();
                h.edited(line, 1, 1 + n);
                shift(&mut painted, line, 1, 1 + n);
            }
            5..=7 if chars > 0 => {
                let a = rng.below(chars);
                let b = (a + 1 + rng.below(4)).min(chars);
                let (la, lb) = (rope.char_to_line(a), rope.char_to_line(b));
                rope.remove(a..b);
                h.edited(la, lb - la + 1, 1);
                shift(&mut painted, la, lb - la + 1, 1);
            }
            8 if rope.len_lines() > 2 => {
                // Remove a whole line, reported as replaced by nothing.
                let l = rng.below(rope.len_lines() - 1);
                let (a, b) = (rope.line_to_char(l), rope.line_to_char(l + 1));
                rope.remove(a..b);
                h.edited(l, 1, 0);
                shift(&mut painted, l, 1, 0);
            }
            _ => {
                // Insert a whole line before another, reported as a pure insertion.
                let l = rng.below(rope.len_lines());
                let t = ["/* open", "*/", "\"\"\"", "x = 1", "```"][rng.below(5)];
                rope.insert(rope.line_to_char(l), &format!("{t}\n"));
                h.edited(l, 0, 1);
                shift(&mut painted, l, 0, 1);
            }
        }
        let n = rope.len_lines();
        let top = rng.below(n);
        let frame = rng.below(2) == 0;
        if frame {
            h.begin_frame();
        }
        for l in top..(top + 30).min(n) {
            match h.spans(&rope, l) {
                Some(s) => {
                    painted.insert(l, s.to_vec());
                }
                None => {
                    painted.remove(&l);
                }
            }
        }
        if frame {
            h.end_frame();
        }
        if rng.below(3) == 0 {
            h.work(&rope, Duration::from_micros(rng.below(300) as u64));
        }
        refresh(&mut h, &rope, &mut painted);
    }
    while h.work(&rope, Duration::from_millis(10)) {}
    refresh(&mut h, &rope, &mut painted);

    let fresh = all_spans(lang, &rope);
    assert_eq!(h.highlighted_lines(), rope.len_lines());
    for (i, want) in fresh.iter().enumerate() {
        assert_eq!(
            h.spans(&rope, i).unwrap(),
            &want[..],
            "{file} seed {seed}: line {i}: {:?}",
            rope.line(i)
        );
    }
    for (l, s) in &painted {
        assert_eq!(
            s, &fresh[*l],
            "{file} seed {seed}: painted line {l} is stale"
        );
    }
}

#[test]
fn incremental_equals_full_rust() {
    for seed in 1..=4 {
        fuzz("a.rs", rust_source(300), seed * 7919);
    }
}

#[test]
fn incremental_equals_full_python() {
    for seed in 1..=4 {
        fuzz("a.py", python_source(), seed * 104_729);
    }
}

#[test]
fn incremental_equals_full_markdown() {
    for seed in 1..=4 {
        fuzz("a.md", markdown_source(), seed * 1_299_709);
    }
}

#[test]
fn block_comment_recolours_below_and_converges() {
    let src = rust_source(400);
    let mut rope = Rope::from_str(&src);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    for l in 0..60 {
        h.spans(&rope, l);
    }
    while h.work(&rope, Duration::from_millis(10)) {}
    h.take_dirty();
    // Open a comment on line 20: everything below changes.
    let at = rope.line_to_char(20);
    rope.insert(at, "/*");
    h.edited(20, 1, 1);
    for l in 20..60 {
        h.spans(&rope, l);
    }
    while h.work(&rope, Duration::from_millis(10)) {}
    let d = h.take_dirty().expect("lines below changed");
    assert!(d.start <= 60 && d.end >= 390, "{d:?}");
    // Close it again on the next line: converges back quickly.
    let at = rope.line_to_char(21);
    rope.insert(at, "*/");
    h.edited(21, 1, 1);
    h.spans(&rope, 21);
    assert!(h.highlighted_lines() > 21);
    while h.work(&rope, Duration::from_millis(10)) {}
    let fresh = all_spans(lang_of("a.rs"), &rope);
    for (i, want) in fresh.iter().enumerate() {
        assert_eq!(h.spans(&rope, i).unwrap(), &want[..], "line {i}");
    }
}

#[test]
fn whole_text() {
    let rust = lang_of("a.rs");
    let text = "fn main() {\r\n    let s = \"/*\";\n}\n";
    let lines = highlight_text(rust, text).unwrap();
    assert_eq!(lines.len(), 3);
    // The same spans the incremental highlighter gives.
    let rope = Rope::from_str(&text.replace("\r\n", "\n"));
    let want = all_spans(rust, &rope);
    assert_eq!(&lines[..], &want[..3]);
    let kw = &lines[0][0];
    assert_eq!((kw.start, kw.end), (0, 2));
    assert!(kw.style.fg.is_some());
    // The string does not open a comment for the next line.
    assert!(lines[2].iter().all(|s| s.end <= 1));
    // Long lines get no spans; the next line still does.
    let long = format!("let x = \"{}\";\nfn f() {{}}", "a".repeat(MAX_LINE_BYTES));
    let lines = highlight_text(rust, &long).unwrap();
    assert!(lines[0].is_empty());
    assert!(!lines[1].is_empty());
    assert_eq!(highlight_text(rust, "").unwrap().len(), 0);
    assert!(highlight_text(&PLAIN, "fn main() {}").is_none());
    let big = "a".repeat(MAX_FILE_BYTES + 1);
    assert!(highlight_text(rust, &big).is_none());
}

#[test]
fn typing_converges_at_once() {
    let src = rust_source(10_000);
    let mut rope = Rope::from_str(&src);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    while h.work(&rope, Duration::from_millis(50)) {}
    h.take_dirty();
    let at = rope.line_to_char(5003) + 8;
    rope.insert(at, "y");
    h.edited(5003, 1, 1);
    h.spans(&rope, 5003);
    // One line parsed, then the state matched the cached one.
    assert_eq!(h.highlighted_lines(), rope.len_lines());
    assert_eq!(h.take_dirty(), None);
}

/// What a fresh highlighter gives for every line of `rope`.
fn fresh(file: &str, rope: &Rope) -> Vec<Vec<Span>> {
    all_spans(lang_of(file), rope)
}

fn finish_work(h: &mut Highlighter, rope: &Rope) {
    while h.work(rope, Duration::from_millis(20)) {}
}

fn assert_fresh(h: &mut Highlighter, file: &str, rope: &Rope) {
    let want = fresh(file, rope);
    assert_eq!(h.highlighted_lines(), rope.len_lines());
    for (i, w) in want.iter().enumerate() {
        assert_eq!(h.spans(rope, i).unwrap(), &w[..], "line {i}: {:?}", rope.line(i));
    }
}

#[test]
fn cache_is_small_per_line() {
    let src = rust_source(20_000);
    let rope = Rope::from_str(&src);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    finish_work(&mut h, &rope);
    let per_line = h.cache_bytes() / rope.len_lines();
    // About 1.6 KB a line when every line kept its own state and spans as `Span`s.
    assert!(per_line < 200, "{per_line} bytes a line");
    // Lines that start alike share one state.
    let distinct: usize = h.states.values().map(Vec::len).sum();
    assert!(distinct < 100, "{distinct} states");
}

#[test]
fn work_does_not_wait_for_a_slow_line() {
    // A long word costs the Rust grammar tens of milliseconds a parse.
    let mut text = rust_source(50);
    text.push_str(&format!("let {} = 1;\n", "abcdefghij".repeat(150)));
    text.push_str(&rust_source(50));
    let rope = Rope::from_str(&text);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    let mut worst = Duration::ZERO;
    loop {
        let t = Instant::now();
        let more = h.work(&rope, Duration::ZERO);
        worst = worst.max(t.elapsed());
        if !more {
            break;
        }
        if h.waiting() {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    let bound = if cfg!(debug_assertions) { 20 } else { 2 };
    assert!(worst < Duration::from_millis(bound), "work took {worst:?}");
    assert_fresh(&mut h, "a.rs", &rope);
}

#[test]
fn edits_while_the_thread_parses_keep_colours_right() {
    let src = rust_source(6000);
    let mut rope = Rope::from_str(&src);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    let mut rng = Rng(77);
    for round in 0..60 {
        // A job under way, then an edit above it, inside it or below it.
        h.work(&rope, Duration::from_micros(300));
        let n = rope.len_lines();
        let line = match round % 3 {
            0 => rng.below(h.highlighted_lines().max(1)),
            1 => (h.highlighted_lines() + rng.below(200)).min(n - 1),
            _ => (h.highlighted_lines() + JOB_LINES + rng.below(500)).min(n - 1),
        };
        match rng.below(4) {
            0 => {
                // Delete a run of lines across what the thread works on.
                let k = (1 + rng.below(300)).min(n - 1 - line);
                let (a, b) = (rope.line_to_char(line), rope.line_to_char(line + k));
                rope.remove(a..b);
                h.edited(line, k, 0);
            }
            1 => {
                let at = rope.line_to_char(line);
                rope.insert(at, "/* open\n");
                h.edited(line, 1, 2);
            }
            2 => {
                let at = rope.line_to_char(line);
                rope.insert(at, "*/");
                h.edited(line, 1, 1);
            }
            _ => {
                let at = rope.line_to_char(line);
                rope.insert(at, "\"");
                h.edited(line, 1, 1);
            }
        }
        if rng.below(2) == 0 {
            h.begin_frame();
            for l in line.saturating_sub(5)..(line + 30).min(rope.len_lines()) {
                h.spans(&rope, l);
            }
            h.end_frame();
        }
    }
    finish_work(&mut h, &rope);
    assert_fresh(&mut h, "a.rs", &rope);
}

#[test]
fn enter_keeps_the_colours_of_a_long_line() {
    let long = format!("    let s = \"{}\"; // note", "a b ".repeat(100));
    let text = format!("fn f() {{\n{long}\n}}\n");
    let mut rope = Rope::from_str(&text);
    let mut h = ready(lang_of("a.rs"), rope.len_bytes());
    finish_work(&mut h, &rope);
    let before = h.spans(&rope, 1).unwrap().to_vec();
    assert!(!before.is_empty());
    // Enter at the end of the line.
    let at = rope.line_to_char(1) + long.chars().count();
    rope.insert(at, "\n");
    h.edited(1, 1, 2);
    h.begin_frame();
    // Left to the thread; meanwhile the line shows what it had.
    assert_eq!(h.spans(&rope, 1).unwrap(), &before[..]);
    h.end_frame();
    finish_work(&mut h, &rope);
    assert_fresh(&mut h, "a.rs", &rope);
}

#[test]
fn packed_spans_round_trip() {
    let text = markdown_source() + &python_source();
    let rope = Rope::from_str(&text);
    let mut h = ready(lang_of("a.md"), rope.len_bytes());
    finish_work(&mut h, &rope);
    assert_fresh(&mut h, "a.md", &rope);
    let whole = highlight_text(lang_of("a.md"), &text).unwrap();
    for (i, w) in whole.iter().enumerate() {
        assert_eq!(h.spans(&rope, i).unwrap(), &w[..], "line {i}");
    }
}
