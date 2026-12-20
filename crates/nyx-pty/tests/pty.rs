//! End-to-end tests on real PTYs with real child processes. None of them runs
//! the user's shell configuration: children are /bin/sh, /bin/cat and the like.

#![cfg(target_os = "macos")]

mod common;

use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use common::*;
use nyx_pty::{Command, Event, Login, Options, Pty, Sink, TermLock, WindowSize};

const SECS: fn(u64) -> Duration = Duration::from_secs;

/// Running hash and count of everything received.
struct HashSink {
    hash: u64,
    len: usize,
}

impl Sink for HashSink {
    fn advance(&mut self, bytes: &[u8]) {
        hash(&mut self.hash, bytes);
        self.len += bytes.len();
    }
}

/// Bench files from `NYX_BENCH_DATA` (ascii, color, unicode, seq, cursor),
/// else a generated file with every byte value and many line feeds.
fn bulk_inputs() -> Vec<(String, PathBuf)> {
    if let Ok(dir) = std::env::var("NYX_BENCH_DATA") {
        let files: Vec<_> = ["ascii", "color", "unicode", "seq", "cursor"]
            .iter()
            .map(|n| (n.to_string(), PathBuf::from(&dir).join(format!("{n}.txt"))))
            .filter(|(_, p)| p.exists())
            .collect();
        if !files.is_empty() {
            return files;
        }
    }
    let path = scratch_dir().join("generated.bin");
    let mut data = Vec::with_capacity(8 << 20);
    let mut x: u32 = 12345;
    while data.len() < 8 << 20 {
        x = x.wrapping_mul(1103515245).wrapping_add(12345);
        data.push((x >> 16) as u8);
        if x.is_multiple_of(61) {
            data.push(b'\n');
        }
    }
    // Tests running in parallel each write the same content; a rename
    // replaces the file in one step, so a reader never sees it truncated.
    let tmp = scratch_dir().join(format!("generated.{:?}.tmp", std::thread::current().id()));
    std::fs::write(&tmp, &data).unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    vec![("generated".into(), path)]
}

/// Runs `script` with the file path as $0 and returns (hash, length, MB/s,
/// exit code) of everything received.
fn run_bulk(script: &str, path: &PathBuf) -> (u64, usize, f64, Option<i32>) {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(script).arg(path);
    let pty = Pty::spawn(&cmd, WindowSize::new(80, 24), Options::default()).unwrap();
    let sink = Arc::new(TermLock::new(HashSink {
        hash: FNV_START,
        len: 0,
    }));
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    pty.attach(sink.clone(), move |ev| {
        let _ = tx.send(ev);
    })
    .unwrap();
    let status = loop {
        match rx.recv_timeout(SECS(60)).expect("no exit event") {
            Event::Exit(s) => break s,
            Event::Wakeup => {}
        }
    };
    let took = start.elapsed().as_secs_f64();
    assert!(pty.close(SECS(2)));
    let s = sink.lock();
    (
        s.hash,
        s.len,
        s.len as f64 / took / 1e6,
        status.and_then(|s| s.code()),
    )
}

/// Output processing off (`stty -opost`): the bytes must arrive exactly.
#[test]
fn bulk_output_arrives_complete_and_in_order() {
    for (name, path) in bulk_inputs() {
        let data = std::fs::read(&path).unwrap();
        let mut want = FNV_START;
        hash(&mut want, &data);
        let (got, len, mbs, code) = run_bulk("stty -opost; exec /bin/cat \"$0\"", &path);
        assert_eq!(code, Some(0), "{name}");
        assert_eq!(len, data.len(), "{name}: length differs");
        assert!(got == want, "{name}: content differs");
        eprintln!("{name}: {len} bytes intact, {mbs:.0} MB/s");
    }
}

/// Default settings: LF becomes CR LF. The kernel doubles the CR when its
/// output queue fills right between the two, so compare without CRs.
#[test]
fn bulk_output_through_a_cooked_tty() {
    let (name, path) = bulk_inputs().remove(0);
    struct NoCr(u64, usize);
    impl Sink for NoCr {
        fn advance(&mut self, bytes: &[u8]) {
            for &b in bytes {
                if b != b'\r' {
                    hash(&mut self.0, &[b]);
                    self.1 += 1;
                }
            }
        }
    }
    let data: Vec<u8> = std::fs::read(&path)
        .unwrap()
        .into_iter()
        .filter(|&b| b != b'\r')
        .collect();
    let mut want = FNV_START;
    hash(&mut want, &data);
    let mut cmd = Command::new("/bin/cat");
    cmd.arg(&path);
    let pty = Pty::spawn(&cmd, WindowSize::new(80, 24), Options::default()).unwrap();
    let sink = Arc::new(TermLock::new(NoCr(FNV_START, 0)));
    let (tx, rx) = mpsc::channel();
    pty.attach(sink.clone(), move |ev| {
        let _ = tx.send(ev);
    })
    .unwrap();
    while !matches!(rx.recv_timeout(SECS(60)).expect("no exit"), Event::Exit(_)) {}
    let s = sink.lock();
    assert_eq!(s.1, data.len(), "{name}");
    assert!(s.0 == want, "{name}: content differs");
}

