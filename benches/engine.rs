//! Terminal engine throughput harness. Headless: no window, no renderer.
//!
//! cargo bench --bench engine -- <mode> [options] [files...]
//!
//! Modes:
//!   pty     spawn `cat file` on a pty and drain the master, discarding bytes
//!   parse   feed the file straight into a Term through the vte processor
//!   full    PTY + event loop + Term, ends when the DSR reply after `cat` comes back
//!
//! Options:
//!   --engine new|old|both   vendored engine, crates.io engine, or both (default both)
//!   --size COLSxLINES       grid size (default 94x29)
//!   --runs N                runs per file (default 5)
//!   --chunk N               parse mode: bytes per advance() call (default 65536)
//!   --no-render             full mode: do not draw frames (by default the UI stand-in
//!                           locks and walks the grid at most at 120 Hz after wakeups)
//!   --dir PATH              directory holding the bench files
//!
//! Files default to ascii color unicode seq cursor (.txt) in --dir.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DEFAULT_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/benches/data");
fn scrollback() -> usize {
    std::env::var("SCROLLBACK").ok().and_then(|s| s.parse().ok()).unwrap_or(10_000)
}

struct Opts {
    mode: String,
    engines: Vec<&'static str>,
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
        engines: vec!["old", "new"],
        cols: 94,
        lines: 29,
        runs: 5,
        chunk: 65536,
        render: true,
        files: Vec::new(),
    };
    let mut dir = PathBuf::from(DEFAULT_DIR);
    let mut names = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--engine" => {
                o.engines = match args.next().as_deref() {
                    Some("new") => vec!["new"],
                    Some("old") => vec!["old"],
                    _ => vec!["old", "new"],
                }
            }
            "--size" => {
                let s = args.next().expect("--size COLSxLINES");
                let (c, l) = s.split_once('x').expect("--size COLSxLINES");
                o.cols = c.parse().unwrap();
                o.lines = l.parse().unwrap();
            }
            "--runs" => o.runs = args.next().unwrap().parse().unwrap(),
            "--chunk" => o.chunk = args.next().unwrap().parse().unwrap(),
            "--no-render" => o.render = false,
            "--dir" => dir = PathBuf::from(args.next().unwrap()),
            _ if o.mode.is_empty() => o.mode = a,
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        names = ["ascii", "color", "unicode", "seq", "cursor"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    for n in names {
        let p = PathBuf::from(&n);
        o.files.push(if p.exists() {
            p
        } else {
            dir.join(format!("{n}.txt"))
        });
    }
    o
}

fn stats(mbps: &mut [f64]) -> (f64, f64, f64) {
    mbps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let max = mbps[mbps.len() - 1];
    let min = mbps[0];
    let med = mbps[mbps.len() / 2];
    (min, med, max)
}

fn report(label: &str, file: &Path, bytes: usize, secs: &[f64], extra: &str) {
    let mut mbps: Vec<f64> = secs.iter().map(|s| bytes as f64 / 1e6 / s).collect();
    let (min, med, max) = stats(&mut mbps);
    let mut s = secs.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "{label:<10} {:<8} {:>7.1} MB  MB/s min {:>7.1} med {:>7.1} max {:>7.1}  (best {:.3}s, med {:.3}s){extra}",
        file.file_stem().unwrap().to_string_lossy(),
        bytes as f64 / 1e6,
        min,
        med,
        max,
        s[0],
        s[s.len() / 2],
    );
}

/// Raw pty throughput: `cat file` on a pty, master drained with blocking reads.
fn pty_drain(file: &Path, cols: u16, lines: u16) -> (f64, usize, Vec<usize>) {
    unsafe {
        let mut master = 0;
        let mut slave = 0;
        let mut ws: libc::winsize = std::mem::zeroed();
        ws.ws_col = cols;
        ws.ws_row = lines;
        // SAFETY: plain libc calls on fds we own; the child only dup2s and execs.
        assert_eq!(
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ws
            ),
            0
        );
        let mut tio: libc::termios = std::mem::zeroed();
        libc::tcgetattr(master, &mut tio);
        if std::env::var("PTY_SPEED").is_ok() {
            let speed: libc::speed_t = std::env::var("PTY_SPEED").unwrap().parse().unwrap();
            libc::cfsetospeed(&mut tio, speed);
            libc::cfsetispeed(&mut tio, speed);
            libc::tcsetattr(master, libc::TCSANOW, &tio);
            libc::tcgetattr(master, &mut tio);
        }
        if std::env::var("PTY_VERBOSE").is_ok() {
            eprintln!("ospeed {} ispeed {}", tio.c_ospeed, tio.c_ispeed);
        }
        let t0 = Instant::now();
        let mut cmd = std::process::Command::new("/bin/cat");
        cmd.arg(file);
        use std::os::fd::FromRawFd;
        use std::os::unix::process::CommandExt;
        let s = std::fs::File::from_raw_fd(slave);
        cmd.stdin(s.try_clone().unwrap())
            .stderr(s.try_clone().unwrap())
            .stdout(s);
        cmd.pre_exec(move || {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            libc::close(master);
            Ok(())
        });
        let mut child = cmd.spawn().unwrap();
        drop(cmd);
        let mut buf = vec![0u8; 1 << 20];
        let mut total = 0usize;
        // Read-size histogram in powers of two.
        let mut hist = vec![0usize; 22];
        // PTY_POLL=1: nonblocking fd, poll() before reads, like an event loop.
        let poll = std::env::var("PTY_POLL").is_ok();
        if poll {
            libc::fcntl(master, libc::F_SETFL, libc::fcntl(master, libc::F_GETFL) | libc::O_NONBLOCK);
        }
        let poll_first = std::env::var("PTY_POLL").as_deref() == Ok("2");
        loop {
            if poll_first {
                let mut pfd = libc::pollfd { fd: master, events: libc::POLLIN, revents: 0 };
                libc::poll(&mut pfd, 1, -1);
            }
            let n = libc::read(master, buf.as_mut_ptr().cast(), buf.len());
            if n < 0 && poll && std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock {
                let mut pfd = libc::pollfd { fd: master, events: libc::POLLIN, revents: 0 };
                libc::poll(&mut pfd, 1, -1);
                continue;
            }
            if n <= 0 {
                break;
            }
            total += n as usize;
            hist[(usize::BITS - (n as usize).leading_zeros()) as usize] += 1;
        }
        let secs = t0.elapsed().as_secs_f64();
        let _ = child.wait();
        libc::close(master);
        (secs, total, hist)
    }
}

