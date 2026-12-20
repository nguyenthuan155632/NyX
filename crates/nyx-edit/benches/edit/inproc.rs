//! In-process measurements: the editor's own work, no terminal. Each
//! sample is `Editor::handle` (or the step named) plus `Screen::draw` into
//! a buffer, as the event loop does for one read; the bytes the frame
//! would write are counted too.

use std::path::Path;
use std::time::{Duration, Instant};

use nyx_edit::doc::Doc;
use nyx_edit::editor::{Editor, Options, Sel};
use nyx_edit::input::{Code, Event, Key, Mods, Mouse, MouseKind};
use nyx_edit::view::Screen;

use crate::data;
use crate::stats::{Table, fmt_bytes, summary};

pub const W: usize = 120;
pub const H: usize = 40;

fn key(code: Code, mods: Mods) -> Event {
    Event::Key(Key::new(code, mods))
}

fn ch(c: char) -> Event {
    key(Code::Char(c), Mods::NONE)
}

pub struct Ed {
    pub ed: Editor,
    pub screen: Screen,
    pub out: Vec<u8>,
}

impl Ed {
    pub fn open(path: &Path, wrap: Option<bool>) -> Ed {
        let opts = Options { wrap, ..Options::default() };
        let mut ed = Editor::new(Doc::open(path).unwrap(), opts);
        ed.resize(W, H);
        let mut e = Ed { ed, screen: Screen::new(String::new()), out: Vec::new() };
        e.draw();
        e
    }

    /// Syntax loaded and the whole file coloured, as after the editor sat
    /// idle long enough.
    pub fn colour_all(&mut self) {
        self.ed.hl.wait_ready();
        while self.ed.hl.work(&self.ed.doc.rope, Duration::from_millis(100)) {}
        self.draw();
    }

    pub fn draw(&mut self) -> usize {
        self.out.clear();
        self.screen.draw(&mut self.ed, &mut self.out);
        self.out.len()
    }

    /// One event and the frame after it: time and bytes written.
    pub fn step(&mut self, ev: Event) -> (Duration, usize) {
        let t = Instant::now();
        self.ed.handle(ev, Instant::now());
        let n = self.draw();
        (t.elapsed(), n)
    }

    /// Events then one frame, as when one read brings several.
    pub fn burst(&mut self, evs: Vec<Event>) -> (Duration, usize) {
        let t = Instant::now();
        for ev in evs {
            self.ed.handle(ev, Instant::now());
        }
        let n = self.draw();
        (t.elapsed(), n)
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.ed.doc.rope.line_to_char(line)
    }

    pub fn place(&mut self, pos: usize) {
        self.ed.sel = Sel::at(pos);
        self.ed.scroll_to_cursor();
        self.draw();
    }
}

fn record(t: &mut Table, case: &str, input: &str, samples: Vec<(Duration, usize)>) {
    let bytes: Vec<usize> = samples.iter().map(|s| s.1).collect();
    let times: Vec<Duration> = samples.into_iter().map(|s| s.0).collect();
    let s = summary(&times);
    let mean_bytes = bytes.iter().sum::<usize>() as f64 / bytes.len().max(1) as f64;
    t.row(vec![
        case.into(),
        input.into(),
        times.len().to_string(),
        s.median(),
        s.p99(),
        s.max(),
        fmt_bytes(mean_bytes as usize),
    ]);
}

fn table(title: &str) -> Table {
    Table::new(title, &["case", "input", "n", "median", "p99", "max", "bytes/frame"])
}