#[test]
fn typed_input_is_echoed_and_answered() {
    let mut s = start(&Command::new("/bin/cat"));
    s.pty().write(b"ping\n".as_slice()).unwrap();
    // Echoed by the tty, then written back by cat.
    assert!(s.wait_for("ping\r\nping\r\n", SECS(5)), "{:?}", s.text());
    assert!(s.close(SECS(2)));
}

/// A paste far larger than the kernel's buffers, into a child that echoes
/// everything back: we must keep reading while the paste is written, or both
/// sides block (the classic paste deadlock).
#[test]
fn multi_megabyte_paste_comes_back_intact() {
    let mut s = start(&sh("stty raw -echo; echo READY; exec /bin/cat"));
    assert!(s.wait_for("READY", SECS(5)));
    s.term.lock().data.clear();
    let mut paste = Vec::new();
    let mut i = 0u32;
    while paste.len() < 6 << 20 {
        writeln!(
            paste,
            "{i:07} the quick brown fox jumps over the lazy dog \u{1F680}"
        )
        .unwrap();
        i += 1;
    }
    let len = paste.len();
    let mut want = FNV_START;
    hash(&mut want, &paste);
    // Several writes, as a UI would queue them; they must stay in order.
    for part in paste.chunks(1 << 20) {
        s.pty().write(part.to_vec()).unwrap();
    }
    let deadline = Instant::now() + SECS(30);
    while s.term.lock().data.len() < len && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let data = s.term.lock().data.clone();
    assert_eq!(data.len(), len, "paste came back incomplete");
    let mut got = FNV_START;
    hash(&mut got, &data);
    assert!(got == want, "paste came back altered");
    assert!(s.close(SECS(2)));
}

/// Cooked mode, line by line, like a user pasting into a prompt. Every line
/// comes back from `cat`, in order. (With echo on as well, macOS drops echo
/// characters when the tty's 1 KiB output queue is full at that instant:
/// the kernel echoes from the input path and does not wait for room. Only
/// the final line is checked in that case.)
#[test]
fn cooked_paste_comes_back_line_by_line() {
    let mut s = start(&sh("stty -echo; echo READY; exec /bin/cat"));
    assert!(s.wait_for("READY", SECS(5)));
    s.term.lock().data.clear();
    let line = "0123456789".repeat(7);
    let mut paste = String::new();
    let mut want = String::new();
    for i in 0..20000 {
        paste.push_str(&format!("{i:05} {line}\n"));
        want.push_str(&format!("{i:05} {line}\r\n"));
    }
    s.pty().write(paste.into_bytes()).unwrap();
    let deadline = Instant::now() + SECS(20);
    while s.term.lock().data.len() < want.len() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = s.text();
    // The kernel may double a CR when its queue fills between CR and LF.
    assert_eq!(text.replace("\r\r\n", "\r\n"), want);
    assert!(s.close(SECS(2)));

    let mut s = start(&Command::new("/bin/cat"));
    let mut paste = String::new();
    for i in 0..5000 {
        paste.push_str(&format!("{i:05} {line}\n"));
    }
    s.pty().write(paste.into_bytes()).unwrap();
    assert!(s.wait_for(&format!("04999 {line}\r\n"), SECS(20)));
    assert!(s.close(SECS(2)));
}

#[test]
fn resize_reaches_the_child() {
    let mut s = start(&sh("echo READY; read x; stty size; exec sleep 30"));
    assert!(s.wait_for("READY", SECS(5)));
    s.pty().resize(WindowSize::with_cells(100, 30, 9, 18));
    s.pty().write(b"\n".as_slice()).unwrap();
    assert!(s.wait_for("30 100", SECS(5)), "{:?}", s.text());
    assert!(s.close(SECS(2)));
}

/// SIGWINCH reaches the foreground process group without any input, and of
/// a burst of resizes the last one wins.
#[test]
fn sigwinch_reaches_the_foreground_job() {
    let mut s = start(&sh(
        "trap 'stty size' WINCH; echo READY; while :; do sleep 0.02; done",
    ));
    assert!(s.wait_for("READY", SECS(5)));
    for cols in 81..120 {
        s.pty().resize(WindowSize::new(cols, 25));
    }
    s.pty().resize(WindowSize::new(132, 43));
    assert!(s.wait_for("43 132", SECS(5)), "{:?}", s.text());
    assert!(s.close(SECS(2)));
}

/// What a sink saw, in order: output and size changes.
#[derive(Default)]
struct Log {
    data: Vec<u8>,
    /// Each resize with the number of output bytes received before it.
    resizes: Vec<(usize, WindowSize)>,
}

impl Sink for Log {
    fn advance(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
    }

    fn resize(&mut self, size: WindowSize) {
        self.resizes.push((self.data.len(), size));
    }
}

