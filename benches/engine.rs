//! Terminal engine throughput. Headless: no window, no GPU.
//!
//! cargo bench --bench engine -- <mode> [options] [files...]
//!
//! Modes:
//!   parse   feed the file straight into a nyx-vt Terminal
//!   full    `cat file` on a real PTY (nyx-pty) into a Terminal behind a
//!           TermLock, as Nyx runs it; ends when the DSR reply after `cat`
//!           is produced
//!
//! Options:
//!   --size COLSxLINES   grid size (default 94x29)
//!   --runs N            runs per file (default 5)
//!   --chunk N           parse mode: bytes per advance() call (default 65536)
//!   --no-render         full mode: no frames (by default a stand-in for the UI
//!                       locks the terminal and reads every visible cell at most
//!                       at 120 Hz after wakeups)
//!   --dir PATH          directory holding the bench files (default benches/data)
//!
//! Files default to ascii color unicode seq cursor (`<name>.txt` in --dir).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use nyx_pty::{Command, Event, Options, Pty, Sink, TermLock, WindowSize, Writer};
use nyx_vt::{Config, Terminal};

const DEFAULT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/benches/data");
const SCROLLBACK: usize = 10_000;

struct Opts {
    mode: String,
    cols: usize,
    lines: usize,
    runs: usize,
    chunk: usize,
    render: bool,
    files: Vec<PathBuf>,
}

fn parse_opts() -> Opts {
    let mut args = std::env::args().skip(1).filter(|a| a != "--bench");
    let mut o = Opts {
        mode: String::new(),
        cols: 94,
        lines: 29,
        runs: 5,
        chunk: 65536,
        render: true,
        files: Vec::new(),
    };
    let mut dir = PathBuf::from(DEFAULT_DIR);
    let mut names = Vec::new();
    let num = |v: Option<String>, what: &str| -> usize {
        v.and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("{what}"))
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--size" => {
                let s = args.next().expect("--size COLSxLINES");
                let (c, l) = s.split_once('x').expect("--size COLSxLINES");
                o.cols = c.parse().expect("--size COLSxLINES");
                o.lines = l.parse().expect("--size COLSxLINES");
            }
            "--runs" => o.runs = num(args.next(), "--runs N").max(1),
            "--chunk" => o.chunk = num(args.next(), "--chunk N").max(1),
            "--no-render" => o.render = false,
            "--dir" => dir = PathBuf::from(args.next().expect("--dir PATH")),
            _ if o.mode.is_empty() => o.mode = a,
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        names = ["ascii", "color", "unicode", "seq", "cursor"]
            .map(String::from)
            .to_vec();
    }
    for n in names {
        let p = PathBuf::from(&n);
        o.files.push(if p.is_file() {
            p
        } else {
            dir.join(format!("{n}.txt"))
        });
    }
    o
}

fn report(label: &str, file: &Path, bytes: usize, secs: &[f64], extra: &str) {
    let mut s = secs.to_vec();
    s.sort_by(f64::total_cmp);
    let mbps = |t: f64| bytes as f64 / 1e6 / t;
    println!(
        "{label:<6} {:<8} {:>7.1} MB  MB/s min {:>7.1} med {:>7.1} max {:>7.1}  (best {:.3}s, med {:.3}s){extra}",
        file.file_stem().unwrap_or_default().to_string_lossy(),
        bytes as f64 / 1e6,
        mbps(s[s.len() - 1]),
        mbps(s[s.len() / 2]),
        mbps(s[0]),
        s[0],
        s[s.len() / 2],
    );
}

fn terminal(cols: usize, lines: usize) -> Terminal {
    let mut t = Terminal::new(
        cols,
        lines,
        Config {
            scrollback: SCROLLBACK,
            ..Config::default()
        },
    );
    t.set_cell_size_px(8, 16);
    t
}

/// Hash of every cell of history and screen, the cursor and the history
/// length, to check that runs (and modes) end in the same state.
fn fingerprint(t: &Terminal) -> u64 {
    let mut h = DefaultHasher::new();
    for line in -(t.history_len() as i32)..t.lines() as i32 {
        for c in t.row(line).map(|r| r.cells()).unwrap_or_default() {
            (c.ch, c.fg, c.bg, c.flags).hash(&mut h);
        }
    }
    let c = t.cursor();
    (c.line, c.col, c.pending_wrap, t.history_len()).hash(&mut h);
    h.finish()
}

fn parse(data: &[u8], o: &Opts) -> (f64, u64) {
    let mut t = terminal(o.cols, o.lines);
    let start = Instant::now();
    for c in data.chunks(o.chunk) {
        t.advance(c);
        // A host drains these after every read.
        t.drain_events().for_each(drop);
        let _ = t.take_replies();
    }
    let secs = start.elapsed().as_secs_f64();
    (secs, fingerprint(&t))
}

enum Ui {
    Wakeup,
    /// The last expected cursor report was produced: when, and the
    /// fingerprint of the grid at that point.
    Done(Instant, u64),
}