/// Open, broken down; the whole of `Doc::open` and the first frames.
pub fn open(dir: &Path, names: &[&str], runs: usize) {
    let mut t = Table::new(
        "Open, in process (ms; median of runs)",
        &[
            "input", "MB", "lines", "read", "utf8", "line ends", "rope (1 thread)", "indent", "hash", "Doc::open", "Editor::new",
            "1st frame", "1st coloured", "total→coloured",
        ],
    );
    // The syntax set is loaded once per process: load it now so every
    // input sees the same warm state (the pty runs measure it cold).
    {
        let p = data::ensure(dir, "small");
        let mut e = Ed::open(&p, None);
        e.ed.hl.wait_ready();
    }
    for name in names {
        let path = data::ensure(dir, name);
        let runs = if std::fs::metadata(&path).unwrap().len() > 30 << 20 { runs.min(3) } else { runs };
        let mut cols: Vec<Vec<Duration>> = vec![Vec::new(); 10];
        let mut lines = 0;
        let mut mb = 0.0;
        for _ in 0..runs {
            let t0 = Instant::now();
            let bytes = std::fs::read(&path).unwrap();
            cols[0].push(t0.elapsed());
            mb = bytes.len() as f64 / (1 << 20) as f64;
            let t0 = Instant::now();
            let text = std::str::from_utf8(&bytes).unwrap();
            cols[1].push(t0.elapsed());
            let t0 = Instant::now();
            // As `Doc::open`: counted only when there is a CR.
            let ends = memchr::memchr(b'\r', &bytes).map(|_| {
                (memchr::memmem::find_iter(&bytes, b"\r\n").count(), memchr::memchr_iter(b'\n', &bytes).count())
            });
            std::hint::black_box(ends);
            cols[2].push(t0.elapsed());
            let t0 = Instant::now();
            let rope = ropey::Rope::from_str(text);
            cols[3].push(t0.elapsed());
            lines = rope.len_lines();
            let t0 = Instant::now();
            std::hint::black_box(nyx_edit::doc::detect_indent(&rope));
            cols[4].push(t0.elapsed());
            let t0 = Instant::now();
            std::hint::black_box(xxhash_rust::xxh3::xxh3_64(&bytes));
            cols[5].push(t0.elapsed());
            drop(rope);
            drop(bytes);

            let t0 = Instant::now();
            let doc = Doc::open(&path).unwrap();
            cols[6].push(t0.elapsed());
            let t1 = Instant::now();
            let mut ed = Editor::new(doc, Options::default());
            ed.resize(W, H);
            cols[7].push(t1.elapsed());
            let t2 = Instant::now();
            let mut screen = Screen::new(String::new());
            let mut out = Vec::new();
            screen.draw(&mut ed, &mut out);
            cols[8].push(t2.elapsed());
            let t3 = Instant::now();
            ed.hl.wait_ready();
            out.clear();
            screen.draw(&mut ed, &mut out);
            cols[9].push(t3.elapsed());
            let _ = t0;
        }
        let med = |v: &Vec<Duration>| summary(v).median_ms();
        let total: f64 = (6..10).map(|i| med(&cols[i])).sum();
        let mut row = vec![name.to_string(), format!("{mb:.1}"), lines.to_string()];
        row.extend(cols.iter().map(|c| format!("{:.2}", med(c))));
        row.push(format!("{total:.1}"));
        t.row(row);
    }
    t.print();
}