fn wait_log(term: &TermLock<Log>, needle: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if String::from_utf8_lossy(&term.lock().data).contains(needle) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// The sink hears about a resize between the output written for the old
/// size and the output written for the new one.
#[test]
fn resize_reaches_the_sink_in_stream_order() {
    let pty = Pty::spawn(
        &sh("printf 'before\\n'; read x; stty size; exec sleep 30"),
        WindowSize::with_cells(80, 24, 8, 16),
        Options::default(),
    )
    .unwrap();
    let term = Arc::new(TermLock::new(Log::default()));
    pty.attach(term.clone(), |_| {}).unwrap();
    assert!(wait_log(&term, "before", SECS(5)));
    let size = WindowSize::with_cells(100, 30, 9, 18);
    pty.resize(size);
    pty.write(b"\n".as_slice()).unwrap();
    assert!(wait_log(&term, "30 100", SECS(5)));
    let log = term.lock();
    let text = String::from_utf8_lossy(&log.data).into_owned();
    let before = text.find("before").unwrap() + "before".len();
    let after = text.find("30 100").unwrap();
    assert_eq!(log.resizes.len(), 1, "{:?}", log.resizes);
    let (at, got) = log.resizes[0];
    assert_eq!(got, size);
    assert!(
        before <= at && at <= after,
        "resize at {at}, output {text:?}"
    );
}

/// Output read before a resize but not yet fed (the sink was busy, or not
/// attached yet) still reaches the sink before the resize does.
#[test]
fn buffered_output_comes_before_the_resize() {
    let pty = Pty::spawn(
        &sh("printf 'old size\\n'; read x; printf 'new size\\n'; exec sleep 30"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap();
    let deadline = Instant::now() + SECS(5);
    while pty.buffered() < "old size\r\n".len() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(pty.buffered(), "old size\r\n".len());
    pty.resize(WindowSize::new(40, 10));
    // Give the I/O thread time to apply it while nothing is attached.
    std::thread::sleep(Duration::from_millis(50));
    let term = Arc::new(TermLock::new(Log::default()));
    pty.attach(term.clone(), |_| {}).unwrap();
    pty.write(b"\n".as_slice()).unwrap();
    assert!(wait_log(&term, "new size", SECS(5)));
    let log = term.lock();
    assert_eq!(
        log.resizes,
        vec![("old size\r\n".len(), WindowSize::new(40, 10))]
    );
}

/// A burst of resizes ends with the sink at the size the child sees, and
/// a resize to the size the PTY already has is not reported.
#[test]
fn quick_resizes_leave_sink_and_child_the_same_size() {
    let pty = Pty::spawn(
        &sh("echo READY; read x; stty size; exec sleep 30"),
        WindowSize::new(210, 49),
        Options::default(),
    )
    .unwrap();
    let term = Arc::new(TermLock::new(Log::default()));
    pty.attach(term.clone(), |_| {}).unwrap();
    assert!(wait_log(&term, "READY", SECS(5)));
    for (cols, rows) in [
        (200, 47),
        (190, 44),
        (181, 42),
        (190, 44),
        (200, 47),
        (96, 22),
    ] {
        pty.resize(WindowSize::new(cols, rows));
    }
    pty.write(b"\n".as_slice()).unwrap();
    assert!(wait_log(&term, "22 96", SECS(5)));
    assert_eq!(
        term.lock().resizes.last().map(|r| r.1),
        Some(WindowSize::new(96, 22))
    );
    let seen = term.lock().resizes.len();
    pty.resize(WindowSize::new(96, 22));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(term.lock().resizes.len(), seen);
}

#[test]
fn exit_status_comes_after_the_last_output() {
    let s = start(&sh("printf 'hello world'; exit 3"));
    let (status, data) = s.wait_exit(SECS(5)).expect("no exit event");
    assert_eq!(status.and_then(|s| s.code()), Some(3));
    assert_eq!(data, b"hello world");
}

/// A lot of output right before exit: all of it must be in the sink when
/// the exit is reported.
#[test]
fn exit_waits_for_a_large_final_burst() {
    for _ in 0..iterations() {
        let s = start(&sh("head -c 3000000 /dev/zero | tr '\\0' a; exit 7"));
        let (status, data) = s.wait_exit(SECS(20)).expect("no exit event");
        assert_eq!(status.and_then(|s| s.code()), Some(7));
        assert_eq!(data.len(), 3_000_000);
    }
}

/// A consumer slower than the exit drain's idle timeout: while the buffer
/// is full the I/O thread cannot read, which is not the end of the output.
#[test]
fn exit_waits_for_a_slow_consumer() {
    struct Slow(usize);
    impl Sink for Slow {
        fn advance(&mut self, bytes: &[u8]) {
            // Longer than `exit_drain_idle`.
            std::thread::sleep(Duration::from_millis(80));
            self.0 += bytes.len();
        }
    }
    let opts = Options {
        buffer: 4096,
        chunk: 1024,
        ..Options::default()
    };
    let pty = Pty::spawn(
        &sh("head -c 20000 /dev/zero | tr '\\0' a; exit 5"),
        WindowSize::new(80, 24),
        opts,
    )
    .unwrap();
    let sink = Arc::new(TermLock::new(Slow(0)));
    let (tx, rx) = mpsc::channel();
    pty.attach(sink.clone(), move |ev| {
        let _ = tx.send(ev);
    })
    .unwrap();
    loop {
        match rx.recv_timeout(SECS(30)).expect("no exit") {
            Event::Exit(status) => {
                assert_eq!(status.and_then(|s| s.code()), Some(5));
                break;
            }
            Event::Wakeup => {}
        }
    }
    assert_eq!(sink.lock().0, 20000);
}

/// Exit is reported even when a background process keeps the PTY open.
#[test]
fn exit_with_a_background_process_holding_the_pty() {
    let mut s = start(&sh("(trap '' HUP; exec sleep 5) & printf done; exit 4"));
    let start = Instant::now();
    let (status, data) = s.wait_exit(SECS(5)).expect("no exit event");
    // At most `exit_drain_max` (1 s) after the exit, plus slack for a
    // loaded machine.
    assert!(start.elapsed() < SECS(3), "took {:?}", start.elapsed());
    assert_eq!(status.and_then(|s| s.code()), Some(4));
    assert_eq!(data, b"done");
    assert!(s.close(SECS(2)));
}

/// An executable file without a `#!` line runs under /bin/sh, as execvp
/// and shells run it, with its arguments.
#[test]
fn script_without_interpreter_line_runs_under_sh() {
    use std::os::unix::fs::PermissionsExt;
    let path = scratch_dir().join("no-shebang");
    std::fs::write(&path, "printf 'ran:%s:%s' \"$0\" \"$1\"\nexit 3\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut cmd = Command::new(&path);
    cmd.arg("one");
    let s = start(&cmd);
    let (status, data) = s.wait_exit(SECS(5)).expect("no exit event");
    assert_eq!(status.and_then(|s| s.code()), Some(3));
    let text = String::from_utf8_lossy(&data);
    assert_eq!(text, format!("ran:{}:one", path.display()));
}

#[test]
fn signal_death_is_reported() {
    let s = start(&sh("kill -TERM $$"));
    let (status, _) = s.wait_exit(SECS(5)).expect("no exit event");
    assert_eq!(status.and_then(|s| s.signal()), Some(libc::SIGTERM));
}

#[test]
fn shutdown_while_child_is_silent() {
    for _ in 0..iterations() {
        let mut s = start(&sh("exec sleep 30"));
        let pid = s.pty().pid();
        std::thread::sleep(Duration::from_millis(20));
        let t = Instant::now();
        assert!(s.close(SECS(2)), "threads did not stop");
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "took {:?}",
            t.elapsed()
        );
        assert!(wait_gone(pid, SECS(3)), "child {pid} survived");
    }
}

#[test]
fn shutdown_during_a_flood() {
    for _ in 0..iterations() {
        let mut s = start(&Command::new("/usr/bin/yes"));
        let pid = s.pty().pid();
        std::thread::sleep(Duration::from_millis(50));
        let t = Instant::now();
        assert!(s.close(SECS(2)), "threads did not stop");
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "took {:?}",
            t.elapsed()
        );
        assert!(wait_gone(pid, SECS(3)), "child {pid} survived");
    }
}

/// Dropping (not `close`) must not wait for anything, even mid-flood.
#[test]
fn drop_returns_at_once() {
    for _ in 0..iterations() {
        let s = start(&Command::new("/usr/bin/yes"));
        let pid = s.pty().pid();
        std::thread::sleep(Duration::from_millis(20));
        let t = Instant::now();
        drop(s);
        assert!(
            t.elapsed() < Duration::from_millis(50),
            "drop took {:?}",
            t.elapsed()
        );
        assert!(wait_gone(pid, SECS(3)), "child {pid} survived");
    }
}

/// Once the PTY is closed, a background process still holding the slave
/// must see the hangup (reads fail), which only happens when every
/// descriptor on the master is closed.
#[test]
fn background_holder_sees_the_hangup() {
    let dir = scratch_dir();
    for i in 0..iterations() {
        let marker = dir.join(format!("hangup-{i}"));
        let _ = std::fs::remove_file(&marker);
        let script = format!(
            "(trap '' HUP; echo READY; while read -r line; do :; done; touch '{}') </dev/tty & exec sleep 30",
            marker.display()
        );
        let mut s = start(&sh(&script));
        assert!(s.wait_for("READY", SECS(5)));
        let t = Instant::now();
        assert!(s.close(SECS(2)), "threads did not stop");
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "took {:?}",
            t.elapsed()
        );
        let deadline = Instant::now() + SECS(3);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(marker.exists(), "background reader never saw the hangup");
    }
}

/// A child that ignores SIGHUP: closing is still immediate, and the child is
/// killed after the grace period and reaped.
#[test]
fn child_ignoring_sighup_is_killed_after_grace() {
    let opts = Options {
        kill_grace: Some(Duration::from_millis(200)),
        ..Options::default()
    };
    for _ in 0..iterations() {
        let mut s = start_with(&sh("trap '' HUP; echo READY; exec sleep 30"), opts.clone());
        assert!(s.wait_for("READY", SECS(5)));
        let pid = s.pty().pid();
        let t = Instant::now();
        assert!(s.close(SECS(2)), "threads did not stop");
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "took {:?}",
            t.elapsed()
        );
        assert!(!gone(pid), "should still be alive within the grace period");
        assert!(wait_gone(pid, SECS(3)), "child {pid} survived SIGKILL");
    }
}