macro_rules! engine {
    ($m:ident, $krate:ident) => {
        mod $m {
            use std::path::Path;
            use std::sync::Arc;
            use std::sync::mpsc;
            use std::time::{Duration, Instant};

            use $krate as at;
            use at::event::{Event, EventListener, WindowSize};
            use at::event_loop::{EventLoop, Msg};
            use at::grid::Dimensions;
            use at::sync::FairMutex;
            use at::term::test::TermSize;
            use at::term::{Config, Term};
            use at::vte::ansi::Processor;

            pub enum Ui {
                Wakeup,
                Write(String),
            }

            #[derive(Clone)]
            pub struct Listener(Option<mpsc::Sender<Ui>>);

            impl EventListener for Listener {
                fn send_event(&self, event: Event) {
                    let Some(tx) = &self.0 else { return };
                    let _ = match event {
                        Event::Wakeup => tx.send(Ui::Wakeup),
                        Event::PtyWrite(s) => tx.send(Ui::Write(s)),
                        _ => Ok(()),
                    };
                }
            }

            fn term(cols: usize, lines: usize, l: Listener) -> Term<Listener> {
                let config = Config {
                    scrolling_history: super::scrollback(),
                    ..Default::default()
                };
                Term::new(config, &TermSize::new(cols, lines), l)
            }

            /// Cheap fingerprint of the visible grid and cursor, to spot divergence.
            pub fn fingerprint(t: &Term<Listener>) -> u64 {
                let mut h: u64 = 0xcbf29ce484222325;
                let mut mix = |v: u64| {
                    h ^= v;
                    h = h.wrapping_mul(0x100000001b3);
                };
                for cell in t.grid().display_iter() {
                    mix(cell.c as u64);
                    mix(cell.flags.bits() as u64);
                    mix(format!("{:?}{:?}", cell.fg, cell.bg).len() as u64);
                }
                let c = t.grid().cursor.point;
                mix(c.line.0 as u64);
                mix(c.column.0 as u64);
                mix(t.grid().history_size() as u64);
                h
            }

            pub fn parse(data: &[u8], cols: usize, lines: usize, chunk: usize) -> (f64, u64) {
                let mut t = term(cols, lines, Listener(None));
                let mut p: Processor = Processor::new();
                let t0 = Instant::now();
                for c in data.chunks(chunk) {
                    p.advance(&mut t, c);
                }
                let secs = t0.elapsed().as_secs_f64();
                (secs, fingerprint(&t))
            }

            /// Runs `cat file` then a DSR query in the shell. A stand-in for the UI
            /// thread receives the terminal events like Nyx does: wakeups mark the
            /// pane dirty and a frame (lock + walk of the visible grid) is drawn at
            /// most every 8.3 ms; the DSR reply is written back through the event
            /// loop. Returns (seconds until the reply is seen, wakeups received).
            pub fn full(file: &Path, cols: usize, lines: usize, render: bool) -> (f64, usize) {
                let (tx, rx) = mpsc::channel();
                let listener = Listener(Some(tx));
                let t = Arc::new(FairMutex::new(term(cols, lines, listener.clone())));
                let ws = WindowSize {
                    num_cols: cols as u16,
                    num_lines: lines as u16,
                    cell_width: 8,
                    cell_height: 16,
                };
                let opts = at::tty::Options {
                    shell: Some(at::tty::Shell::new(
                        "/bin/sh".into(),
                        vec![
                            "-c".into(),
                            "cat \"$0\"; printf '\\033[6n'; exec sleep 5".into(),
                            file.to_string_lossy().into_owned(),
                        ],
                    )),
                    working_directory: None,
                    drain_on_exit: false,
                    env: Default::default(),
                };
                let t0 = Instant::now();
                let pty = at::tty::new(&opts, ws, 0).unwrap();
                let el = EventLoop::new(t.clone(), listener, pty, false, false).unwrap();
                let sender = el.channel();
                let handle = el.spawn();

                let frame = Duration::from_micros(8333);
                let mut last_frame = Instant::now() - frame;
                let mut dirty = false;
                let mut wakeups = 0;
                let mut sum = 0u64;
                let deadline = Instant::now() + Duration::from_secs(60);
                let done = loop {
                    let wait = if dirty && render {
                        frame.saturating_sub(last_frame.elapsed())
                    } else {
                        deadline.saturating_duration_since(Instant::now())
                    };
                    match rx.recv_timeout(wait) {
                        Ok(Ui::Wakeup) => {
                            wakeups += 1;
                            dirty = true;
                        }
                        Ok(Ui::Write(s)) => {
                            let now = Instant::now();
                            let _ = sender.send(Msg::Input(s.into_bytes().into()));
                            break now;
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            assert!(Instant::now() < deadline, "no DSR reply");
                        }
                        Err(e) => panic!("{e}"),
                    }
                    if render && dirty && last_frame.elapsed() >= frame {
                        last_frame = Instant::now();
                        dirty = false;
                        let t = t.lock();
                        for cell in t.renderable_content().display_iter {
                            sum = sum.wrapping_add(cell.c as u64);
                        }
                    }
                };
                let secs = done.duration_since(t0).as_secs_f64();
                let _ = sender.send(Msg::Shutdown);
                let _ = handle.join();
                std::hint::black_box(sum);
                let _ = t.lock().grid().columns();
                (secs, wakeups)
            }
        }
    };
}