/// Characters typed at the start, middle and end; bursts, Enter,
/// Backspace, pastes.
pub fn keys(dir: &Path, names: &[&str], n: usize) {
    let mut t = table("Keystrokes, in process (handle + draw)");
    for name in names {
        let path = data::ensure(dir, name);
        let mut e = Ed::open(&path, None);
        e.colour_all();
        let lines = e.ed.doc.rope.len_lines();
        for (label, line) in [("type@start", 0), ("type@middle", lines / 2), ("type@end", lines.saturating_sub(2))] {
            let at = e.line_start(line);
            // Inside the line, after its indentation, as when editing.
            let pos = at + nyx_edit::text::line_len(&e.ed.doc.rope, line).min(8);
            e.place(pos);
            let mut s = Vec::new();
            for i in 0..n {
                s.push(e.step(ch(if i % 7 == 6 { ' ' } else { 'x' })));
            }
            record(&mut t, label, name, s);
            // Back to the text as opened, so the next case sees the same file.
            e.step(key(Code::Char('z'), Mods::CMD));
        }
        let lines = e.ed.doc.rope.len_lines();
        let mid = e.line_start(lines / 2);
        e.place(mid);
        let mut s = Vec::new();
        for _ in 0..(n / 10).max(5) {
            s.push(e.burst((0..200).map(|i| ch((b'a' + (i % 26) as u8) as char)).collect()));
        }
        record(&mut t, "burst 200 chars", name, s);
        let mut s = Vec::new();
        for _ in 0..n {
            s.push(e.step(key(Code::Enter, Mods::NONE)));
        }
        record(&mut t, "Enter", name, s);
        let mut s = Vec::new();
        for _ in 0..n {
            s.push(e.step(key(Code::Backspace, Mods::NONE)));
        }
        record(&mut t, "Backspace", name, s);
        // Undo everything typed above so the pastes start from the file.
        while e.ed.modified() {
            e.ed.undo();
        }
        e.draw();
        for (label, size) in [("paste 1 KB", 1usize << 10), ("paste 1 MB", 1 << 20), ("paste 50 MB", 50 << 20)] {
            let text = data::rust_like(size, 99);
            let runs = if size > 10 << 20 { 2 } else if size > 1000 { 5 } else { 20 };
            let mut s = Vec::new();
            for _ in 0..runs {
                e.place(mid);
                s.push(e.step(Event::Paste(text.clone())));
                e.ed.undo();
                e.draw();
            }
            record(&mut t, label, name, s);
        }
    }
    t.print();
}

/// Moving and scrolling, with wrapping as the file opens and switched.
pub fn scroll(dir: &Path, names: &[&str], n: usize) {
    let mut t = table("Moving and scrolling, in process (handle + draw)");
    for name in names {
        let path = data::ensure(dir, name);
        for wrap in [false, true] {
            let mut e = Ed::open(&path, Some(wrap));
            e.colour_all();
            let label = |s: &str| format!("{s} (wrap {})", if wrap { "on" } else { "off" });
            let lines = e.ed.doc.rope.len_lines();
            let mid = e.line_start(lines / 2);
            e.place(mid);
            let mut s = Vec::new();
            for i in 0..n {
                s.push(e.step(key(if i % 2 == 0 { Code::Down } else { Code::Right }, Mods::NONE)));
            }
            record(&mut t, &label("Down/Right"), name, s);
            let mut s = Vec::new();
            for _ in 0..n {
                s.push(e.step(key(Code::PageDown, Mods::NONE)));
            }
            record(&mut t, &label("PageDown"), name, s);
            let mut s = Vec::new();
            for _ in 0..n {
                let wheel = Mouse { kind: MouseKind::WheelDown, button: 0, col: 20, row: 10, mods: Mods::NONE };
                s.push(e.burst(vec![Event::Mouse(wheel); 10]));
            }
            record(&mut t, &label("wheel x10"), name, s);
            let mut s = Vec::new();
            for i in 0..10 {
                s.push(e.step(key(if i % 2 == 0 { Code::Down } else { Code::Up }, Mods::CMD)));
            }
            record(&mut t, &label("Cmd+Down/Up"), name, s);
            let mut s = Vec::new();
            for i in 0..10 {
                let target = if i % 2 == 0 { lines / 2 } else { lines / 4 };
                let mut evs = vec![key(Code::Char('l'), Mods::CMD)];
                evs.extend(target.to_string().chars().map(ch));
                evs.push(key(Code::Enter, Mods::NONE));
                s.push(e.burst(evs));
            }
            record(&mut t, &label("go to line (middle)"), name, s);
        }
    }
    t.print();
}