/// A child blocked writing into a full PTY while we stop reading (no sink
/// attached, buffer full) still goes away on close.
#[test]
fn shutdown_with_full_buffers_and_no_sink() {
    for _ in 0..iterations() {
        let opts = Options {
            buffer: 4096,
            ..Options::default()
        };
        let pty = Pty::spawn(&Command::new("/usr/bin/yes"), WindowSize::new(80, 24), opts).unwrap();
        let pid = pty.pid();
        std::thread::sleep(Duration::from_millis(30));
        assert!(pty.buffered() <= 4096);
        let t = Instant::now();
        assert!(pty.close(SECS(2)));
        assert!(t.elapsed() < Duration::from_millis(500));
        assert!(wait_gone(pid, SECS(3)), "child {pid} survived");
    }
}

/// Input queued while the child never reads must not block anything,
/// including shutdown.
#[test]
fn shutdown_with_input_the_child_never_reads() {
    let mut s = start(&sh("stty raw; echo READY; exec sleep 30"));
    assert!(s.wait_for("READY", SECS(5)));
    for _ in 0..8 {
        s.pty().write(vec![b'x'; 1 << 20]).unwrap();
    }
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        s.pty().writer().pending() > 0,
        "the kernel cannot have taken 8 MiB"
    );
    let t = Instant::now();
    let w = Instant::now();
    s.pty().write(b"more".as_slice()).unwrap();
    // A queue push; the bound only allows for preemption on a busy machine.
    assert!(
        w.elapsed() < Duration::from_millis(50),
        "write took {:?}",
        w.elapsed()
    );
    s.pty().resize(WindowSize::new(90, 30));
    assert!(s.close(SECS(2)));
    assert!(t.elapsed() < Duration::from_millis(500));
}