/// The app's sink: feeds the terminal, writes its replies to the PTY,
/// resizes in stream order, and reports the final DSR reply.
struct App {
    term: Terminal,
    writer: Writer,
    reports: usize,
    want: usize,
    ui: Sender<Ui>,
}

impl App {
    fn flush(&mut self) {
        self.term.drain_events().for_each(drop);
        if self.term.has_replies() {
            let replies = self.term.take_replies();
            self.reports += replies.iter().filter(|&&b| b == b'R').count();
            let _ = self.writer.write(replies);
            if self.reports == self.want {
                let at = Instant::now();
                let _ = self.ui.send(Ui::Done(at, fingerprint(&self.term)));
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
        self.flush();
    }
}

/// One `cat file` through the PTY. Returns (seconds from spawn until the
/// reply is produced, wakeups, fingerprint of the final grid).
fn full(file: &Path, reports: usize, o: &Opts) -> (f64, usize, u64) {
    let (tx, rx) = mpsc::channel();
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "cat \"$0\"; printf '\\033[6n'; exec sleep 30"])
        .arg(file);
    let size = WindowSize::with_cells(o.cols as u16, o.lines as u16, 8, 16);

    let start = Instant::now();
    let pty = Pty::spawn(&cmd, size, Options::default()).expect("spawn");
    let app = App {
        term: terminal(o.cols, o.lines),
        writer: pty.writer(),
        reports: 0,
        want: reports,
        ui: tx.clone(),
    };
    let term = Arc::new(TermLock::new(app));
    pty.attach(term.clone(), move |ev| {
        if ev == Event::Wakeup {
            let _ = tx.send(Ui::Wakeup);
        }
    })
    .expect("attach");

    // The UI thread: a wakeup marks the pane dirty, and a frame (lock, read
    // every visible cell) is drawn at most every 8.3 ms.
    let frame = Duration::from_micros(8333);
    let mut last_frame = Instant::now() - frame;
    let (mut dirty, mut wakeups, mut sum) = (false, 0, 0u64);
    let deadline = Instant::now() + Duration::from_secs(120);
    let (done, fp) = loop {
        let wait = if dirty && o.render {
            frame.saturating_sub(last_frame.elapsed())
        } else {
            deadline.saturating_duration_since(Instant::now())
        };
        match rx.recv_timeout(wait) {
            Ok(Ui::Wakeup) => {
                wakeups += 1;
                dirty = true;
            }
            Ok(Ui::Done(at, fp)) => break (at, fp),
            Err(RecvTimeoutError::Timeout) => {
                assert!(
                    Instant::now() < deadline,
                    "no DSR reply from {}",
                    file.display()
                )
            }
            Err(e) => panic!("{e}"),
        }
        if o.render && dirty && last_frame.elapsed() >= frame {
            last_frame = Instant::now();
            dirty = false;
            let app = term.lock();
            for y in 0..app.term.lines() {
                for cell in app.term.viewport_row(y).cells() {
                    sum = sum.wrapping_add(cell.ch as u64);
                }
            }
        }
    };
    let secs = done.duration_since(start).as_secs_f64();
    std::hint::black_box(sum);
    pty.close(Duration::from_secs(5));
    (secs, wakeups, fp)
}

fn main() {
    let o = parse_opts();
    if o.mode != "parse" && o.mode != "full" {
        eprintln!(
            "usage: engine parse|full [--size CxL] [--runs N] [--chunk N] [--no-render] [--dir PATH] [files]"
        );
        std::process::exit(2);
    }
    for f in &o.files {
        let raw = match std::fs::read(f) {
            Ok(raw) => raw,
            Err(e) => {
                eprintln!("skipping {}: {e}", f.display());
                continue;
            }
        };
        let mut secs = Vec::new();
        let mut prints = Vec::new();
        if o.mode == "parse" {
            // What the terminal really receives: the PTY's ONLCR turns every
            // LF into CR LF.
            let mut data = Vec::with_capacity(raw.len() + raw.len() / 16);
            for &b in &raw {
                if b == b'\n' {
                    data.push(b'\r');
                }
                data.push(b);
            }
            for _ in 0..o.runs {
                let (s, fp) = parse(&data, &o);
                secs.push(s);
                prints.push(fp);
            }
            let fp = format!("  fp {:016x}", prints[0]);
            report("parse", f, data.len(), &secs, &fp);
        } else {
            let reports = 1 + raw.windows(4).filter(|w| w == b"\x1b[6n").count();
            let mut wakeups = Vec::new();
            for _ in 0..o.runs {
                let (s, w, fp) = full(f, reports, &o);
                secs.push(s);
                wakeups.push(w);
                prints.push(fp);
                std::thread::sleep(Duration::from_millis(50));
            }
            wakeups.sort();
            let extra = format!(
                "  fp {:016x}  wakeups med {}",
                prints[0],
                wakeups[wakeups.len() / 2]
            );
            report("full", f, raw.len(), &secs, &extra);
        }
        if prints.windows(2).any(|w| w[0] != w[1]) {
            println!("!! fingerprint differs between runs for {}", f.display());
        }
    }
}
