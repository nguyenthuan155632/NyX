//! Timings, run by hand: `cargo test --release -p nyx-edit --test timing
//! -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options};
use nyx_edit::input::{Code, Event, Key, Mods};
use nyx_edit::view::Screen;

fn rust_source(lines: usize) -> String {
    let block = include_str!("../src/editor.rs");
    let mut out = String::new();
    while out.lines().count() < lines {
        out.push_str(block);
    }
    out.lines().take(lines).map(|l| format!("{l}\n")).collect()
}

#[test]
#[ignore]
fn first_paint_and_typing() {
    let dir = std::env::temp_dir().join(format!("nyx-edit-timing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    // Cold start to first paint, 2k lines.
    let path = dir.join("two.rs");
    std::fs::write(&path, rust_source(2000)).unwrap();
    let t = Instant::now();
    let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
    ed.resize(120, 40);
    let mut screen = Screen::new(String::new());
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let first = t.elapsed();
    while !ed.hl.ready() {
        std::thread::sleep(Duration::from_millis(1));
    }
    let ready = t.elapsed();
    out.clear();
    screen.draw(&mut ed, &mut out);
    let coloured = t.elapsed();
    println!("2k lines: first paint {first:?}, syntax ready {ready:?}, coloured screen {coloured:?}");

    // Typing in 10k lines, everything coloured.
    let path = dir.join("ten.rs");
    std::fs::write(&path, rust_source(10_000)).unwrap();
    let mut ed = Editor::new(Doc::open(&path).unwrap(), Options::default());
    ed.resize(120, 40);
    ed.hl.wait_ready();
    while ed.hl.work(&ed.doc.rope, Duration::from_millis(50)) {}
    ed.go_to(5000, None);
    let mut screen = Screen::new(String::new());
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let mut times = Vec::new();
    let mut handles = Vec::new();
    // Ordinary code, a new line now and then, a backspace now and then.
    let typing: Vec<char> = "let value = compute(a, \"b\") + 42; // note\n".chars().collect();
    for i in 0..1000 {
        let code = match typing[i % typing.len()] {
            _ if i % 17 == 16 => Code::Backspace,
            '\n' => Code::Enter,
            c => Code::Char(c),
        };
        let t = Instant::now();
        ed.handle(Event::Key(Key::new(code, Mods::NONE)), Instant::now());
        let h = t.elapsed();
        out.clear();
        screen.draw(&mut ed, &mut out);
        times.push(t.elapsed());
        handles.push(h);
        assert!(!out.is_empty());
    }
    times.sort();
    println!(
        "10k lines, key to bytes: median {:?}, p99 {:?}, max {:?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
    handles.sort();
    println!("of which handling the key: median {:?}", handles[handles.len() / 2]);
    // Scrolling a page.
    let mut times = Vec::new();
    for _ in 0..100 {
        let t = Instant::now();
        ed.handle(Event::Key(Key::new(Code::PageDown, Mods::NONE)), Instant::now());
        out.clear();
        screen.draw(&mut ed, &mut out);
        times.push(t.elapsed());
    }
    times.sort();
    println!("10k lines, page down: median {:?}, max {:?}", times[50], times[99]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Key to bytes while typing in `text`, wrapped, at `line`.
fn typing_wrapped(name: &str, text: String, line: usize, col: Option<usize>) {
    let doc = Doc::from_bytes(name.into(), text.into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options { wrap: Some(true), ..Options::default() });
    ed.resize(120, 40);
    ed.hl.wait_ready();
    while ed.hl.work(&ed.doc.rope, Duration::from_millis(50)) {}
    ed.go_to(line, col);
    let mut screen = Screen::new(String::new());
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let mut times = Vec::new();
    let typing: Vec<char> = "Some words of prose, typed one by one. ".chars().collect();
    for i in 0..500 {
        let code = if i % 17 == 16 { Code::Backspace } else { Code::Char(typing[i % typing.len()]) };
        let t = Instant::now();
        ed.handle(Event::Key(Key::new(code, Mods::NONE)), Instant::now());
        out.clear();
        screen.draw(&mut ed, &mut out);
        times.push(t.elapsed());
    }
    times.sort();
    println!(
        "{name}, wrapped, key to bytes: median {:?}, p99 {:?}, max {:?}",
        times[times.len() / 2],
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
}

#[test]
#[ignore]
fn typing_in_wrapped_text() {
    let para = "A paragraph of *Markdown* prose, long enough to wrap over a couple of rows in a window of a hundred and twenty columns, with `code` and a [link](https://example.com) in it.\n\n";
    let text: String = para.repeat(5000);
    typing_wrapped("ten-thousand-lines.md", text, 5000, None);
    let line: String = "word ".repeat(40_000);
    typing_wrapped("one-line-200k.md", line, 1, Some(100_000));
    // Opening a 100k-line file and going to its end.
    let text: String = para.repeat(50_000);
    let t = Instant::now();
    let doc = Doc::from_bytes("big.md".into(), text.into_bytes()).unwrap();
    let mut ed = Editor::new(doc, Options::default());
    ed.resize(120, 40);
    let mut screen = Screen::new(String::new());
    let mut out = Vec::new();
    screen.draw(&mut ed, &mut out);
    let opened = t.elapsed();
    let t = Instant::now();
    ed.handle(Event::Key(Key::new(Code::Down, Mods::CMD)), Instant::now());
    out.clear();
    screen.draw(&mut ed, &mut out);
    println!("100k lines, wrapped: open and first paint {opened:?}, to the end {:?}", t.elapsed());
}
