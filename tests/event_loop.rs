//! End-to-end tests of the terminal pipeline as Nyx wires it: a real child on
//! a real PTY (nyx-pty), its output fed to a nyx-vt `Terminal` through a sink
//! that writes the terminal's replies back and applies resizes in stream
//! order. Raw PTY behaviour (shutdown, hangup, exit ordering, paste) is
//! covered by nyx-pty's own tests.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use nyx_pty::{Command, Event, Options, Pty, Sink, TermLock, WindowSize, Writer};
use nyx_vt::{Config, Flags, TermMode, Terminal};

const BENCH_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/benches/data");
const SECS: fn(u64) -> Duration = Duration::from_secs;

/// What the app's sink does: feed the terminal, send its replies to the
/// PTY, and resize the grid where the PTY's size changed in the stream.
struct App {
    term: Terminal,
    writer: Writer,
    /// Write replies back (off where the tty's echo of them would make the
    /// result depend on timing).
    reply: bool,
    /// Cursor position reports produced so far.
    reports: usize,
    resizes: Vec<WindowSize>,
}

impl App {
    fn flush(&mut self) {
        self.term.drain_events().for_each(drop);
        if self.term.has_replies() {
            let replies = self.term.take_replies();
            self.reports += replies.iter().filter(|&&b| b == b'R').count();
            if self.reply {
                let _ = self.writer.write(replies);
            }
        }
    }
}

impl Sink for App {
    fn advance(&mut self, bytes: &[u8]) {
        self.term.advance(bytes);
        self.flush();
    }

    fn resize(&mut self, size: WindowSize) {
        let (cols, rows) = (size.cols.max(1), size.rows.max(1));
        self.term.resize(cols as usize, rows as usize);
        if size.pixel_width > 0 && size.pixel_height > 0 {
            self.term
                .set_cell_size_px(size.pixel_width / cols, size.pixel_height / rows);
        }
        self.resizes.push(size);
        self.flush();
    }
}

fn config() -> Config {
    Config {
        scrollback: 1000,
        ..Config::default()
    }
}

fn window(cols: u16, rows: u16) -> WindowSize {
    WindowSize::with_cells(cols, rows, 8, 16)
}

struct Session {
    pty: Pty,
    term: Arc<TermLock<App>>,
    events: Receiver<Event>,
}

fn start(script: &str, args: &[&str], cols: u16, rows: u16, reply: bool) -> Session {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(script).args(args.iter().copied());
    let pty = Pty::spawn(&cmd, window(cols, rows), Options::default()).expect("spawn");
    let mut term = Terminal::new(cols as usize, rows as usize, config());
    term.set_cell_size_px(8, 16);
    let app = App {
        term,
        writer: pty.writer(),
        reply,
        reports: 0,
        resizes: Vec::new(),
    };
    let term = Arc::new(TermLock::new(app));
    let (tx, events) = mpsc::channel();
    pty.attach(term.clone(), move |ev| {
        let _ = tx.send(ev);
    })
    .expect("attach");
    Session { pty, term, events }
}

impl Session {
    /// Waits until `done` holds for the terminal, checking after each event
    /// and at least every 20 ms.
    fn wait(&self, timeout: Duration, mut done: impl FnMut(&App) -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if done(&self.term.lock()) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            let _ = self.events.recv_timeout(Duration::from_millis(20));
        }
    }

    fn wait_text(&self, timeout: Duration, line: &str) -> bool {
        self.wait(timeout, |app| {
            screen_text(&app.term).iter().any(|l| l == line)
        })
    }

    fn screen(&self) -> Vec<String> {
        screen_text(&self.term.lock().term)
    }
}

fn row_text(term: &Terminal, line: i32) -> String {
    let row = term.row(line).expect("row");
    let s: String = row
        .cells()
        .iter()
        .filter(|c| !c.flags.contains(Flags::WIDE_SPACER))
        .map(|c| c.ch)
        .collect();
    s.trim_end().to_string()
}

/// The visible text, one string per line, trailing spaces trimmed.
fn screen_text(term: &Terminal) -> Vec<String> {
    (0..term.lines() as i32)
        .map(|l| row_text(term, l))
        .collect()
}

/// History and screen text.
fn all_text(term: &Terminal) -> Vec<String> {
    (-(term.history_len() as i32)..term.lines() as i32)
        .map(|l| row_text(term, l))
        .collect()
}