/// A jump far into a file the highlighter has not reached, and the time
/// it takes to colour the whole file in the background.
pub fn highlight(dir: &Path, names: &[&str]) {
    let mut t = Table::new(
        "Highlighting, in process",
        &["input", "lines", "jump to end: frame", "end coloured on jump?", "whole file (bg work)", "lines/s", "cache bytes/line"],
    );
    for name in names {
        let path = data::ensure(dir, name);
        let mut e = Ed::open(&path, None);
        e.ed.hl.wait_ready();
        e.draw();
        let lines = e.ed.doc.rope.len_lines();
        let (jump, _) = e.step(key(Code::Down, Mods::CMD));
        let coloured = e.ed.hl.highlighted_lines() >= lines.saturating_sub(5);
        // Start over to time the whole file.
        let mut e = Ed::open(&path, None);
        e.ed.hl.wait_ready();
        let t0 = Instant::now();
        while e.ed.hl.work(&e.ed.doc.rope, Duration::from_millis(4)) {}
        let all = t0.elapsed();
        let done = e.ed.hl.highlighted_lines();
        let per_line = e.ed.hl.cache_bytes() as f64 / lines.max(1) as f64;
        t.row(vec![
            name.to_string(),
            lines.to_string(),
            format!("{:.2} ms", jump.as_secs_f64() * 1e3),
            if coloured { "yes".into() } else { "no (plain until bg catches up)".into() },
            if done == 0 { "off".into() } else { format!("{:.0} ms", all.as_secs_f64() * 1e3) },
            if done == 0 { "-".into() } else { format!("{:.0}", done as f64 / all.as_secs_f64()) },
            if done == 0 { "-".into() } else { format!("{per_line:.0} B") },
        ]);
    }
    t.print();
    // Cost of colouring one line by its length: the frame after an edit
    // re-colours the edited line, so this is the floor of a keystroke.
    let mut t = Table::new(
        "Colouring one line by length, in process (a key typed in the line + draw; median of 9)",
        &["line", "bytes", "keystroke", "per KB"],
    );
    for (what, unit) in [
        ("Rust tokens", "self.items.push(compute(value, 42)); "),
        ("string literal", "abcdefgh "),
        ("one identifier", "abcdefgh"),
    ] {
        for len in [100usize, 500, 1000, 2000, 4000, 4900] {
            let body: String = unit.repeat(len / unit.len() + 1)[..len].to_string();
            let line = if what == "string literal" { format!("let s = \"{body}\";") } else { body };
            let text = format!("fn main() {{\n{line}\n}}\n");
            let doc = Doc::from_bytes("x.rs".into(), text.into_bytes()).unwrap();
            let mut ed = Editor::new(doc, Options::default());
            ed.resize(W, H);
            let mut e = Ed { ed, screen: Screen::new(String::new()), out: Vec::new() };
            e.colour_all();
            let end = e.line_start(1) + 4;
            e.place(end);
            let mut s = Vec::new();
            for i in 0..9 {
                s.push(e.step(ch(if i % 2 == 0 { 'q' } else { 'w' })).0);
            }
            let m = summary(&s);
            t.row(vec![what.into(), len.to_string(), m.median(), format!("{:.2} ms", m.median_ms() / (len as f64 / 1024.0))]);
        }
    }
}

/// Find as you type, for a common and a rare string, and next match.
pub fn find(dir: &Path, names: &[&str]) {
    let mut t = table("Find, in process (each sample: one key in the find field + draw)");
    for name in names {
        let path = data::ensure(dir, name);
        let mut e = Ed::open(&path, None);
        for (label, query) in [("find common 'let '", "let "), ("find rare", data::RARE)] {
            e.place(0);
            e.step(key(Code::Char('f'), Mods::CMD));
            let mut s = Vec::new();
            for c in query.chars() {
                s.push(e.step(ch(c)));
            }
            record(&mut t, label, name, s);
            let mut s = Vec::new();
            for _ in 0..20 {
                s.push(e.step(key(Code::Enter, Mods::NONE)));
            }
            record(&mut t, &format!("{label}: next (Enter)"), name, s);
            e.step(key(Code::Esc, Mods::NONE));
            // Cmd+G after an edit: searches again.
            e.step(ch('y'));
            let (d, b) = e.step(key(Code::Char('g'), Mods::CMD));
            record(&mut t, &format!("{label}: Cmd+G after an edit"), name, vec![(d, b)]);
            e.ed.undo();
            e.draw();
            // Clear the field for the next query.
            e.step(key(Code::Char('f'), Mods::CMD));
            e.step(key(Code::Backspace, Mods::CMD));
            e.step(key(Code::Esc, Mods::NONE));
        }
    }
    t.print();
}

