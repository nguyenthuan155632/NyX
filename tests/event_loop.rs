//! End-to-end tests of the PTY event loop: real child processes on a real PTY,
//! driven through `EventLoop` like Nyx does.
//!
//! The vendored engine (blocking reader thread + parser thread) is compared
//! against the crates.io engine on the same child output.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const BENCH_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/benches/data");

macro_rules! harness {
    ($m:ident, $krate:ident) => {
        #[allow(dead_code)]
        mod $m {
            use std::sync::{mpsc, Arc};
            use std::thread::JoinHandle;
            use std::time::Duration;

            use $krate as at;
            use at::event::{Event, EventListener, WindowSize};
            use at::event_loop::{EventLoop, EventLoopSender, Msg, State};
            use at::grid::Dimensions;
            use at::index::{Column, Line};
            use at::sync::FairMutex;
            use at::term::test::TermSize;
            use at::term::{Config, Term};
            use at::tty::{self, Pty};

            #[derive(Debug)]
            pub enum Ev {
                Wakeup,
                Write(String),
                ChildExit(Option<i32>),
                Exit,
                Other(String),
            }

            #[derive(Clone)]
            pub struct Listener(pub mpsc::Sender<Ev>);

            impl EventListener for Listener {
                fn send_event(&self, event: Event) {
                    let ev = match event {
                        Event::Wakeup => Ev::Wakeup,
                        Event::PtyWrite(s) => Ev::Write(s),
                        Event::ChildExit(status) => Ev::ChildExit(status.code()),
                        Event::Exit => Ev::Exit,
                        other => Ev::Other(format!("{other:?}")),
                    };
                    let _ = self.0.send(ev);
                }
            }

            pub struct Session {
                pub term: Arc<FairMutex<Term<Listener>>>,
                pub sender: EventLoopSender,
                pub events: mpsc::Receiver<Ev>,
                pub handle: Option<JoinHandle<(EventLoop<Pty, Listener>, State)>>,
            }

            pub fn window(cols: usize, lines: usize) -> WindowSize {
                WindowSize {
                    num_cols: cols as u16,
                    num_lines: lines as u16,
                    cell_width: 8,
                    cell_height: 16,
                }
            }

            pub fn start(
                program: &str,
                args: &[&str],
                cols: usize,
                lines: usize,
                drain_on_exit: bool,
            ) -> Session {
                let (tx, events) = mpsc::channel();
                let listener = Listener(tx);
                let config = Config { scrolling_history: 1000, ..Default::default() };
                let term = Term::new(config, &TermSize::new(cols, lines), listener.clone());
                let term = Arc::new(FairMutex::new(term));
                let options = tty::Options {
                    shell: Some(tty::Shell::new(
                        program.into(),
                        args.iter().map(|s| s.to_string()).collect(),
                    )),
                    working_directory: None,
                    drain_on_exit,
                    env: Default::default(),
                };
                let pty = tty::new(&options, window(cols, lines), 0).unwrap();
                let event_loop =
                    EventLoop::new(term.clone(), listener, pty, drain_on_exit, false).unwrap();
                let sender = event_loop.channel();
                let handle = Some(event_loop.spawn());
                Session { term, sender, events, handle }
            }

            impl Session {
                /// Answer terminal replies like the UI does, until `stop` says so
                /// or the timeout expires. Returns whether `stop` fired.
                pub fn pump(&self, timeout: Duration, stop: impl FnMut(&Ev) -> bool) -> bool {
                    self.pump_with(timeout, true, stop)
                }

                /// Like `pump`, optionally without writing replies back (the tty
                /// would echo them at a time that depends on scheduling).
                pub fn pump_with(
                    &self,
                    timeout: Duration,
                    reply: bool,
                    mut stop: impl FnMut(&Ev) -> bool,
                ) -> bool {
                    let deadline = std::time::Instant::now() + timeout;
                    loop {
                        let left = deadline.saturating_duration_since(std::time::Instant::now());
                        match self.events.recv_timeout(left) {
                            Ok(ev) => {
                                if let (true, Ev::Write(s)) = (reply, &ev) {
                                    let _ = self.sender.send(Msg::Input(s.clone().into_bytes().into()));
                                }
                                if stop(&ev) {
                                    return true;
                                }
                            },
                            Err(_) => return false,
                        }
                    }
                }

                pub fn input(&self, bytes: &[u8]) {
                    self.sender.send(Msg::Input(bytes.to_vec().into())).unwrap();
                }

                pub fn resize(&self, cols: usize, lines: usize) {
                    self.term.lock().resize(TermSize::new(cols, lines));
                    self.sender.send(Msg::Resize(window(cols, lines))).unwrap();
                }

                /// Shut the loop down and wait for its thread, at most `timeout`.
                pub fn shutdown(&mut self, timeout: Duration) -> bool {
                    let _ = self.sender.send(Msg::Shutdown);
                    self.join(timeout)
                }

                pub fn join(&mut self, timeout: Duration) -> bool {
                    let handle = self.handle.take().unwrap();
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        // Dropping the result drops the PTY, which waits for the child.
                        drop(handle.join());
                        let _ = tx.send(());
                    });
                    rx.recv_timeout(timeout).is_ok()
                }

                /// Every cell of history and screen, plus the cursor.
                pub fn snapshot(&self) -> Vec<String> {
                    snapshot(&self.term.lock())
                }

            }

            /// The state of a terminal fed `bytes` in one go, without a PTY.
            pub fn reference(bytes: &[u8], cols: usize, lines: usize) -> Vec<String> {
                let (tx, _rx) = mpsc::channel();
                let config = Config { scrolling_history: 1000, ..Default::default() };
                let mut term = Term::new(config, &TermSize::new(cols, lines), Listener(tx));
                let mut processor: at::vte::ansi::Processor = at::vte::ansi::Processor::new();
                processor.advance(&mut term, bytes);
                snapshot(&term)
            }

            pub fn snapshot(term: &Term<Listener>) -> Vec<String> {
                    let grid = term.grid();
                    let mut out = Vec::new();
                    for line in grid.topmost_line().0..=grid.bottommost_line().0 {
                        let row = &grid[Line(line)];
                        let cells: Vec<String> =
                            (0..grid.columns()).map(|c| format!("{:?}", row[Column(c)])).collect();
                        out.push(cells.join("|"));
                    }
                    out.push(format!(
                        "cursor {:?} wrap {}",
                        grid.cursor.point, grid.cursor.input_needs_wrap
                    ));
                    out
            }

            impl Session {
                /// The visible text, one string per line, trailing spaces trimmed.
                pub fn screen_text(&self) -> Vec<String> {
                    let term = self.term.lock();
                    let grid = term.grid();
                    (0..grid.screen_lines() as i32)
                        .map(|l| {
                            let row = &grid[Line(l)];
                            let s: String = (0..grid.columns()).map(|c| row[Column(c)].c).collect();
                            s.trim_end().to_string()
                        })
                        .collect()
                }
            }
        }
    };
}