#[test]
fn write_limit_is_enforced() {
    let opts = Options {
        write_limit: 1 << 20,
        ..Options::default()
    };
    let mut s = start_with(&sh("stty raw; echo READY; exec sleep 30"), opts);
    assert!(s.wait_for("READY", SECS(5)));
    let mut full = false;
    for _ in 0..64 {
        if s.pty().write(vec![b'y'; 64 << 10]) == Err(nyx_pty::WriteError::Full) {
            full = true;
            break;
        }
    }
    assert!(full);
    assert!(s.close(SECS(2)));
}

/// The shell starts before any terminal exists; its output waits in the
/// buffer, and resizes before attaching apply.
#[test]
fn early_start_then_attach() {
    let pty = Pty::spawn(
        &sh("printf 'early bird\\n'; read x; stty size; exec sleep 30"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap();
    // Under load the shell may take a while to print.
    let deadline = Instant::now() + SECS(5);
    while pty.buffered() < "early bird\r\n".len() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(pty.buffered() > 0, "output was not buffered before attach");
    pty.resize(WindowSize::with_cells(120, 40, 8, 16));
    let term = Arc::new(TermLock::new(Buf::default()));
    let (tx, events) = mpsc::channel();
    pty.attach(term.clone(), move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    assert!(
        pty.attach(term.clone(), |_| {}).is_err(),
        "second attach must fail"
    );
    pty.write(b"\n".as_slice()).unwrap();
    let s = Session {
        pty: Some(pty),
        term,
        events,
    };
    assert!(s.wait_for("40 120", SECS(5)), "{:?}", s.text());
    assert!(s.text().starts_with("early bird\r\n"));
}

/// The child is a session leader with the PTY as controlling terminal, in
/// the requested directory, with the expected environment.
#[test]
fn session_directory_and_environment() {
    let dir = std::fs::canonicalize(scratch_dir()).unwrap();
    // zsh: unlike bash, it never opens the tty by name, so it only has a
    // controlling terminal if the spawn gave it one.
    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-f", "-c", "tty; echo \"pid=$$ sid=$(ps -o sess= -p $$ | tr -d ' ') tpgid=$(ps -o tpgid= -p $$ | tr -d ' ')\"; pwd; echo \"[$TERM][$COLORTERM][$TERM_PROGRAM][$TERM_PROGRAM_VERSION][$NYX_X]\"; ps -o tty= -p $$; exec sleep 30"]);
    cmd.cwd(&dir)
        .env("NYX_X", "y z")
        .term_program(Some(("Nyx", Some("9.9"))));
    let mut s = start(&cmd);
    assert!(s.wait_for("\r\nttys", SECS(5)), "{:?}", s.text());
    let text = s.text();
    let pid = s.pty().pid();
    assert!(text.starts_with("/dev/ttys"), "{text:?}");
    assert!(text.contains(&format!("pid={pid} ")), "{text:?}");
    assert!(
        text.contains(&format!("tpgid={pid}")),
        "not the foreground group: {text:?}"
    );
    assert!(
        text.contains("\r\nttys"),
        "no controlling terminal: {text:?}"
    );
    assert!(text.contains(&format!("{}\r\n", dir.display())), "{text:?}");
    assert!(
        text.contains("[xterm-256color][truecolor][Nyx][9.9][y z]"),
        "{text:?}"
    );
    assert_eq!(s.pty().foreground_pgrp(), Some(pid));
    assert_eq!(s.pty().shell_cwd().as_deref(), Some(dir.as_path()));
    let deadline = Instant::now() + SECS(3);
    while s.pty().foreground_name().as_deref() != Some("sleep") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.pty().foreground_name().as_deref(), Some("sleep"));
    assert!(s.close(SECS(2)));
}