/// Undo and redo, select all and delete, indent of many lines.
pub fn history(dir: &Path, names: &[&str]) {
    let mut t = table("Undo, redo, select all, indent, in process (handle + draw)");
    for name in names {
        let path = data::ensure(dir, name);
        let mut e = Ed::open(&path, None);
        let lines = e.ed.doc.rope.len_lines();
        let mid = e.line_start(lines / 2);
        e.place(mid);
        let (mut u, mut r) = (Vec::new(), Vec::new());
        for _ in 0..20 {
            e.step(ch('x'));
            e.step(key(Code::Left, Mods::NONE)); // ends the typing step
            u.push(e.step(key(Code::Char('z'), Mods::CMD)));
            r.push(e.step(key(Code::Char('z'), Mods::CMD | Mods::SHIFT)));
            e.step(key(Code::Char('z'), Mods::CMD));
        }
        record(&mut t, "undo one char", name, u);
        record(&mut t, "redo one char", name, r);
        let big = data::rust_like(50 << 20, 98);
        e.place(mid);
        e.step(Event::Paste(big));
        let u = e.step(key(Code::Char('z'), Mods::CMD));
        let r = e.step(key(Code::Char('z'), Mods::CMD | Mods::SHIFT));
        e.step(key(Code::Char('z'), Mods::CMD));
        record(&mut t, "undo 50 MB paste", name, vec![u]);
        record(&mut t, "redo 50 MB paste", name, vec![r]);
        let a = e.step(key(Code::Char('a'), Mods::CMD));
        let d = e.step(key(Code::Backspace, Mods::NONE));
        let u = e.step(key(Code::Char('z'), Mods::CMD));
        record(&mut t, "select all", name, vec![a]);
        record(&mut t, "select all + Backspace", name, vec![d]);
        record(&mut t, "undo that", name, vec![u]);
        if lines > 100_000 {
            let end = e.line_start(100_000);
            e.ed.sel = Sel { anchor: 0, head: end };
            e.draw();
            let i = e.step(key(Code::Tab, Mods::NONE));
            record(&mut t, "Tab on 100k lines", name, vec![i]);
            let o = e.step(key(Code::Tab, Mods::SHIFT));
            record(&mut t, "Shift+Tab on 100k lines", name, vec![o]);
            let c = e.step(key(Code::Char('/'), Mods::CMD));
            record(&mut t, "Cmd+/ on 100k lines", name, vec![c]);
        }
    }
    t.print();
}

