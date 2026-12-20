//! End to end: an editor as its own process on a pseudo-terminal, its
//! output read and fed to nyx-vt's terminal model (which also answers the
//! terminal's queries, as NyX would), keys written to it.

use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::data;
use crate::stats::{Table, fmt_bytes, fmt_ms, summary};

pub const CHILD: &str = "NYX_EDIT_BENCH_CHILD";
pub const CHILD_WRAP: &str = "NYX_EDIT_BENCH_WRAP";
pub const COLS: u16 = 120;
pub const ROWS: u16 = 40;
/// Output quiet this long: the screen has settled.
pub const QUIET: Duration = Duration::from_millis(300);
const END: &[u8] = b"\x1b[?2026l";

/// Which editor and how it is run.
#[derive(Clone)]
pub enum Which {
    /// `nyx edit` as a library: this bench binary, run as a child.
    Nyx,
    /// A real `nyx` binary: `nyx edit FILE`, with HOME pointed at an empty
    /// directory so no config is read.
    NyxBin(PathBuf),
    Other { name: &'static str, argv: Vec<String> },
}

impl Which {
    pub fn name(&self) -> String {
        match self {
            Which::Nyx => "nyx edit".into(),
            Which::NyxBin(_) => "nyx edit (binary)".into(),
            Which::Other { name, .. } => name.to_string(),
        }
    }