/// A working directory the child cannot enter is not checked by the parent;
/// the child starts in the home directory instead.
#[test]
fn missing_directory_starts_in_home() {
    let home = std::fs::canonicalize(std::env::var("HOME").unwrap()).unwrap();
    let mut cmd = sh("pwd -P; exec sleep 30");
    cmd.cwd("/nonexistent/nyx-test-dir");
    let mut s = start(&cmd);
    let want = format!("{}\r\n", home.display());
    assert!(s.wait_for(&want, SECS(5)), "{:?}", s.text());
    assert!(s.close(SECS(2)));
}

/// A shell without job control (zsh with NO_MONITOR, as elvish or `sh -c`
/// loops) runs its commands in its own process group: a command running
/// there is in front, so the shell is not at its prompt, and the command
/// is one of the foreground group's members.
#[test]
fn a_shell_without_job_control_running_a_command_is_not_at_its_prompt() {
    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-f", "-i", "+m"]).cwd("/").env("PS1", "PROMPT> ");
    let mut s = start(&cmd);
    assert!(s.wait_for("PROMPT> ", SECS(5)), "{:?}", s.text());
    assert!(s.pty().shell_in_foreground());
    s.pty().write(b"sleep 30\r".to_vec()).unwrap();
    let sleeping = |s: &Session| {
        s.pty()
            .foreground_members()
            .iter()
            .any(|(_, exe)| exe.as_deref() == Some(std::path::Path::new("/bin/sleep")))
    };
    let deadline = Instant::now() + SECS(3);
    while !sleeping(&s) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(sleeping(&s), "{:?} {:?}", s.pty().foreground_members(), s.text());
    // Still the shell's own group.
    assert_eq!(s.pty().foreground_pgrp(), Some(s.pty().shell_pid()));
    assert!(!s.pty().shell_in_foreground(), "a running `sleep` reads as the shell at its prompt");
    let pid = s.pty().pid();
    assert!(s.close(SECS(2)));
    assert!(wait_gone(pid, SECS(3)));
}

/// A program run by a parent that does not `exec` it (git running
/// `$GIT_EDITOR`, sudo, a wrapper script, `( ... )`) is a member of the
/// foreground group next to the parent, which leads it: the members name
/// the program, not only the leader.
#[test]
fn foreground_members_include_a_program_run_without_exec() {
    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-f", "-i"]).cwd("/").env("PS1", "PROMPT> ");
    let mut s = start(&cmd);
    assert!(s.wait_for("PROMPT> ", SECS(5)), "{:?}", s.text());
    s.pty().write(b"/bin/sh -c '/bin/sleep 30; :'\r".to_vec()).unwrap();
    let exes = |s: &Session| -> Vec<String> {
        s.pty()
            .foreground_members()
            .into_iter()
            .filter_map(|(_, exe)| Some(exe?.to_str()?.to_string()))
            .collect()
    };
    let deadline = Instant::now() + SECS(3);
    while !exes(&s).iter().any(|e| e == "/bin/sleep") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let found = exes(&s);
    assert!(found.iter().any(|e| e == "/bin/sleep"), "{found:?}");
    // /bin/sh runs bash on macOS: the leader is /bin/sh or /bin/bash.
    assert!(found.iter().any(|e| e == "/bin/sh" || e == "/bin/bash"), "{found:?}");
    assert!(!s.pty().shell_in_foreground());
    let pid = s.pty().pid();
    assert!(s.close(SECS(2)));
    assert!(wait_gone(pid, SECS(3)));
}

/// The foreground job's name and directory, as the UI shows them, with an
/// interactive shell (job control on) running a command.
#[test]
fn foreground_process_info() {
    let dir = std::fs::canonicalize(scratch_dir()).unwrap();
    let mut cmd = Command::new("/bin/zsh");
    cmd.args(["-f", "-i"]).cwd("/").env("PS1", "PROMPT> ");
    let mut s = start(&cmd);
    assert!(s.wait_for("PROMPT> ", SECS(5)), "{:?}", s.text());
    assert_eq!(s.pty().foreground_name().as_deref(), Some("zsh"));
    assert!(s.pty().shell_in_foreground());
    assert_eq!(s.pty().foreground_exe().as_deref(), Some(std::path::Path::new("/bin/zsh")));
    s.pty()
        .write(format!("cd '{}' && sleep 30\r", dir.display()).into_bytes())
        .unwrap();
    let deadline = Instant::now() + SECS(3);
    while s.pty().foreground_name().as_deref() != Some("sleep") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        s.pty().foreground_name().as_deref(),
        Some("sleep"),
        "{:?} fg {:?}",
        s.text(),
        s.pty().foreground_pgrp()
    );
    assert_ne!(
        s.pty().foreground_pgrp(),
        Some(s.pty().pid()),
        "sleep should be its own job"
    );
    assert_eq!(s.pty().foreground_cwd().as_deref(), Some(dir.as_path()));
    assert_eq!(s.pty().shell_cwd().as_deref(), Some(dir.as_path()));
    assert!(!s.pty().shell_in_foreground());
    assert_eq!(s.pty().foreground_exe().as_deref(), Some(std::path::Path::new("/bin/sleep")));
    let pid = s.pty().pid();
    assert!(s.close(SECS(2)));
    assert!(wait_gone(pid, SECS(3)));
}