/// Save, the once-a-second look at the disk, the compare on save, reload.
pub fn save(dir: &Path, names: &[&str]) {
    let mut t = Table::new(
        "Save and disk checks, in process",
        &["input", "save (Cmd+S, median)", "save max", "stat tick", "read+compare (disk(false))", "reload after outside change"],
    );
    for name in names {
        let src = data::ensure(dir, name);
        let path = dir.join(format!("save-{}", data::input(name).file));
        std::fs::copy(&src, &path).unwrap();
        let mut e = Ed::open(&path, None);
        let lines = e.ed.doc.rope.len_lines();
        let mid = e.line_start(lines / 2);
        e.place(mid);
        let mut s = Vec::new();
        for _ in 0..5 {
            e.step(ch('x'));
            s.push(e.step(key(Code::Char('s'), Mods::CMD)).0);
        }
        let ss = summary(&s);
        let mut ticks = Vec::new();
        for _ in 0..50 {
            let t0 = Instant::now();
            e.ed.check_disk();
            ticks.push(t0.elapsed());
        }
        let mut cmp = Vec::new();
        for _ in 0..3 {
            let t0 = Instant::now();
            std::hint::black_box(e.ed.doc.disk(false));
            cmp.push(t0.elapsed());
        }
        // Changed outside: a line added at the end, the file's time set in
        // the past so the look acts on it at once.
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(b"// added outside\n").unwrap();
            let past = std::time::SystemTime::now() - Duration::from_secs(5);
            f.set_modified(past).unwrap();
        }
        let t0 = Instant::now();
        e.ed.check_disk();
        e.draw();
        let reload = t0.elapsed();
        let reloaded = e.ed.message.as_ref().is_some_and(|m| m.0 == "Reloaded");
        t.row(vec![
            name.to_string(),
            ss.median(),
            ss.max(),
            summary(&ticks).median(),
            summary(&cmp).median(),
            format!("{:.1} ms{}", reload.as_secs_f64() * 1e3, if reloaded { "" } else { " (did not reload!)" }),
        ]);
        drop(e);
        let _ = std::fs::remove_file(&path);
    }
    t.print();
}

/// Soft wrap: layout of long lines, the frame with wrap on, and reflow
/// after a resize.
pub fn wrap(dir: &Path, names: &[&str]) {
    let mut t = table("Soft wrap and resize, in process");
    for name in names {
        let path = data::ensure(dir, name);
        let mut e = Ed::open(&path, Some(true));
        e.colour_all();
        let lines = e.ed.doc.rope.len_lines();
        // Wrap layout of the longest of the first 1000 lines.
        let long = (0..lines.min(1000))
            .max_by_key(|&l| nyx_edit::text::line_len(&e.ed.doc.rope, l))
            .unwrap_or(0);
        let text = nyx_edit::text::line_text(&e.ed.doc.rope, long).into_owned();
        let mut s = Vec::new();
        for _ in 0..5 {
            let t0 = Instant::now();
            let l = nyx_edit::wrap::layout(&text, 114, 4);
            s.push((t0.elapsed(), l.rows()));
        }
        let rows = s[0].1;
        record(&mut t, &format!("wrap::layout longest line ({} B, {rows} rows)", text.len()), name, s.into_iter().map(|(d, _)| (d, 0)).collect());
        let mid = e.line_start(lines / 2);
        e.place(mid);
        let mut s = Vec::new();
        for i in 0..10 {
            let (w, h) = if i % 2 == 0 { (100, 35) } else { (W, H) };
            let t0 = Instant::now();
            e.ed.resize(w, h);
            e.screen.invalidate();
            let n = e.draw();
            s.push((t0.elapsed(), n));
        }
        record(&mut t, "resize reflow (SIGWINCH)", name, s);
        let mut s = Vec::new();
        for i in 0..30 {
            s.push(e.step(ch(if i % 5 == 4 { ' ' } else { 'w' })));
        }
        record(&mut t, "type (wrap on)", name, s);
    }
    t.print();
}

