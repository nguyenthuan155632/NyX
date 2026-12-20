//! Pathological inputs, timed. Each test fails when one keystroke (or one
//! frame) takes longer than a budget a person would notice as a hang. The
//! budgets hold in release builds only, so the file is empty in debug:
//! `cargo test --release -p nyx-edit --test perf -- --test-threads=1`.
//! The slowest tests are ignored by default; see docs/performance.md.
#![cfg(not(debug_assertions))]

use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Code, Event, Key, Mods};
use nyx_edit::view::Screen;

fn editor(name: &str, text: String, wrap: Option<bool>) -> Editor {
    let doc = Doc::from_bytes(name.into(), text.into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap, ..Options::default() });
    ed.resize(120, 40);
    ed
}

fn key(ed: &mut Editor, code: Code, mods: Mods) {
    ed.handle(Event::Key(Key::new(code, mods)), Instant::now());
}

fn work(ed: &mut Editor, slice: Duration) {
    let rope = ed.doc.rope.clone();
    ed.hl.work(&rope, slice);
}

/// The slowest of `n` keystrokes `k`, each followed by a frame.
fn slowest(ed: &mut Editor, screen: &mut Screen, n: usize, k: impl Fn(&mut Editor)) -> Duration {
    let mut out = Vec::new();
    screen.draw(ed, &mut out);
    let mut worst = Duration::ZERO;
    for _ in 0..n {
        let t = Instant::now();
        k(ed);
        out.clear();
        screen.draw(ed, &mut out);
        worst = worst.max(t.elapsed());
    }
    worst
}

/// A file opened and shown at its top for a few frames, the event loop
/// colouring a slice between them, as NyX does after opening.
fn shown_at_the_top(ed: &mut Editor, screen: &mut Screen) {
    assert!(ed.hl.wait_ready());
    let mut out = Vec::new();
    for _ in 0..5 {
        out.clear();
        screen.draw(ed, &mut out);
        work(ed, Duration::from_millis(4));
    }
}

fn line_of_5_mb() -> String {
    "abcdefghij ".repeat(5 * 1024 * 1024 / 11)
}

/// A 5 MB file of one line (minified JSON, a log line, a data URI) opened
/// as text, which wraps: typing at its end lays out only the rows near it.
#[test]
fn typing_at_the_end_of_a_5_mb_line_wrapped() {
    let mut ed = editor("big.txt", line_of_5_mb(), Some(true));
    let mut screen = Screen::new(String::new());
    key(&mut ed, Code::Down, Mods::CMD);
    let worst = slowest(&mut ed, &mut screen, 5, |ed| key(ed, Code::Char('x'), Mods::NONE));
    println!("5 MB line, wrapped: slowest keystroke + frame {worst:?}");
    assert!(worst < Duration::from_millis(20), "one keystroke took {worst:?}");
}

/// The same line not wrapped (code scrolls sideways): columns come from
/// marks along the line, the frame reads only what shows.
#[test]
fn typing_at_the_end_of_a_5_mb_line_not_wrapped() {
    let mut ed = editor("big.json", line_of_5_mb(), Some(false));
    let mut screen = Screen::new(String::new());
    key(&mut ed, Code::Down, Mods::CMD);
    let worst = slowest(&mut ed, &mut screen, 5, |ed| key(ed, Code::Char('x'), Mods::NONE));
    println!("5 MB line, not wrapped: slowest keystroke + frame {worst:?}");
    assert!(worst < Duration::from_millis(20), "one keystroke took {worst:?}");
}

/// Moving the cursor along a 5 MB line, wrapped and not.
#[test]
fn moving_in_a_5_mb_line() {
    for wrap in [true, false] {
        let mut ed = editor("big.txt", line_of_5_mb(), Some(wrap));
        let mut screen = Screen::new(String::new());
        key(&mut ed, Code::Down, Mods::CMD);
        let worst = slowest(&mut ed, &mut screen, 5, |ed| key(ed, Code::Left, Mods::NONE));
        println!("5 MB line, wrap {wrap}: slowest ← + frame {worst:?}");
        assert!(worst < Duration::from_millis(20), "wrap {wrap}: one keystroke took {worst:?}");
        let worst = slowest(&mut ed, &mut screen, 5, |ed| key(ed, Code::Left, Mods::ALT));
        println!("5 MB line, wrap {wrap}: slowest ⌥← + frame {worst:?}");
        assert!(worst < Duration::from_millis(20), "wrap {wrap}: one keystroke took {worst:?}");
    }
}