/// Every cell of history and screen, plus the cursor.
fn snapshot(term: &Terminal) -> Vec<String> {
    let mut out: Vec<String> = (-(term.history_len() as i32)..term.lines() as i32)
        .map(|l| {
            let cells = term.row(l).expect("row").cells();
            let cells: Vec<String> = cells
                .iter()
                .map(|c| format!("{:?} {:?} {:?} {:?}", c.ch, c.fg, c.bg, c.flags))
                .collect();
            cells.join("|")
        })
        .collect();
    out.push(format!("cursor {:?}", term.cursor()));
    out
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-event-loop-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Output for the comparison: a prefix of each bench file when present, plus a
/// stream of escape sequences that exercises scroll regions, wide chars and
/// replies.
fn inputs() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for name in ["ascii", "color", "unicode", "seq", "cursor"] {
        let src = Path::new(BENCH_DIR).join(format!("{name}.txt"));
        let Ok(data) = std::fs::read(&src) else {
            eprintln!("skipping {}: not found", src.display());
            continue;
        };
        let path = scratch(&format!("{name}.txt"));
        std::fs::write(&path, &data[..data.len().min(3 << 20)]).unwrap();
        out.push((name.to_string(), path));
    }

    let mut mixed = Vec::new();
    for i in 0..3000 {
        write!(
            mixed,
            "\x1b[{};{}H\x1b[3{}m{}日本語🚀\x1b[0m\x1b[{};{}r\n\x1b[2K",
            i % 29 + 1,
            i % 90 + 1,
            i % 8,
            "x".repeat(i % 120),
            i % 5 + 1,
            i % 7 + 20,
        )
        .unwrap();
        if i % 500 == 0 {
            mixed.extend_from_slice(b"\x1b[6n\x1b[c\x1b]2;title\x07\x1b[?2026hsync\x1b[?2026l");
        }
    }
    mixed.extend_from_slice(b"\x1b[r");
    let path = scratch("mixed.txt");
    std::fs::write(&path, &mixed).unwrap();
    out.push(("mixed".into(), path));
    out
}

/// What a terminal shows after `cat file` through a real PTY, split at
/// whatever boundaries the reads happened to have, must be what it shows
/// when fed the same bytes in one go.
#[test]
fn same_grid_through_a_real_pty() {
    const SCRIPT: &str = "cat \"$0\"; printf '\\033[6n'; exec sleep 30";
    for (name, path) in inputs() {
        let file = path.to_string_lossy().into_owned();
        // Replies are counted, not written: the tty would echo them into the
        // output at a time that depends on scheduling.
        let s = start(SCRIPT, &[&file], 94, 29, false);

        // The DSR after `cat` is answered once all output was parsed; count
        // the cursor reports the file itself asks for too.
        let data = std::fs::read(&path).unwrap();
        let expected = 1 + data.windows(4).filter(|w| w == b"\x1b[6n").count();
        assert!(
            s.wait(SECS(60), |app| app.reports >= expected),
            "{name}: no final DSR reply"
        );
        let got = snapshot(&s.term.lock().term);
        assert!(s.pty.close(SECS(5)), "{name}: pty threads did not stop");

        // The PTY turns LF into CR LF.
        let mut bytes = Vec::with_capacity(data.len() * 11 / 10);
        for &b in &data {
            if b == b'\n' {
                bytes.push(b'\r');
            }
            bytes.push(b);
        }
        bytes.extend_from_slice(b"\x1b[6n");
        let mut reference = Terminal::new(94, 29, config());
        reference.set_cell_size_px(8, 16);
        reference.advance(&bytes);
        let want = snapshot(&reference);

        assert_eq!(want.len(), got.len(), "{name}: line count differs");
        for (i, (w, g)) in want.iter().zip(&got).enumerate() {
            assert_eq!(w, g, "{name}: line {i} differs");
        }
        eprintln!("{name}: {} lines identical", want.len());
    }
}

#[test]
fn child_exit_is_reported_after_its_output() {
    let s = start("printf 'hello world'; exit 3", &[], 80, 24, true);
    let deadline = Instant::now() + SECS(10);
    let status = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match s.events.recv_timeout(left) {
            Ok(Event::Exit(status)) => break status,
            Ok(Event::Wakeup) => {}
            Err(_) => panic!("no exit event"),
        }
    };
    assert_eq!(status.and_then(|s| s.code()), Some(3));
    assert_eq!(s.screen()[0], "hello world");
}

#[test]
fn input_reaches_the_child_and_its_output_comes_back() {
    let s = start("exec /bin/cat", &[], 80, 24, true);
    s.pty.write(b"ping\n".as_slice()).unwrap();
    // Echoed by the tty, then written back by cat.
    let ok = s.wait(SECS(10), |app| {
        screen_text(&app.term)[..2] == ["ping", "ping"]
    });
    assert!(ok, "{:?}", s.screen());

    // A paste larger than the kernel buffers.
    let line = "0123456789".repeat(7);
    let mut paste = String::new();
    for i in 0..2000 {
        paste.push_str(&format!("{i:05} {line}\n"));
    }
    s.pty.write(paste.into_bytes()).unwrap();
    let ok = s.wait(SECS(30), |app| {
        screen_text(&app.term)
            .iter()
            .rev()
            .take(3)
            .any(|l| l.starts_with("01999 "))
    });
    assert!(ok, "paste did not come back: {:?}", s.screen());
}