/// The hot case of `case` over and over, for `sample`.
pub fn spin(dir: &Path, case: &str, name: &str, secs: u64) {
    let path = data::ensure(dir, name);
    let mut e = Ed::open(&path, None);
    let lines = e.ed.doc.rope.len_lines();
    eprintln!("pid {} spinning {case} on {name} for {secs} s", std::process::id());
    let until = Instant::now() + Duration::from_secs(secs);
    let mut n = 0u64;
    match case {
        "type-end" => {
            e.colour_all();
            let at = e.line_start(lines.saturating_sub(2));
            let at = at + nyx_edit::text::line_len(&e.ed.doc.rope, lines.saturating_sub(2)).min(8);
            e.place(at);
            while Instant::now() < until {
                e.step(ch('x'));
                e.step(key(Code::Backspace, Mods::NONE));
                n += 2;
            }
        }
        "type-mid" | "type-wrap" => {
            if case == "type-wrap" {
                e.ed.set_wrap(true);
            }
            e.colour_all();
            let mid = e.line_start(lines / 2);
            e.place(mid);
            while Instant::now() < until {
                e.step(ch('x'));
                e.step(key(Code::Backspace, Mods::NONE));
                n += 2;
            }
        }
        "burst" => {
            // 200 characters in one read, then Enter, so the line stays
            // ordinary; prints each burst's time.
            e.colour_all();
            let mid = e.line_start(lines / 2);
            e.place(mid);
            while Instant::now() < until {
                let (d, _) = e.burst((0..200).map(|i| ch((b'a' + (i % 26) as u8) as char)).collect());
                let (d2, _) = e.step(key(Code::Enter, Mods::NONE));
                if n < 10 {
                    eprintln!("burst {:?}, Enter after it {:?}", d, d2);
                }
                n += 1;
            }
        }
        "wheel" | "wheel-wrap" => {
            // Wheel reports down through the file, from the top again at
            // the end; coloured all through first.
            e.ed.set_wrap(case == "wheel-wrap");
            e.colour_all();
            let wheel = Mouse { kind: MouseKind::WheelDown, button: 0, col: 30, row: 10, mods: Mods::NONE };
            while Instant::now() < until {
                let top = e.ed.top;
                e.step(Event::Mouse(wheel));
                if e.ed.top == top {
                    e.ed.top = 0;
                    e.ed.top_row = 0;
                }
                n += 1;
            }
        }
        "type-longline-end" => {
            e.step(key(Code::End, Mods::NONE));
            while Instant::now() < until {
                e.step(ch('x'));
                n += 1;
            }
        }
        "find" => {
            e.step(key(Code::Char('f'), Mods::CMD));
            while Instant::now() < until {
                e.step(ch('l'));
                e.step(key(Code::Backspace, Mods::NONE));
                n += 2;
            }
        }
        "enter" => {
            e.colour_all();
            let mid = e.line_start(lines / 2);
            e.place(mid);
            while Instant::now() < until {
                e.step(key(Code::Enter, Mods::NONE));
                e.step(key(Code::Backspace, Mods::NONE));
                n += 2;
            }
        }
        "open" => {
            while Instant::now() < until {
                let mut e = Ed::open(&path, None);
                e.ed.hl.wait_ready();
                e.draw();
                n += 1;
            }
        }
        "pagedown" => {
            e.colour_all();
            while Instant::now() < until {
                e.step(key(Code::PageDown, Mods::NONE));
                n += 1;
            }
        }
        "mem" => {
            // Footprint of this process: before, after a rope of the file,
            // after Doc::open (the editor's own way).
            let fp = || crate::pty::footprint(std::process::id() as i32) as f64 / (1 << 20) as f64;
            drop(e);
            let b0 = fp();
            let doc = Doc::open(&path).unwrap();
            let d0 = fp();
            let mut ed = Editor::new(doc, Options::default());
            ed.resize(W, H);
            let mut sc = Screen::new(String::new());
            let mut out = Vec::new();
            sc.draw(&mut ed, &mut out);
            let d1 = fp();
            eprintln!("fresh: base {b0:.0} MB; after Doc::open {d0:.0} MB; after Editor::new + first draw {d1:.0} MB");
            drop(ed);
            let base = fp();
            let text = std::fs::read_to_string(&path).unwrap();
            let rope = ropey::Rope::from_str(&text);
            drop(text);
            let r = fp();
            drop(rope);
            let after_drop = fp();
            let doc = Doc::open(&path).unwrap();
            let d = fp();
            eprintln!(
                "base {base:.0} MB; Rope::from_str alone +{:.0} MB; after drop {after_drop:.0} MB; Doc::open +{:.0} MB (file {:.0} MB)",
                r - base,
                d - after_drop,
                std::fs::metadata(&path).unwrap().len() as f64 / (1 << 20) as f64
            );
            drop(doc);
            n = 1;
        }
        "hl" => {
            e.ed.hl.wait_ready();
            while e.ed.hl.work(&e.ed.doc.rope, Duration::from_millis(100)) {}
            n = 1;
        }
        _ => panic!("unknown case {case}"),
    }
    eprintln!("{n} iterations");
}