#[test]
fn direct_login_shell_gets_dash_argv0() {
    let mut cmd = Command::new("/bin/sh");
    cmd.login(Login::Direct).args(["-c", "echo \"argv0=$0\""]);
    let s = start(&cmd);
    let (_, data) = s.wait_exit(SECS(5)).unwrap();
    assert_eq!(String::from_utf8_lossy(&data), "argv0=-sh\r\n");
}

/// Signal dispositions and the mask are reset in the child: Rust ignores
/// SIGPIPE in this process, and this thread blocks SIGUSR1.
#[test]
fn child_signals_are_reset() {
    // SAFETY: changes only this thread's signal mask.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    let s = start(&sh("kill -PIPE $$; echo survived"));
    let (status, data) = s.wait_exit(SECS(5)).unwrap();
    assert_eq!(
        status.and_then(|s| s.signal()),
        Some(libc::SIGPIPE),
        "{data:?}"
    );
    let s = start(&sh("kill -USR1 $$; echo survived"));
    let (status, _) = s.wait_exit(SECS(5)).unwrap();
    assert_eq!(status.and_then(|s| s.signal()), Some(libc::SIGUSR1));
}

/// Descriptors the host app leaves open without FD_CLOEXEC do not reach
/// the child.
#[test]
fn child_inherits_only_its_terminal() {
    let file = std::fs::File::open("/dev/null").unwrap();
    let fd = std::os::fd::AsRawFd::as_raw_fd(&file);
    // SAFETY: clears FD_CLOEXEC on a descriptor this test owns.
    unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
    let script = "for n in 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30; do \
                  if [ -e /dev/fd/$n ]; then printf 'open:%s ' $n; fi; done; echo end";
    let s = start(&sh(script));
    let (_, data) = s.wait_exit(SECS(5)).unwrap();
    let text = String::from_utf8_lossy(&data);
    assert_eq!(text, "end\r\n", "fd {fd} or others leaked: {text:?}");
    drop(file);
}