    pub fn how(&self) -> String {
        match self {
            Which::Nyx => "bench binary as child: nyx_edit::run(Args{path})".into(),
            Which::NyxBin(p) => format!("{} edit FILE (HOME=empty dir)", p.display()),
            Which::Other { argv, .. } => argv.join(" ") + " FILE",
        }
    }
}

/// The editors on this machine to compare with, run without user config.
pub fn others(scratch: &Path) -> Vec<Which> {
    let have = |b: &str| {
        Command::new("/usr/bin/which").arg(b).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    let mut v = Vec::new();
    if have("nvim") {
        v.push(Which::Other { name: "nvim", argv: vec!["nvim".into(), "--clean".into(), "-n".into()] });
    }
    if have("vim") {
        v.push(Which::Other {
            name: "vim",
            argv: ["vim", "-u", "NONE", "-N", "-n", "-i", "NONE", "--cmd", "syntax on", "--cmd", "filetype on"]
                .map(String::from)
                .to_vec(),
        });
    }
    if have("hx") {
        let empty = scratch.join("hx-empty.toml");
        let _ = std::fs::write(&empty, "");
        v.push(Which::Other { name: "hx", argv: vec!["hx".into(), "-c".into(), empty.display().to_string()] });
    }
    if have("nano") {
        // macOS's /usr/bin/nano is UW Pico, which takes no options for rc files.
        v.push(Which::Other { name: "nano (UW Pico)", argv: vec!["nano".into()] });
    }
    for missing in ["micro", "emacs"] {
        if !have(missing) {
            println!("({missing}: not installed)");
        }
    }
    v
}

pub struct Session {
    pub child: Child,
    master: RawFd,
    slave: RawFd,
    term: nyx_vt::Terminal,
    pub bytes: usize,
    /// Synchronized-update ends seen (frames, for NyX).
    pub frames: usize,
    tail: Vec<u8>,
    pub last_byte: Option<Instant>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Only the process this session started.
        unsafe { libc::kill(self.child.id() as i32, libc::SIGKILL) };
        let _ = self.child.wait();
        unsafe {
            libc::close(self.master);
            libc::close(self.slave);
        }
    }
}

pub struct Started {
    pub session: Session,
    /// First frame end (NyX: end of the first synchronized update).
    pub first_frame: Option<Duration>,
    /// The file's first line visible on screen.
    pub text_shown: Option<Duration>,
    /// Last byte before the output went quiet.
    pub settled: Duration,
}

impl Session {
    pub fn spawn(which: &Which, file: &Path, scratch: &Path, wrap: Option<bool>) -> (Session, Instant) {
        let (mut master, mut slave) = (0, 0);
        let mut ws = libc::winsize { ws_row: ROWS, ws_col: COLS, ws_xpixel: 0, ws_ypixel: 0 };
        let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut ws) };
        assert_eq!(r, 0, "openpty");
        unsafe {
            libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        let io = |fd: RawFd| unsafe { Stdio::from_raw_fd(libc::dup(fd)) };
        let home = scratch.join("home");
        let xdg = |s: &str| {
            let d = scratch.join("xdg").join(s);
            let _ = std::fs::create_dir_all(&d);
            d
        };
        let _ = std::fs::create_dir_all(&home);
        let mut cmd = match which {
            Which::Nyx => {
                let mut c = Command::new(std::env::current_exe().unwrap());
                c.env(CHILD, file);
                if let Some(w) = wrap {
                    c.env(CHILD_WRAP, if w { "1" } else { "0" });
                }
                c
            }
            Which::NyxBin(bin) => {
                let mut c = Command::new(bin);
                c.arg("edit");
                if let Some(w) = wrap {
                    c.arg(if w { "--wrap" } else { "--no-wrap" });
                }
                c.arg(file).env("HOME", &home);
                c
            }
            Which::Other { argv, .. } => {
                let mut c = Command::new(&argv[0]);
                c.args(&argv[1..]).arg(file);
                c
            }
        };
        cmd.env("TERM", "xterm-256color")
            .env("COLORTERM", "truecolor")
            .env("TERM_PROGRAM", "nyx")
            .env("XDG_CONFIG_HOME", xdg("config"))
            .env("XDG_DATA_HOME", xdg("data"))
            .env("XDG_STATE_HOME", xdg("state"))
            .env("XDG_CACHE_HOME", xdg("cache"))
            .env_remove("EDITOR")
            .env_remove("VISUAL")
            .stdin(io(slave))
            .stdout(io(slave))
            .stderr(io(slave));
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                Ok(())
            });
        }
        let t0 = Instant::now();
        let child = cmd.spawn().expect("spawn editor");
        // Never block on the master: an editor that does not read (or has
        // exited) must not stall the harness.
        unsafe {
            let fl = libc::fcntl(master, libc::F_GETFL);
            libc::fcntl(master, libc::F_SETFL, fl | libc::O_NONBLOCK);
        }
        let term = nyx_vt::Terminal::new(COLS as usize, ROWS as usize, nyx_vt::Config::default());
        (Session { child, master, slave, term, bytes: 0, frames: 0, tail: Vec::new(), last_byte: None }, t0)
    }

    /// Starts `which` on `file` and waits for the screen to settle with the
    /// file's first line on it.
    pub fn start(which: &Which, file: &Path, scratch: &Path, wrap: Option<bool>) -> Started {
        let marker = first_words(file);
        let (mut s, t0) = Session::spawn(which, file, scratch, wrap);
        let mut first_frame = None;
        let mut text_shown = None;
        let deadline = t0 + Duration::from_secs(120);
        loop {
            let got = s.read_some(Duration::from_millis(20));
            if got > 0 {
                if first_frame.is_none() && s.frames > 0 {
                    first_frame = Some(s.last_byte.unwrap() - t0);
                }
                if text_shown.is_none() && s.screen().contains(&marker) {
                    text_shown = Some(s.last_byte.unwrap() - t0);
                }
            }
            let quiet = s.last_byte.is_some_and(|t| t.elapsed() >= QUIET);
            if text_shown.is_some() && quiet {
                break;
            }
            if let Ok(Some(status)) = s.child.try_wait() {
                eprintln!("{}: exited ({status}) before settling on {}; screen:\n{}", which.name(), file.display(), s.screen());
                break;
            }
            if Instant::now() > deadline {
                eprintln!("{}: never settled on {}; screen:\n{}", which.name(), file.display(), s.screen());
                break;
            }
        }
        let settled = s.last_byte.map_or(Duration::ZERO, |t| t - t0);
        Started { session: s, first_frame, text_shown, settled }
    }

    /// Reads what is there (waiting up to `wait` for the first byte), feeds
    /// the terminal model and answers its queries. Bytes read.
    pub fn read_some(&mut self, wait: Duration) -> usize {
        let mut buf = [0u8; 65536];
        let mut total = 0;
        let mut timeout = wait.as_millis() as i32;
        loop {
            let mut p = libc::pollfd { fd: self.master, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut p, 1, timeout) } <= 0 {
                break;
            }
            let n = unsafe { libc::read(self.master, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            let b = &buf[..n as usize];
            self.last_byte = Some(Instant::now());
            self.bytes += b.len();
            total += b.len();
            self.count_frames(b);
            self.term.advance(b);
            let replies = self.term.take_replies();
            if !replies.is_empty() {
                // Best effort: dropped when the editor is not reading.
                unsafe { libc::write(self.master, replies.as_ptr().cast(), replies.len()) };
            }
            timeout = 0;
        }
        total
    }

    fn count_frames(&mut self, b: &[u8]) {
        let mut hay = std::mem::take(&mut self.tail);
        hay.extend_from_slice(b);
        self.frames += hay.windows(END.len()).filter(|w| *w == END).count();
        let keep = hay.len().min(END.len() - 1);
        self.tail = hay[hay.len() - keep..].to_vec();
    }

    pub fn write(&self, bytes: &[u8]) {
        let mut at = 0;
        while at < bytes.len() {
            let n = unsafe { libc::write(self.master, bytes[at..].as_ptr().cast(), bytes.len() - at) };
            if n <= 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    let mut p = libc::pollfd { fd: self.master, events: libc::POLLOUT, revents: 0 };
                    unsafe { libc::poll(&mut p, 1, 10) };
                    continue;
                }
                panic!("write to pty: {e}");
            }
            at += n as usize;
        }
    }

    /// Writes `bytes` from another thread (a big paste fills the pty's
    /// buffer while the editor writes back).
    pub fn write_async(&self, bytes: Vec<u8>) -> std::thread::JoinHandle<()> {
        let fd = unsafe { libc::dup(self.master) };
        std::thread::spawn(move || {
            let mut at = 0;
            while at < bytes.len() {
                let n = unsafe { libc::write(fd, bytes[at..].as_ptr().cast(), (bytes.len() - at).min(1 << 16)) };
                if n <= 0 {
                    if std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock {
                        let mut p = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
                        unsafe { libc::poll(&mut p, 1, 10) };
                        continue;
                    }
                    break;
                }
                at += n as usize;
            }
            unsafe { libc::close(fd) };
        })
    }

    /// Writes `key` and waits for the frame it causes to end; the time from
    /// the write to the end of that frame and the bytes it took.
    pub fn key(&mut self, key: &[u8]) -> Option<(Duration, usize)> {
        let frames = self.frames;
        let bytes = self.bytes;
        let t0 = Instant::now();
        if key.len() > 4096 {
            let h = self.write_async(key.to_vec());
            let r = self.wait_frame(frames, t0, Duration::from_secs(120));
            let _ = h.join();
            return r.map(|d| (d, self.bytes - bytes));
        }
        self.write(key);
        // A key that changes nothing on screen draws no frame: give up after 3 s
        // (a slow key, like a burst at the end of a 5 MB line, can take longer).
        self.wait_frame(frames, t0, Duration::from_secs(if key.len() > 100 { 60 } else { 3 })).map(|d| (d, self.bytes - bytes))
    }

    fn wait_frame(&mut self, frames: usize, t0: Instant, limit: Duration) -> Option<Duration> {
        while self.frames == frames {
            if t0.elapsed() > limit {
                return None;
            }
            self.read_some(Duration::from_millis(50));
        }
        Some(self.last_byte.unwrap() - t0)
    }

    /// Reads until the output has been quiet for `quiet`.
    pub fn settle(&mut self, quiet: Duration) {
        let t = Instant::now();
        loop {
            self.read_some(Duration::from_millis(10));
            let last = self.last_byte.unwrap_or(t).max(t);
            if last.elapsed() >= quiet {
                break;
            }
        }
    }

    pub fn screen(&self) -> String {
        let mut s = String::new();
        for y in 0..self.term.lines() {
            for cell in self.term.viewport_row(y).cells() {
                if !cell.flags.contains(nyx_vt::Flags::WIDE_SPACER) {
                    s.push(cell.ch);
                }
            }
            s.push('\n');
        }
        s
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
        unsafe { libc::ioctl(self.master, libc::TIOCSWINSZ, &ws) };
        self.term.resize(cols as usize, rows as usize);
    }

    pub fn pid(&self) -> i32 {
        self.child.id() as i32
    }
}