engine!(new, alacritty_terminal);
engine!(old, alacritty_upstream);

fn main() {
    // Nyx creates panes on the main thread, which runs at user-interactive QoS;
    // threads it spawns inherit that. Do the same so both engines get it.
    // SAFETY: sets the QoS of the calling thread only.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
    let o = parse_opts();
    match o.mode.as_str() {
        "pty" => {
            for f in &o.files {
                let mut secs = Vec::new();
                let mut bytes = 0;
                let mut hist = Vec::new();
                for _ in 0..o.runs {
                    let (s, b, h) = pty_drain(f, o.cols as u16, o.lines as u16);
                    secs.push(s);
                    bytes = b;
                    hist = h;
                }
                let reads: usize = hist.iter().sum();
                let top: Vec<String> = hist
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| **n * 20 > reads)
                    .map(|(i, n)| format!("<{}:{}%", 1usize << i, n * 100 / reads))
                    .collect();
                report(
                    "pty",
                    f,
                    bytes,
                    &secs,
                    &format!("  reads {reads}, avg {} B, {}", bytes / reads.max(1), top.join(" ")),
                );
            }
        }
        "parse" => {
            for f in &o.files {
                // What the terminal really receives: the pty's ONLCR turns
                // every LF into CR LF.
                let raw = std::fs::read(f).unwrap();
                let mut data = Vec::with_capacity(raw.len() + raw.len() / 32);
                for &b in &raw {
                    if b == b'\n' {
                        data.push(b'\r');
                    }
                    data.push(b);
                }
                let mut prints = Vec::new();
                for e in &o.engines {
                    let mut secs = Vec::new();
                    let mut fp = 0;
                    for _ in 0..o.runs {
                        let (s, h) = match *e {
                            "new" => new::parse(&data, o.cols, o.lines, o.chunk),
                            _ => old::parse(&data, o.cols, o.lines, o.chunk),
                        };
                        secs.push(s);
                        fp = h;
                    }
                    prints.push(fp);
                    report(&format!("parse-{e}"), f, data.len(), &secs, &format!("  fp {fp:016x}"));
                }
                if prints.windows(2).any(|w| w[0] != w[1]) {
                    println!("!! fingerprint mismatch for {}", f.display());
                }
            }
        }
        "full" => {
            for f in &o.files {
                let bytes = std::fs::metadata(f).unwrap().len() as usize;
                for e in &o.engines {
                    let mut secs = Vec::new();
                    let mut wakeups = Vec::new();
                    for _ in 0..o.runs {
                        let (s, w) = match *e {
                            "new" => new::full(f, o.cols, o.lines, o.render),
                            _ => old::full(f, o.cols, o.lines, o.render),
                        };
                        secs.push(s);
                        wakeups.push(w);
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    wakeups.sort();
                    let w = format!("  wakeups med {}", wakeups[wakeups.len() / 2]);
                    report(&format!("full-{e}"), f, bytes, &secs, &w);
                }
            }
        }
        _ => {
            eprintln!("usage: engine pty|parse|full [--engine new|old|both] [--size CxL] [--runs N] [--chunk N] [--render] [files]");
            std::process::exit(2);
        }
    }
}