#[test]
fn unlocked_sink_gets_everything() {
    let got = Arc::new(Mutex::new(Vec::new()));
    let g = got.clone();
    let pty = Pty::spawn(
        &sh("printf abc; printf def"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    pty.attach_unlocked(
        move |b: &[u8]| g.lock().unwrap().extend_from_slice(b),
        move |e| {
            let _ = tx.send(e);
        },
    )
    .unwrap();
    loop {
        if let Event::Exit(_) = rx.recv_timeout(SECS(5)).unwrap() {
            break;
        }
    }
    assert_eq!(&*got.lock().unwrap(), b"abcdef");
}

/// Wakeups are coalesced: a flood produces at most one per interval, and
/// the last output is always followed by one. Times are taken where the
/// events are sent, so delays in this test thread do not count.
#[test]
fn wakeups_are_rate_limited() {
    let cmd = sh("head -c 20000000 /dev/zero; sleep 0.2; printf tail; exec sleep 30");
    let pty = Pty::spawn(&cmd, WindowSize::new(80, 24), Options::default()).unwrap();
    let term = Arc::new(TermLock::new(Buf::default()));
    let times = Arc::new(Mutex::new(Vec::new()));
    let t2 = times.clone();
    let start = Instant::now();
    pty.attach(term.clone(), move |e| {
        if e == Event::Wakeup {
            t2.lock().unwrap().push(Instant::now());
        }
    })
    .unwrap();
    let deadline = Instant::now() + SECS(20);
    while !String::from_utf8_lossy(&term.lock().data).ends_with("tail") && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(String::from_utf8_lossy(&term.lock().data).ends_with("tail"));
    // The wakeup for "tail" comes after it was fed.
    std::thread::sleep(Duration::from_millis(50));
    let times = times.lock().unwrap().clone();
    let elapsed = start.elapsed().as_secs_f64();
    let min_gap = times
        .windows(2)
        .map(|w| w[1] - w[0])
        .min()
        .unwrap_or(SECS(1));
    // The consumer spaces its decisions 4 ms apart; the time taken here, in
    // the callback, can be late for one of a pair when that thread is
    // preempted, so allow some slack per gap and check the overall rate.
    assert!(
        min_gap >= Duration::from_millis(2),
        "wakeups {min_gap:?} apart"
    );
    assert!(
        (times.len() as f64) <= elapsed * 250.0 + 1.0,
        "{} wakeups in {elapsed:.2}s",
        times.len()
    );
    assert!(!times.is_empty());
    assert!(pty.close(SECS(2)));
}

/// Startup through `/usr/bin/login`. Ignored by default: it runs a setuid
/// program and adds an entry to the system's login records each time.
#[test]
#[ignore]
fn login_wrapper_starts_a_login_shell() {
    let mut cmd = Command::new("/bin/sh");
    cmd.login(Login::Wrapper)
        .args(["-c", "echo \"argv0=$0 user=$USER\"; exec sleep 30"]);
    let mut s = start(&cmd);
    assert!(s.wait_for("argv0=-sh", SECS(5)), "{:?}", s.text());
    let shell = s.pty().shell_pid();
    assert_ne!(shell, s.pty().pid(), "the shell runs under login");
    assert!(s.close(SECS(2)));
}

#[test]
fn spawn_failure_is_reported() {
    let err = Pty::spawn(
        &Command::new("/nonexistent/program"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    let err = Pty::spawn(
        &Command::new("no-such-program-anywhere"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    // Not executable.
    let err = Pty::spawn(
        &Command::new("/etc/hosts"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
}

/// Dropping the PTY while holding the sink lock (as a UI closing a pane
/// from inside a locked section might) must not deadlock.
#[test]
fn drop_while_holding_the_sink_lock() {
    for _ in 0..iterations() {
        let s = start(&Command::new("/usr/bin/yes"));
        let pid = s.pty().pid();
        std::thread::sleep(Duration::from_millis(10));
        let Session { pty, term, events } = s;
        let guard = term.lock();
        let t = Instant::now();
        drop(pty);
        assert!(t.elapsed() < Duration::from_millis(50));
        drop(guard);
        drop(events);
        assert!(wait_gone(pid, SECS(3)));
    }
}

/// Programs found on PATH, as a configured shell line would name them.
#[test]
fn program_is_looked_up_on_path() {
    let s = start(&Command::from_line("echo found on path").unwrap());
    let (status, data) = s.wait_exit(SECS(5)).unwrap();
    assert_eq!(status.and_then(|s| s.code()), Some(0));
    assert_eq!(data, b"found on path\r\n");
}

/// After the child has been reaped its pid may belong to another process:
/// nothing is looked up by it anymore, and closing signals no one.
#[test]
fn no_lookups_after_the_child_is_reaped() {
    let mut s = start(&sh("cd /tmp; read x"));
    let deadline = Instant::now() + SECS(5);
    while s.pty().shell_cwd().is_none() {
        assert!(Instant::now() < deadline, "no working directory");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(s.pty().foreground_pgrp().is_some());
    assert_eq!(s.pty().foreground_name().as_deref(), Some("sh"));
    assert_eq!(s.pty().live_shell_pid(), Some(s.pty().shell_pid()));
    s.pty().write(b"\n".as_slice()).unwrap();
    assert!(s.wait_exit(SECS(5)).is_some());
    assert_eq!(s.pty().live_shell_pid(), None);
    assert_eq!(s.pty().foreground_pgrp(), None);
    assert_eq!(s.pty().foreground_name(), None);
    assert_eq!(s.pty().shell_cwd(), None);
    assert_eq!(s.pty().foreground_cwd(), None);
    assert!(s.close(SECS(2)));
}

/// The foreground job is named after a live member of its group when the
/// leader is gone (`true | sleep 30` once `true` is done).
#[test]
fn foreground_name_outlives_the_group_leader() {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-i");
    let mut s = start(&cmd);
    s.pty().write(b"/usr/bin/true | /bin/sleep 30\n".as_slice()).unwrap();
    let shell = s.pty().shell_pid();
    let deadline = Instant::now() + SECS(10);
    loop {
        let fg = s.pty().foreground_pgrp().filter(|&g| g != shell);
        if fg.is_some_and(|g| nyx_pty::process_name(g as i32).is_none()) {
            break;
        }
        assert!(Instant::now() < deadline, "the pipeline's leader never went");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(s.pty().foreground_name().as_deref(), Some("sleep"));
    assert!(s.pty().foreground_cwd().is_some());
    assert!(s.close(SECS(2)));
}

/// A program started under the spawn lock by other code (as the git worker
/// does) never holds the exec-error pipe of a PTY being spawned, which
/// would hold `Pty::spawn` up until that program exits.
#[test]
fn spawn_is_not_held_up_by_programs_started_meanwhile() {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let others = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut children = Vec::new();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) && children.len() < 50 {
                let child = {
                    let _guard = nyx_pty::spawn_lock();
                    std::process::Command::new("/bin/sleep").arg("5").spawn()
                };
                children.extend(child.ok());
            }
            children
        })
    };
    for _ in 0..iterations() * 5 {
        let t = Instant::now();
        let pty = Pty::spawn(&Command::new("/usr/bin/true"), WindowSize::new(80, 24), Options::default())
            .unwrap();
        assert!(t.elapsed() < SECS(2), "spawn took {:?}", t.elapsed());
        drop(pty);
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for mut child in others.join().unwrap() {
        let _ = child.kill();
        let _ = child.wait();
    }
}