harness!(new, alacritty_terminal);
harness!(old, alacritty_upstream);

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

const SCRIPT: &str = "cat \"$0\"; printf '\\033[6n'; exec sleep 30";

/// What the vendored engine shows after `cat file` through a real PTY must be
/// what the crates.io engine shows when fed the same bytes in one go. (Feeding
/// upstream through a PTY would make the reference depend on read boundaries:
/// upstream vte drops a character when a multi-byte one is split across reads.)
#[test]
fn same_grid_as_upstream_through_a_real_pty() {
    for (name, path) in inputs() {
        let file = path.to_string_lossy().into_owned();
        let args = ["-c", SCRIPT, file.as_str()];

        let mut session = new::start("/bin/sh", &args, 94, 29, false);

        // The DSR after `cat` comes back as a PtyWrite once all output was
        // parsed; count the cursor reports the file itself asks for too.
        let data = std::fs::read(&path).unwrap();
        let expected = 1 + data.windows(4).filter(|w| w == b"\x1b[6n").count();
        let mut reports = 0;
        let done = session.pump_with(Duration::from_secs(60), false, |ev| {
            reports += matches!(ev, new::Ev::Write(s) if s.ends_with('R')) as usize;
            reports == expected
        });
        assert!(done, "{name}: no final DSR reply");
        let got = session.snapshot();
        assert!(session.shutdown(Duration::from_secs(5)), "{name}: loop did not stop");

        // The PTY turns LF into CR LF.
        let mut bytes = Vec::with_capacity(data.len() * 11 / 10);
        for &b in &data {
            if b == b'\n' {
                bytes.push(b'\r');
            }
            bytes.push(b);
        }
        bytes.extend_from_slice(b"\x1b[6n");
        let want = old::reference(&bytes, 94, 29);

        assert_eq!(want.len(), got.len(), "{name}: line count differs");
        for (i, (w, g)) in want.iter().zip(&got).enumerate() {
            assert_eq!(w, g, "{name}: line {i} differs");
        }
        eprintln!("{name}: {} lines identical", want.len());
    }
}