/// Resident memory of `pid` and its descendants, in bytes (nvim runs its
/// UI and its server as two processes).
pub fn rss(pid: i32) -> usize {
    let out = Command::new("/bin/ps").args(["-axo", "pid=,ppid=,rss="]).output().unwrap();
    let procs: Vec<(i32, i32, usize)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace().map(|x| x.parse::<i64>().ok());
            Some((it.next()?? as i32, it.next()?? as i32, it.next()?? as usize))
        })
        .collect();
    let mut tree = vec![pid];
    let mut i = 0;
    while i < tree.len() {
        let p = tree[i];
        tree.extend(procs.iter().filter(|x| x.1 == p).map(|x| x.0));
        i += 1;
    }
    procs.iter().filter(|x| tree.contains(&x.0)).map(|x| x.2).sum::<usize>() * 1024
}

/// Physical footprint of `pid` (what Activity Monitor shows as memory), in bytes.
pub fn footprint(pid: i32) -> usize {
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let r = unsafe {
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&mut info as *mut libc::rusage_info_v2).cast())
    };
    if r != 0 { 0 } else { info.ri_phys_footprint as usize }
}

/// CPU time `pid` has used (user + system).
#[allow(deprecated)]
pub fn cpu(pid: i32) -> Duration {
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let r = unsafe {
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&mut info as *mut libc::rusage_info_v2).cast())
    };
    if r != 0 {
        return Duration::ZERO;
    }
    // Mach absolute time units; 1 ns on Apple silicon after the timebase.
    let mut tb = libc::mach_timebase_info { numer: 0, denom: 0 };
    unsafe { libc::mach_timebase_info(&mut tb) };
    let ticks = info.ri_user_time + info.ri_system_time;
    Duration::from_nanos(ticks * tb.numer as u64 / tb.denom as u64)
}