/// Minified JavaScript just under the per-line limit for colours, many
/// lines of it, jumped to the end before the background colouring got
/// there: the frame catches up for `CATCH_UP` at most, then leaves it to
/// the background.
#[test]
fn jumping_to_the_end_of_long_minified_lines() {
    let unit = "function(a,b){return a.map(function(c){return c+\"x\"+/re[g]+x/.test(b)?{k:[1,2,3]}:null})};";
    let line: String = unit.repeat(4900 / unit.len());
    let text: String = std::iter::repeat_n(format!("{line}\n"), 1000).collect();
    let mut ed = editor("app.min.js", text, Some(false));
    let mut screen = Screen::new(String::new());
    shown_at_the_top(&mut ed, &mut screen);
    let t = Instant::now();
    key(&mut ed, Code::Down, Mods::CMD);
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let took = t.elapsed();
    println!("⌘↓ in 1000 lines of 4.9 KB minified JS: {took:?}");
    assert!(took < Duration::from_millis(50), "the frame after ⌘↓ took {took:?}");
}

/// An ordinary 4.5 MB JavaScript file (short lines), ⌘↓ right after it
/// opened.
#[test]
fn jumping_to_the_end_of_an_ordinary_big_js_file() {
    let unit = "  const value = items.filter((x) => x.id !== id).map((x) => ({ ...x, n: x.n + 1 }));\n";
    let text: String = unit.repeat(4_500_000 / unit.len());
    let mut ed = editor("bundle.js", text, Some(false));
    let mut screen = Screen::new(String::new());
    shown_at_the_top(&mut ed, &mut screen);
    let t = Instant::now();
    key(&mut ed, Code::Down, Mods::CMD);
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let took = t.elapsed();
    println!("⌘↓ in a 4.5 MB ordinary JS file: {took:?}");
    assert!(took < Duration::from_millis(50), "the frame after ⌘↓ took {took:?}");
}

/// The event loop's rhythm with the view at the end of a big file that is
/// not coloured that far yet: a 4 ms slice of background colouring, then
/// a keystroke and its frame, again and again. Each slice moves the
/// coloured part on; the frames must not parse their way to the view.
#[test]
fn frames_at_the_end_of_a_big_file_while_it_is_coloured() {
    let unit = "  const value = items.filter((x) => x.id !== id).map((x) => ({ ...x, n: x.n + 1 }));\n";
    let text: String = unit.repeat(4_500_000 / unit.len());
    let mut ed = editor("bundle.js", text, Some(false));
    let mut screen = Screen::new(String::new());
    shown_at_the_top(&mut ed, &mut screen);
    key(&mut ed, Code::Down, Mods::CMD);
    let mut out = Vec::new();
    let mut worst = Duration::ZERO;
    for _ in 0..20 {
        work(&mut ed, Duration::from_millis(4));
        let t = Instant::now();
        key(&mut ed, Code::Right, Mods::NONE);
        out.clear();
        screen.draw(&mut ed, &mut out);
        worst = worst.max(t.elapsed());
    }
    println!("20 frames at the end of a 4.5 MB JS file: worst {worst:?}");
    assert!(worst < Duration::from_millis(30), "a frame took {worst:?}");
}

/// The same, typing: each key edits a line far below the coloured part.
#[test]
fn typing_at_the_end_of_a_big_file_while_it_is_coloured() {
    let unit = "  const value = items.filter((x) => x.id !== id).map((x) => ({ ...x, n: x.n + 1 }));\n";
    let text: String = unit.repeat(4_500_000 / unit.len());
    let mut ed = editor("bundle.js", text, Some(false));
    let mut screen = Screen::new(String::new());
    shown_at_the_top(&mut ed, &mut screen);
    key(&mut ed, Code::Down, Mods::CMD);
    key(&mut ed, Code::Up, Mods::NONE);
    let mut out = Vec::new();
    let mut worst = Duration::ZERO;
    for c in "the quick brown fox".chars() {
        work(&mut ed, Duration::from_millis(4));
        let t = Instant::now();
        key(&mut ed, Code::Char(c), Mods::NONE);
        out.clear();
        screen.draw(&mut ed, &mut out);
        worst = worst.max(t.elapsed());
    }
    println!("typing at the end of a 4.5 MB JS file being coloured: worst {worst:?}");
    assert!(worst < Duration::from_millis(30), "a keystroke took {worst:?}");
}