#[test]
fn shutdown_while_child_is_silent() {
    let mut s = new::start("/bin/sh", &["-c", "exec sleep 30"], 80, 24, false);
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    assert!(s.shutdown(Duration::from_secs(3)), "event loop did not stop");
    assert!(start.elapsed() < Duration::from_secs(2));
}

/// The PTY is dropped (and waits for the child) right after the loop stops.
/// A child blocked writing into a full PTY can only finish exiting once its
/// output drains, so the reader has to keep draining after shutdown.
#[test]
fn shutdown_during_a_flood() {
    for _ in 0..5 {
        let mut s = new::start("/bin/sh", &["-c", "exec yes nyx-flood"], 80, 24, false);
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        assert!(s.shutdown(Duration::from_secs(3)), "event loop did not stop");
        assert!(start.elapsed() < Duration::from_secs(1), "took {:?}", start.elapsed());
    }
}

/// After the PTY is dropped the reader must let go of the master, or processes
/// still holding the slave never see the hangup.
#[test]
fn reader_releases_the_pty_for_background_holders() {
    let marker = scratch("hangup-marker");
    let _ = std::fs::remove_file(&marker);
    // A background job that keeps the slave open and reports when reading from
    // it fails, which only happens once the master is fully closed.
    let script = format!(
        "(trap '' HUP; while read -r line; do :; done; touch '{}') </dev/tty & exec sleep 30",
        marker.display()
    );
    let mut s = new::start("/bin/sh", &["-c", &script], 80, 24, false);
    std::thread::sleep(Duration::from_millis(200));
    assert!(s.shutdown(Duration::from_secs(3)), "event loop did not stop");
    let deadline = Instant::now() + Duration::from_secs(3);
    while !marker.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(marker.exists(), "background reader never saw the hangup");
}

#[test]
fn child_exit_is_reported_after_its_output() {
    let mut s = new::start("/bin/sh", &["-c", "printf 'hello world'; exit 3"], 80, 24, true);
    let (tx, rx) = mpsc::channel();
    let got_exit = s.pump(Duration::from_secs(5), |ev| {
        if let new::Ev::ChildExit(code) = ev {
            let _ = tx.send(*code);
        }
        matches!(ev, new::Ev::Exit) || matches!(ev, new::Ev::Wakeup) && rx.try_recv().is_ok()
    });
    assert!(got_exit, "no exit events");
    assert!(s.join(Duration::from_secs(3)), "event loop did not stop after the child exited");
    assert_eq!(s.screen_text()[0], "hello world");
}

#[test]
fn input_reaches_the_child_and_its_output_comes_back() {
    let mut s = new::start("/bin/cat", &[], 80, 24, false);
    std::thread::sleep(Duration::from_millis(100));
    s.input(b"ping\n");
    let ok = s.pump(Duration::from_secs(5), |_| false);
    assert!(!ok);
    // Echoed by the tty, then written back by cat.
    let text = s.screen_text();
    assert_eq!(&text[..2], &["ping".to_string(), "ping".to_string()], "{text:?}");

    // A large paste: more than the kernel buffers, so writes must cope with a
    // full PTY while the reader keeps draining.
    let line = "0123456789".repeat(7);
    let mut paste = String::new();
    for i in 0..2000 {
        paste.push_str(&format!("{i:05} {line}\n"));
    }
    s.input(paste.as_bytes());
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        s.pump(Duration::from_millis(50), |_| false);
        let text = s.screen_text();
        if text.iter().rev().take(3).any(|l| l.starts_with("01999 ")) {
            break;
        }
    }
    let text = s.screen_text();
    assert!(text.iter().any(|l| l.starts_with("01999 ")), "paste did not come back: {text:?}");
    assert!(s.shutdown(Duration::from_secs(3)));
}