/// Waits until `pid` has used no CPU for `still` (the highlighter has
/// finished, say), at most `limit`. How long that took.
pub fn wait_idle(pid: i32, still: Duration, limit: Duration) -> Duration {
    let t0 = Instant::now();
    let mut last = cpu(pid);
    loop {
        std::thread::sleep(still);
        let now = cpu(pid);
        if now.saturating_sub(last) < Duration::from_millis(2) || t0.elapsed() > limit {
            return t0.elapsed();
        }
        last = now;
    }
}

/// The start of the file's first line, as it shows on screen.
fn first_words(file: &Path) -> String {
    use std::io::Read;
    let mut f = std::fs::File::open(file).unwrap();
    let mut buf = vec![0u8; 4096];
    let n = f.read(&mut buf).unwrap();
    let s = String::from_utf8_lossy(&buf[..n]);
    let line = s.lines().next().unwrap_or("");
    let trimmed = line.trim_start();
    // ASCII only and short: every editor shows it the same way.
    trimmed.chars().take_while(|c| c.is_ascii() && *c != '\t').take(12).collect::<String>().trim_end().to_string()
}

/// Startup to the settled first screen, memory after open.
pub fn startup(dir: &Path, scratch: &Path, editors: &[Which], names: &[&str], runs: usize) {
    let mut t = Table::new(
        &format!("Startup on a pty, end to end ({COLS}x{ROWS}; spawn → ...; median / max of the runs)"),
        &["editor", "input", "runs", "first frame (2026l)", "first line shown", "settled (last byte before 300 ms quiet)", "settled max", "RSS settled", "RSS / file", "footprint"],
    );
    for which in editors {
        for name in names {
            let path = data::ensure(dir, name);
            let size = std::fs::metadata(&path).unwrap().len() as usize;
            let runs = if size > 30 << 20 { runs.min(3) } else { runs };
            let (mut ff, mut ts, mut st, mut mem, mut fps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            for _ in 0..runs {
                let s = Session::start(which, &path, scratch, None);
                if let Some(f) = s.first_frame {
                    ff.push(f);
                }
                if let Some(x) = s.text_shown {
                    ts.push(x);
                }
                st.push(s.settled);
                mem.push(rss(s.session.pid()));
                fps.push(footprint(s.session.pid()));
                drop(s);
            }
            mem.sort();
            let m = mem[mem.len() / 2];
            t.row(vec![
                which.name(),
                name.to_string(),
                runs.to_string(),
                if ff.is_empty() { "-".into() } else { summary(&ff).median() },
                if ts.is_empty() { "never".into() } else { summary(&ts).median() },
                summary(&st).median(),
                summary(&st).max(),
                fmt_bytes(m),
                format!("{:.1}x", m as f64 / size as f64),
                {
                    fps.sort();
                    fmt_bytes(fps[fps.len() / 2])
                },
            ]);
        }
    }
    for w in editors {
        println!("- {}: {}", w.name(), w.how());
    }
}

/// Keystrokes and scrolling through the pty: write the key, read until the
/// frame it causes has ended.
pub fn keys(dir: &Path, scratch: &Path, which: &Which, names: &[&str], n: usize) {
    let mut t = Table::new(
        "Keystrokes end to end on a pty (write key → end of the frame read back)",
        &["case", "input", "n", "median", "p99", "max", "bytes/frame"],
    );
    let rec = |t: &mut Table, case: &str, name: &str, v: Vec<(Duration, usize)>| {
        if v.is_empty() {
            t.row(vec![case.into(), name.into(), "0".into(), "timeout".into(), "-".into(), "-".into(), "-".into()]);
            return;
        }
        let times: Vec<Duration> = v.iter().map(|x| x.0).collect();
        let s = summary(&times);
        let b = v.iter().map(|x| x.1).sum::<usize>() / v.len();
        t.row(vec![case.into(), name.into(), v.len().to_string(), s.median(), s.p99(), s.max(), fmt_bytes(b)]);
    };
    for name in names {
        let path = data::ensure(dir, name);
        let st = Session::start(which, &path, scratch, None);
        let mut s = st.session;
        let pid = s.pid();
        // Let the highlighter finish so typing is measured as it is later on.
        wait_idle(pid, Duration::from_millis(500), Duration::from_secs(120));
        s.settle(Duration::from_millis(50));
        let lines = std::fs::read(&path).unwrap().iter().filter(|&&b| b == b'\n').count();
        let goto = |line: usize| {
            let mut k = b"\x1b[108;9u".to_vec();
            k.extend_from_slice(line.to_string().as_bytes());
            k.push(b'\r');
            k
        };
        for (label, line) in [("type@start", 1), ("type@middle", lines / 2), ("type@end", lines.saturating_sub(1))] {
            if lines <= 1 && label != "type@end" {
                // One line: start, middle and end are the same place.
                continue;
            }
            s.key(&goto(line));
            s.key(b"\x1b[F"); // End
            s.settle(Duration::from_millis(30));
            let mut v = Vec::new();
            for i in 0..n {
                v.extend(s.key(if i % 2 == 0 { b"x" } else { b"\x7f" }));
            }
            rec(&mut t, label, name, v);
        }
        let mut v = Vec::new();
        for _ in 0..(n / 10).max(5) {
            v.extend(s.key(&b"abcdefghij".repeat(20)));
        }
        rec(&mut t, "burst 200 chars (one write)", name, v);
        let mut v = Vec::new();
        for _ in 0..n / 2 {
            v.extend(s.key(b"\r"));
        }
        rec(&mut t, "Enter", name, v);
        let mut v = Vec::new();
        for _ in 0..n / 2 {
            v.extend(s.key(b"\x7f"));
        }
        rec(&mut t, "Backspace", name, v);
        s.key(&goto(lines / 2));
        s.settle(Duration::from_millis(30));
        let mut v = Vec::new();
        for i in 0..n {
            v.extend(s.key(if i % 2 == 0 { b"\x1b[B" } else { b"\x1b[A" }));
        }
        rec(&mut t, "Down/Up", name, v);
        let mut v = Vec::new();
        for i in 0..n {
            v.extend(s.key(if i % 2 == 0 { b"\x1b[6~" } else { b"\x1b[5~" }));
        }
        rec(&mut t, "PageDown/PageUp", name, v);
        let mut v = Vec::new();
        for i in 0..n {
            let wheel: &[u8] = if i % 2 == 0 { b"\x1b[<65;30;10M" } else { b"\x1b[<64;30;10M" };
            v.extend(s.key(&wheel.repeat(5)));
        }
        rec(&mut t, "wheel x5", name, v);
        let mut v = Vec::new();
        for i in 0..10 {
            v.extend(s.key(if i % 2 == 0 { b"\x1b[1;9B" } else { b"\x1b[1;9A" }));
        }
        rec(&mut t, "Cmd+Down/Up", name, v);
        let mut v = Vec::new();
        for i in 0..10 {
            v.extend(s.key(&goto(if i % 2 == 0 { lines / 2 } else { lines / 3 })));
        }
        rec(&mut t, "go to line", name, v);
        for (label, size) in [("paste 1 KB", 1usize << 10), ("paste 1 MB", 1 << 20)] {
            let mut p = b"\x1b[200~".to_vec();
            p.extend_from_slice(data::rust_like(size, 97).as_bytes());
            p.extend_from_slice(b"\x1b[201~");
            let mut v = Vec::new();
            for _ in 0..3 {
                // The frame after the whole paste: wait for quiet.
                let t0 = Instant::now();
                let b0 = s.bytes;
                let h = s.write_async(p.clone());
                let _ = h.join();
                s.settle(Duration::from_millis(200));
                let d = s.last_byte.unwrap().saturating_duration_since(t0);
                v.push((d, s.bytes - b0));
                s.key(b"\x1b[122;9u"); // undo
                s.settle(Duration::from_millis(50));
            }
            rec(&mut t, label, name, v);
        }
        // Resize: SIGWINCH and the full redraw.
        let mut v = Vec::new();
        for i in 0..10 {
            let frames = s.frames;
            let b0 = s.bytes;
            let t0 = Instant::now();
            if i % 2 == 0 { s.resize(100, 35) } else { s.resize(COLS, ROWS) }
            while s.frames == frames && t0.elapsed() < Duration::from_secs(30) {
                s.read_some(Duration::from_millis(20));
            }
            v.push((s.last_byte.unwrap() - t0, s.bytes - b0));
        }
        rec(&mut t, "resize (SIGWINCH)", name, v);
    }
}

/// Memory after open, after 10k edits, after the highlighter has gone
/// through the file; CPU used while idle.
pub fn memory(dir: &Path, scratch: &Path, which: &Which, names: &[&str]) {
    let mut t = Table::new(
        "Memory and idle CPU, end to end (RSS from ps; CPU from proc_pid_rusage)",
        &["input", "file", "RSS settled", "x file", "footprint settled", "x file", "RSS idle (highlight done)", "time to idle", "RSS / footprint after 10k edits", "idle CPU over 10 s"],
    );
    for name in names {
        let path = data::ensure(dir, name);
        let size = std::fs::metadata(&path).unwrap().len() as usize;
        let st = Session::start(which, &path, scratch, None);
        let mut s = st.session;
        let pid = s.pid();
        let open = rss(pid);
        let open_fp = footprint(pid);
        let took = wait_idle(pid, Duration::from_millis(500), Duration::from_secs(300));
        let idle = rss(pid);
        let c0 = cpu(pid);
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(10) {
            s.read_some(Duration::from_millis(200));
        }
        let idle_cpu = cpu(pid).saturating_sub(c0);
        // 10k edits, typed in the middle a hundred at a time.
        let lines = std::fs::read(&path).unwrap().iter().filter(|&&b| b == b'\n').count();
        let mut k = b"\x1b[108;9u".to_vec();
        k.extend_from_slice((lines / 2).to_string().as_bytes());
        k.push(b'\r');
        s.key(&k);
        for i in 0..100 {
            let chunk: Vec<u8> = (0..100).map(|j| if (i + j) % 9 == 8 { b'\r' } else { b'a' + (j % 26) as u8 }).collect();
            s.key(&chunk);
        }
        s.settle(Duration::from_millis(200));
        let edited = rss(pid);
        let edited_fp = footprint(pid);
        t.row(vec![
            name.to_string(),
            fmt_bytes(size),
            fmt_bytes(open),
            format!("{:.1}", open as f64 / size as f64),
            fmt_bytes(open_fp),
            format!("{:.1}", open_fp as f64 / size as f64),
            fmt_bytes(idle),
            fmt_ms(took),
            format!("{} / {}", fmt_bytes(edited), fmt_bytes(edited_fp)),
            fmt_ms(idle_cpu),
        ]);
    }
}

/// Wheel scrolling end to end: SGR wheel reports as NyX writes them (one
/// report per line of scroll the app computes; the editor here scrolls 3
/// rows per report, as it does outside NyX, not NyX's 1, to stay
/// comparable with earlier runs).
pub fn csv(dir: &Path, scratch: &Path, names: &[&str]) {
    let mut t = Table::new(
        "Wheel scrolling end to end on a pty (120x40; one wheel report = 3 rows; after the highlighter has finished)",
        &[
            "input", "wrap", "one report → frame: median", "p99", "max", "bytes/frame", "300 reports in one write → settled",
            "frames drawn", "trackpad-like (60 × 3 reports, 8 ms apart): lag after last", "frames drawn",
            "same swipe right after open: lag after last", "longest gap between frames",
        ],
    );
    let down: &[u8] = b"\x1b[<65;40;10M";
    let up: &[u8] = b"\x1b[<64;40;10M";
    for name in names {
        let path = data::ensure(dir, name);
        for wrap in [false, true] {
            let st = Session::start(&Which::Nyx, &path, scratch, Some(wrap));
            let mut s = st.session;
            // A swipe down at once, while the highlighter is still going.
            let mut gap = Duration::ZERO;
            let mut last_frame = Instant::now();
            let mut frames = s.frames;
            for _ in 0..60 {
                s.write(&down.repeat(3));
                let until = Instant::now() + Duration::from_millis(8);
                while Instant::now() < until {
                    s.read_some(Duration::from_millis(1));
                    if s.frames != frames {
                        frames = s.frames;
                        gap = gap.max(s.last_byte.unwrap() - last_frame);
                        last_frame = s.last_byte.unwrap();
                    }
                }
            }
            let last_write = Instant::now();
            s.settle(Duration::from_millis(300));
            let early_lag = s.last_byte.unwrap().saturating_duration_since(last_write);
            s.key(b"\x1b[1;9A");
            wait_idle(s.pid(), Duration::from_millis(500), Duration::from_secs(120));
            s.settle(Duration::from_millis(50));
            // One report at a time, each frame waited for.
            let mut v = Vec::new();
            for _ in 0..300 {
                // At the end of the file a report draws nothing.
                match s.key(down) {
                    Some(x) => v.push(x),
                    None => break,
                }
            }
            let times: Vec<Duration> = v.iter().map(|x| x.0).collect();
            let sm = summary(&times);
            let bytes = v.iter().map(|x| x.1).sum::<usize>() / v.len().max(1);
            // Back to the top, then 300 reports in one write.
            s.key(b"\x1b[1;9A");
            s.settle(Duration::from_millis(100));
            let f0 = s.frames;
            let t0 = Instant::now();
            // From a thread: the editor writes frames back while it reads.
            let h = s.write_async(down.repeat(300));
            s.settle(Duration::from_millis(300));
            let _ = h.join();
            let bulk = s.last_byte.unwrap().saturating_duration_since(t0);
            let bulk_frames = s.frames - f0;
            // As a trackpad swipe: a few reports every 8 ms.
            let f0 = s.frames;
            for _ in 0..60 {
                s.write(&up.repeat(3)); // 36 bytes: fits the pty buffer
                let until = Instant::now() + Duration::from_millis(8);
                while Instant::now() < until {
                    s.read_some(Duration::from_millis(1));
                }
            }
            let last_write = Instant::now();
            s.settle(Duration::from_millis(300));
            let lag = s.last_byte.unwrap().saturating_duration_since(last_write);
            let pad_frames = s.frames - f0;
            t.row(vec![
                name.to_string(),
                if wrap { "on" } else { "off" }.into(),
                sm.median(),
                sm.p99(),
                sm.max(),
                fmt_bytes(bytes),
                fmt_ms(bulk),
                bulk_frames.to_string(),
                fmt_ms(lag),
                pad_frames.to_string(),
                fmt_ms(early_lag),
                fmt_ms(gap),
            ]);
        }
    }
}