/// SGR sequences (`ESC [ digits and ; m`) in `out`.
fn sgr_count(out: &[u8]) -> usize {
    let mut n = 0;
    for (i, w) in out.windows(2).enumerate() {
        if w == b"\x1b[" {
            let rest = &out[i + 2..];
            let end = rest.iter().position(|b| !(b.is_ascii_digit() || *b == b';'));
            if end.is_some_and(|e| rest[e] == b'm') {
                n += 1;
            }
        }
    }
    n
}

/// Wheel scrolling through CSV files, and the same bytes as plain text and
/// Rust of the same size, wrap off and on: each step is one wheel report
/// (3 rows) and the frame after it.
pub fn csv(dir: &Path, names: &[&str]) {
    let mut t = Table::new(
        "Wheel scrolling, in process (one wheel report = 3 rows, + draw; 300 steps from the top)",
        &[
            "input", "wrap", "lang", "colour whole file", "spans/line (visible)", "step median", "step p99",
            "step max", "bytes/step", "SGR/step", "300 steps total", "steps/s", "300 in one read",
            "300 steps, not yet coloured",
        ],
    );
    for name in names {
        let path = data::ensure(dir, name);
        for wrap in [false, true] {
            let mut e = Ed::open(&path, Some(wrap));
            let lang = e.ed.lang.name;
            // As the editor right after open, syntax loaded but nothing
            // coloured in the background yet.
            e.ed.hl.wait_ready();
            e.draw();
            let wheel = Mouse { kind: MouseKind::WheelDown, button: 0, col: 30, row: 10, mods: Mods::NONE };
            let t0 = Instant::now();
            for _ in 0..300 {
                e.step(Event::Mouse(wheel));
            }
            let cold = t0.elapsed();
            // Now coloured all through, from the top again.
            let t0 = Instant::now();
            e.colour_all();
            let colour = t0.elapsed();
            let coloured = e.ed.hl.highlighted_lines() > 0;
            e.ed.top = 0;
            e.ed.top_row = 0;
            e.place(0);
            let rows = e.ed.text_rows();
            let mut spans = 0usize;
            for l in 0..rows.min(e.ed.doc.rope.len_lines()) {
                spans += e.ed.hl.spans(&e.ed.doc.rope, l).map_or(0, <[_]>::len);
            }
            let mut s = Vec::new();
            let mut sgr = 0usize;
            let t0 = Instant::now();
            for _ in 0..300 {
                let r = e.step(Event::Mouse(wheel));
                sgr += sgr_count(&e.out);
                s.push(r);
            }
            let total = t0.elapsed();
            e.ed.top = 0;
            e.ed.top_row = 0;
            e.place(0);
            let (burst, _) = e.burst(vec![Event::Mouse(wheel); 300]);
            let times: Vec<Duration> = s.iter().map(|x| x.0).collect();
            let st = summary(&times);
            let bytes = s.iter().map(|x| x.1).sum::<usize>() / s.len();
            t.row(vec![
                name.to_string(),
                if wrap { "on" } else { "off" }.into(),
                lang.into(),
                if coloured { crate::stats::fmt_ms(colour) } else { "off".into() },
                format!("{:.1}", spans as f64 / rows as f64),
                st.median(),
                st.p99(),
                st.max(),
                fmt_bytes(bytes),
                format!("{}", sgr / 300),
                crate::stats::fmt_ms(total),
                format!("{:.0}", 300.0 / total.as_secs_f64()),
                crate::stats::fmt_ms(burst),
                crate::stats::fmt_ms(cold),
            ]);
        }
    }
}