#[test]
fn resize_reaches_the_child() {
    let mut s = new::start("/bin/sh", &["-c", "read x; stty size; exec sleep 30"], 80, 24, false);
    std::thread::sleep(Duration::from_millis(100));
    s.resize(100, 30);
    std::thread::sleep(Duration::from_millis(50));
    s.input(b"\n");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        s.pump(Duration::from_millis(50), |_| false);
        if s.screen_text().iter().any(|l| l == "30 100") {
            break;
        }
    }
    let text = s.screen_text();
    assert!(text.iter().any(|l| l == "30 100"), "{text:?}");
    assert!(s.shutdown(Duration::from_secs(3)));
}



/// Resize the terminal the way the UI does: through the event loop, which
/// keeps the resize in its place in the output.
fn resize_in_order(s: &new::Session, cols: usize, lines: usize) {
    use alacritty_terminal::event_loop::Msg;
    s.sender.send(Msg::ResizeTerminal(new::window(cols, lines))).unwrap();
}

fn wait_for(s: &new::Session, timeout: Duration, mut done: impl FnMut(&[String]) -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        s.pump(Duration::from_millis(20), |_| false);
        if done(&s.screen_text()) {
            return true;
        }
    }
    false
}

#[test]
fn quick_resizes_leave_child_and_grid_the_same_size() {
    let mut s = new::start("/bin/sh", &["-c", "read x; stty size; exec sleep 30"], 210, 49, false);
    std::thread::sleep(Duration::from_millis(100));
    // A few font size steps in a row, as fast as the keys come.
    for (cols, lines) in [(200, 47), (190, 44), (181, 42), (190, 44), (200, 47), (96, 22)] {
        resize_in_order(&s, cols, lines);
    }
    s.input(b"\n");
    assert!(wait_for(&s, Duration::from_secs(5), |text| text.iter().any(|l| l == "22 96")), "{:?}", s.screen_text());
    let term = s.term.lock();
    use alacritty_terminal::grid::Dimensions;
    assert_eq!((term.columns(), term.screen_lines()), (96, 22));
    drop(term);
    assert!(s.shutdown(Duration::from_secs(3)));
}

#[test]
fn resize_during_a_synchronized_redraw_keeps_its_layout() {
    // A full-screen redraw laid out for 60 columns, words placed with absolute
    // columns, held in a synchronized update that ends a little later.
    let words = "one two three four five six seven eight nine ten eleven";
    let mut frame = String::from("\x1b[?2026h\x1b[H\x1b[2J");
    let mut col = 1;
    for word in words.split(' ') {
        frame += &format!("\x1b[{col}G{word}");
        col += word.len() + 1;
    }
    let path = scratch("sync_redraw");
    std::fs::write(&path, frame).unwrap();
    let script = format!("printf 'ready\\n'; cat '{}'; sleep 0.5; printf '\\033[?2026l'; exec sleep 30", path.display());
    let mut s = new::start("/bin/sh", &["-c", &script], 60, 6, false);
    assert!(wait_for(&s, Duration::from_secs(5), |text| text.iter().any(|l| l == "ready")));

    // The redraw is read and held back by now; the window narrows before the
    // update ends (the program has not seen the new size when it wrote it).
    std::thread::sleep(Duration::from_millis(40));
    resize_in_order(&s, 20, 6);
    std::thread::sleep(Duration::from_millis(700));
    resize_in_order(&s, 60, 6);

    // Parsed at the width it was written for and reflowed, the line comes back
    // whole. Parsed at 20 columns, the words would pile up at the margin, wrap,
    // and spread over the screen when it grows again.
    let all_lines = |s: &new::Session| {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line};
        let term = s.term.lock();
        let grid = term.grid();
        (grid.topmost_line().0..=grid.bottommost_line().0)
            .map(|l| (0..grid.columns()).map(|c| grid[Line(l)][Column(c)].c).collect::<String>().trim_end().to_owned())
            .collect::<Vec<_>>()
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !all_lines(&s).iter().any(|l| l == words) {
        s.pump(Duration::from_millis(20), |_| false);
    }
    let lines = all_lines(&s);
    assert!(lines.iter().any(|l| l == words), "{lines:?}");
    assert!(s.shutdown(Duration::from_secs(3)));
}