/// One line of 4.9 KB minified JS: what asking for its colours costs.
#[test]
fn one_long_minified_line() {
    let unit = "function(a,b){return a.map(function(c){return c+\"x\"+/re[g]+x/.test(b)?{k:[1,2,3]}:null})};";
    let line: String = unit.repeat(4900 / unit.len());
    let mut ed = editor("one.min.js", format!("{line}\n"), Some(false));
    assert!(ed.hl.wait_ready());
    // Compile the grammar's patterns first, as any earlier line would.
    let _ = nyx_edit::highlight::highlight_text(ed.lang, &format!("{}\n", &line[..200]));
    let t = Instant::now();
    let n = ed.hl.spans(&ed.doc.rope.clone(), 0).map(|s| s.len());
    let took = t.elapsed();
    println!("one 4.9 KB minified JS line: {took:?}, {n:?} spans");
    // A first parse costs about `SLOW_LINE` at most; later ones go to `work`.
    assert!(took < Duration::from_millis(60), "one line took {took:?}");
}

/// Typing in the find field of a 100 MB file: every character searches
/// the whole text again.
#[test]
fn typing_in_find_in_a_100_mb_file() {
    let text: String = "the quick brown fox jumps over the lazy dog\n".repeat(100 * 1024 * 1024 / 44);
    let mut ed = editor("big.log", text, Some(false));
    let mut screen = Screen::new(String::new());
    key(&mut ed, Code::Char('f'), Mods::CMD);
    let worst = slowest(&mut ed, &mut screen, 3, |ed| key(ed, Code::Char('q'), Mods::NONE));
    println!("find in 100 MB: slowest character {worst:?}");
    assert!(worst < Duration::from_millis(300), "one character in the find field took {worst:?}");
}

/// The same with one non-ASCII character in the file: case folding is
/// done block by block, so one accent costs no more than plain ASCII.
#[test]
fn typing_in_find_in_a_100_mb_file_with_one_accent() {
    let mut text: String = "the quick brown fox jumps over the lazy dog\n".repeat(100 * 1024 * 1024 / 44);
    text.push_str("café\n");
    let mut ed = editor("big.log", text, Some(false));
    let mut screen = Screen::new(String::new());
    key(&mut ed, Code::Char('f'), Mods::CMD);
    let worst = slowest(&mut ed, &mut screen, 3, |ed| key(ed, Code::Char('q'), Mods::NONE));
    println!("find in 100 MB with an accent: slowest character {worst:?}");
    assert!(worst < Duration::from_millis(300), "one character in the find field took {worst:?}");
}