#[test]
fn resize_reaches_the_child() {
    let s = start("read x; stty size; exec sleep 30", &[], 80, 24, true);
    s.pty.resize(window(100, 30));
    s.pty.write(b"\n".as_slice()).unwrap();
    assert!(s.wait_text(SECS(10), "30 100"), "{:?}", s.screen());
    let app = s.term.lock();
    assert_eq!((app.term.cols(), app.term.lines()), (100, 30));
}

#[test]
fn quick_resizes_leave_child_and_grid_the_same_size() {
    let s = start(
        "printf 'ready\\n'; read x; stty size; exec sleep 30",
        &[],
        210,
        49,
        true,
    );
    assert!(s.wait_text(SECS(10), "ready"));
    // A few font size steps in a row, as fast as the keys come. The PTY is
    // the only thing resized: the sink follows it.
    for (cols, rows) in [
        (200, 47),
        (190, 44),
        (181, 42),
        (190, 44),
        (200, 47),
        (96, 22),
    ] {
        s.pty.resize(window(cols, rows));
    }
    s.pty.write(b"\n".as_slice()).unwrap();
    assert!(s.wait_text(SECS(10), "22 96"), "{:?}", s.screen());
    let app = s.term.lock();
    assert_eq!((app.term.cols(), app.term.lines()), (96, 22));
    assert_eq!(app.resizes.last(), Some(&window(96, 22)));
}

#[test]
fn resize_during_a_synchronized_redraw_keeps_its_layout() {
    // A full-screen redraw laid out for 60 columns, words placed with absolute
    // columns, inside a synchronized update that ends when the test says so.
    let words = "one two three four five six seven eight nine ten eleven";
    let mut frame = String::from("\x1b[?2026h\x1b[H\x1b[2J");
    let mut col = 1;
    for word in words.split(' ') {
        frame += &format!("\x1b[{col}G{word}");
        col += word.len() + 1;
    }
    let path = scratch("sync_redraw");
    std::fs::write(&path, frame).unwrap();
    let script = "cat \"$0\"; read x; printf '\\033[?2026l'; exec sleep 30";
    let file = path.to_string_lossy().into_owned();
    let s = start(script, &[&file], 60, 6, true);
    let synced = |app: &App| app.term.mode().contains(TermMode::SYNC_UPDATE);
    let ok = s.wait(SECS(10), |app| {
        synced(app) && screen_text(&app.term)[0] == words
    });
    assert!(ok, "{:?}", s.screen());

    // The window narrows while the update is held (the program wrote the
    // redraw before it could see the new size), then grows back.
    s.pty.resize(window(20, 6));
    assert!(s.wait(SECS(10), |app| app.term.cols() == 20 && synced(app)));
    s.pty.resize(window(60, 6));
    s.pty.write(b"\n".as_slice()).unwrap();

    // Parsed at the width it was written for and reflowed, the line comes
    // back whole. Parsed at 20 columns, the words would pile up at the
    // margin.
    let ok = s.wait(SECS(10), |app| {
        app.term.cols() == 60 && !synced(app) && all_text(&app.term).iter().any(|l| l == words)
    });
    assert!(ok, "{:?}", all_text(&s.term.lock().term));
}

/// Output the child wrote before a resize, still unparsed when the window
/// changes size, must be parsed at the old size. Holding the terminal lock
/// stands in for a busy consumer: the bytes are read from the PTY but not
/// yet parsed when the resize is requested. Resizing the grid right away
/// (as the UI used to) would put the `c` on top of the `b`.
#[test]
fn output_read_before_a_resize_is_parsed_at_the_old_size() {
    const LINE: &str = "\x1b[1Ga\x1b[40Gb\x1b[70Gc";
    let script = format!("stty -echo; printf 'ready\\n'; read x; printf '{LINE}'; exec sleep 30");
    let s = start(&script, &[], 80, 24, true);
    assert!(s.wait_text(SECS(10), "ready"));

    let guard = s.term.lock();
    s.pty.write(b"\n".as_slice()).unwrap();
    let deadline = Instant::now() + SECS(10);
    while s.pty.buffered() < LINE.len() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.pty.buffered(), LINE.len(), "the line was not read");
    s.pty.resize(window(40, 24));
    std::thread::sleep(Duration::from_millis(50));
    drop(guard);

    let ok = s.wait(SECS(10), |app| {
        !app.resizes.is_empty() && screen_text(&app.term).iter().any(|l| l.starts_with('a'))
    });
    assert!(ok, "{:?}", s.screen());
    let text = s.screen();
    let b = format!("a{}b", " ".repeat(38));
    let c = format!("{}c", " ".repeat(29));
    assert_eq!(&text[..3], &["ready".to_string(), b, c], "{text:?}");
}