/// ⌘S on a 200 MB file. Writes 200 MB to the temporary directory.
#[test]
#[ignore = "writes 200 MB; run with --ignored"]
fn saving_a_200_mb_file() {
    let dir = std::env::temp_dir().join(format!("nyx-perf-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.log");
    std::fs::write(&path, "the quick brown fox jumps over the lazy dog\n".repeat(200 * 1024 * 1024 / 44)).unwrap();
    let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
    ed.resize(120, 40);
    key(&mut ed, Code::Char('x'), Mods::NONE);
    let t = Instant::now();
    assert!(ed.save());
    let took = t.elapsed();
    std::fs::remove_dir_all(&dir).unwrap();
    println!("⌘S of 200 MB: {took:?}");
    assert!(took < Duration::from_millis(1000), "⌘S took {took:?}");
}

/// Lines that make syntect slow (nested contexts, regex-heavy grammars),
/// just under the colour limit, one per grammar: asking for one costs at
/// most a timed look at its start before it is left unstyled.
#[test]
fn adversarial_lines_per_grammar() {
    let n = nyx_edit::highlight::MAX_LINE_BYTES - 10;
    let fill = |unit: &str| unit.repeat(n / unit.len());
    let cases: Vec<(&str, String)> = vec![
        ("a.md", fill("*a **b _c __d `e ")),
        ("a.md", fill("[a](b \"c\") ")),
        ("a.md", fill("<")),
        ("a.js", fill("(")),
        ("a.js", fill("[{(")),
        ("a.js", fill("a/b/c/")),
        ("a.js", fill("`${`${")),
        ("a.rb", fill("/a\\/b/ =~ ")),
        ("a.pl", fill("s/a/b/g; ")),
        ("a.pl", fill("m/a/ && ")),
        ("a.yaml", fill("- [a, {b: c}] ")),
        ("a.html", fill("<a href=\"x\" ")),
        ("a.css", fill("a{b:c}")),
        ("a.tex", fill("\\a{\\b[")),
        ("a.py", fill("f'{x!r:>{w}}' ")),
        ("a.rs", fill("<'a, ")),
        ("a.sh", fill("$(\"${a:-")),
        ("a.c", fill("#define X(a) ")),
        ("a.json", fill("[")),
        ("a.xml", fill("<!DOCTYPE ")),
        ("a.sql", fill("'a'||")),
    ];
    let mut worst = (Duration::ZERO, String::new());
    for (name, line) in cases {
        let mut ed = editor(name, format!("{line}\nafter\n"), Some(false));
        if !ed.hl.wait_ready() {
            continue;
        }
        let rope = ed.doc.rope.clone();
        // Compile the grammar's patterns first, as any earlier line would.
        let _ = nyx_edit::highlight::highlight_text(ed.lang, &format!("{}\n", &line[..200]));
        let t = Instant::now();
        let _ = ed.hl.spans(&rope, 1);
        let took = t.elapsed();
        println!("{name} {:?}: {took:?}", &line[..12]);
        if took > worst.0 {
            worst = (took, format!("{name} {:?}", &line[..12]));
        }
    }
    println!("worst {worst:?}");
    assert!(worst.0 < Duration::from_millis(60), "the slowest line: {worst:?}");
}

/// Typing in a long line under the colour limit: a line too slow to parse
/// is not parsed again on every keystroke.
#[test]
fn typing_in_a_long_coloured_line() {
    for (name, unit) in [
        ("a.pl", "s/a/b/g; "),
        ("a.pl", "m/a/ && "),
        ("app.min.js", "function(a,b){return a.map(function(c){return c+\"x\"})};"),
        ("a.js", "("),
        ("a.css", "a{b:c}"),
    ] {
        let line = unit.repeat(4900 / unit.len());
        let mut ed = editor(name, format!("{line}\nnext\n"), Some(false));
        assert!(ed.hl.wait_ready());
        let mut screen = Screen::new(String::new());
        key(&mut ed, Code::End, Mods::NONE);
        let worst = slowest(&mut ed, &mut screen, 5, |ed| key(ed, Code::Char('x'), Mods::NONE));
        println!("{name} {unit:?}: typing at the end of a 4.9 KB line: slowest keystroke {worst:?}");
        assert!(worst < Duration::from_millis(30), "{name}: one keystroke took {worst:?}");
    }
}

/// Ordinary lines keep their colours: the time limits only cut in on
/// lines that are long and slow.
#[test]
fn ordinary_long_lines_keep_their_colours() {
    let js = "const total = items.filter((item) => item.price > 10).map((item) => item.price * 2).reduce((a, b) => a + b, 0); ".repeat(8);
    let md = "Some **bold** words and `code` with a [link](http://example.com) in a paragraph that runs on for a while. ".repeat(10);
    for (name, line) in [("a.js", js), ("a.md", md)] {
        let mut ed = editor(name, format!("{line}\n"), Some(false));
        assert!(ed.hl.wait_ready());
        let mut screen = Screen::new(String::new());
        shown_at_the_top(&mut ed, &mut screen);
        let rope = ed.doc.rope.clone();
        let spans = ed.hl.spans(&rope, 0).map(|s| s.len()).unwrap_or(0);
        assert!(spans > 10, "{name}: {} bytes, {spans} spans", line.len());
    }
}

/// A 50 MB bracketed paste arriving in 64 KiB reads, then its frame, then
/// undo and redo.
#[test]
fn a_50_mb_bracketed_paste() {
    let body = "pasted line with some text in it\r\n".repeat(50 * 1024 * 1024 / 34);
    let mut bytes = b"\x1b[200~".to_vec();
    bytes.extend_from_slice(body.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~");
    let mut ed = editor("a.txt", "start\n".into(), Some(false));
    let mut screen = Screen::new(String::new());
    let mut d = nyx_edit::input::Decoder::new();
    let t = Instant::now();
    let mut events = Vec::new();
    for chunk in bytes.chunks(1 << 16) {
        events.extend(d.feed(chunk));
    }
    let decode = t.elapsed();
    assert_eq!(events.len(), 1);
    let t = Instant::now();
    for e in events {
        ed.handle(e, Instant::now());
    }
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let paste = t.elapsed();
    assert_eq!(ed.doc.rope.len_bytes(), 6 + body.len() - body.matches('\r').count());
    let t = Instant::now();
    key(&mut ed, Code::Char('z'), Mods::CMD);
    key(&mut ed, Code::Char('z'), Mods::CMD | Mods::SHIFT);
    let undo = t.elapsed();
    println!("50 MB paste: decode {decode:?}, insert + frame {paste:?}, undo + redo {undo:?}");
    assert!(decode + paste < Duration::from_millis(1500), "the paste took {:?}", decode + paste);
}
