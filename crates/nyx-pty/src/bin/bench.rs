//! Benchmarks for nyx-pty.
//!
//! ```text
//! nyx-pty-bench [--data DIR] [--runs N] [--login] [throughput] [spawn] [reads]
//! ```
//!
//! * `throughput`: `cat FILE` through a real PTY for each benchmark file in
//!   DIR (or `$NYX_BENCH_DATA`): MB/s into a sink that discards, into a cheap
//!   locked sink (a running hash), and a bare read loop for reference.
//! * `spawn`: time from spawn to first output of `zsh -f -c 'printf x'`:
//!   plain, as a direct login shell, and (with `--login`, a few runs only)
//!   through `/usr/bin/login`.
//! * `reads`: sizes returned by read(2) on the master under several setups.
//!
//! The machine may be busy with other work: compare numbers within one run.

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("nyx-pty-bench runs on macOS only");
}

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};

    use nyx_pty::{Command, Event, Login, Options, Pty, Sink, TermLock, WindowSize};

    struct Args {
        data: Option<PathBuf>,
        runs: usize,
        login: bool,
        what: Vec<String>,
    }

    fn args() -> Args {
        let mut a = Args {
            data: std::env::var_os("NYX_BENCH_DATA").map(PathBuf::from),
            runs: 5,
            login: false,
            what: vec![],
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--data" => a.data = it.next().map(PathBuf::from),
                "--runs" => a.runs = it.next().and_then(|v| v.parse().ok()).unwrap_or(5),
                "--login" => a.login = true,
                "-h" | "--help" => {
                    println!(
                        "nyx-pty-bench [--data DIR] [--runs N] [--login] [throughput] [spawn] [reads]"
                    );
                    std::process::exit(0);
                }
                other => a.what.push(other.to_string()),
            }
        }
        if a.what.is_empty() {
            a.what = vec!["throughput".into(), "spawn".into(), "reads".into()];
        }
        a
    }

    pub fn main() {
        let a = args();
        for what in &a.what {
            match what.as_str() {
                "throughput" => throughput(&a),
                "spawn" => spawn(&a),
                "reads" => reads(&a),
                other => eprintln!("unknown benchmark {other}"),
            }
        }
    }

    fn files(a: &Args) -> Vec<(String, PathBuf)> {
        let Some(dir) = &a.data else {
            eprintln!("no data directory: pass --data DIR or set NYX_BENCH_DATA");
            return vec![];
        };
        ["ascii", "color", "unicode", "seq", "cursor"]
            .iter()
            .map(|n| (n.to_string(), dir.join(format!("{n}.txt"))))
            .filter(|(_, p)| p.exists())
            .collect()
    }

    struct Hash(u64, usize);
    impl Sink for Hash {
        fn advance(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.0 = (self.0 ^ b as u64).wrapping_mul(0x100000001b3);
            }
            self.1 += bytes.len();
        }
    }

    /// Seconds for `cat path` to finish through the pipeline, and bytes seen.
    fn run_cat(path: &Path, locked: bool) -> (f64, usize) {
        let mut cmd = Command::new("/bin/cat");
        cmd.arg(path);
        let start = Instant::now();
        let pty = Pty::spawn(&cmd, WindowSize::new(120, 40), Options::default()).unwrap();
        let (tx, rx) = mpsc::channel();
        let events = move |e| {
            if let Event::Exit(_) = e {
                let _ = tx.send(Instant::now());
            }
        };
        let count = Arc::new(AtomicUsize::new(0));
        let sink = Arc::new(TermLock::new(Hash(0xcbf29ce484222325, 0)));
        if locked {
            pty.attach(sink.clone(), events).unwrap();
        } else {
            let c = count.clone();
            pty.attach_unlocked(
                move |b: &[u8]| {
                    c.fetch_add(b.len(), Ordering::Relaxed);
                },
                events,
            )
            .unwrap();
        }
        let end = rx.recv_timeout(Duration::from_secs(120)).expect("no exit");
        pty.close(Duration::from_secs(2));
        let n = if locked {
            sink.lock().1
        } else {
            count.load(Ordering::Relaxed)
        };
        ((end - start).as_secs_f64(), n)
    }

    fn stats(mut v: Vec<f64>) -> (f64, f64) {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (v[0], v[v.len() / 2])
    }

    fn throughput(a: &Args) {
        println!(
            "\n## Throughput: cat FILE through the PTY ({} runs; MB/s at best time / median time)\n",
            a.runs
        );
        println!(
            "| file | size MB | bare read loop | pipeline, discarding sink | pipeline, locked hashing sink |"
        );
        println!("|---|---:|---:|---:|---:|");
        for (name, path) in files(a) {
            let mut bare = Vec::new();
            let mut raw = Vec::new();
            let mut sink = Vec::new();
            let mut size = 0.0;
            // Interleaved so that a burst of load elsewhere hits all three.
            // Each run's own byte count is used: the kernel occasionally
            // doubles a CR, so counts differ by a few hundred bytes.
            for _ in 0..a.runs {
                let (t, n) = bare_read(&path, 65536, false);
                bare.push(n as f64 / 1e6 / t);
                size = n as f64 / 1e6;
                let (t, n) = run_cat(&path, false);
                raw.push(n as f64 / 1e6 / t);
                let (t, n) = run_cat(&path, true);
                sink.push(n as f64 / 1e6 / t);
            }
            let f = |v: Vec<f64>| {
                let (min, med) = stats(v.iter().map(|x| -x).collect());
                format!("{:.0} / {:.0}", -min, -med)
            };
            println!(
                "| {name} | {size:.1} | {} | {} | {} |",
                f(bare),
                f(raw),
                f(sink)
            );
        }
    }

    /// Time to first output byte of `cmd`, and to the byte `x`.
    fn first_byte(cmd: &Command) -> (f64, f64, f64, String) {
        let start = Instant::now();
        let pty = Pty::spawn(cmd, WindowSize::new(80, 24), Options::default()).unwrap();
        let spawned = start.elapsed().as_secs_f64();
        let (tx, rx) = mpsc::channel();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let first = Arc::new(Mutex::new(None));
        let f2 = first.clone();
        pty.attach_unlocked(
            move |b: &[u8]| {
                let now = Instant::now();
                f2.lock().unwrap().get_or_insert(now);
                let mut s = s2.lock().unwrap();
                s.extend_from_slice(b);
                if s.ends_with(b"x") {
                    let _ = tx.send(now);
                }
            },
            |_| {},
        )
        .unwrap();
        let x = rx.recv_timeout(Duration::from_secs(10)).expect("no output");
        pty.close(Duration::from_secs(2));
        let first = first.lock().unwrap().unwrap();
        let text = String::from_utf8_lossy(&seen.lock().unwrap()).into_owned();
        (
            spawned * 1e3,
            (first - start).as_secs_f64() * 1e3,
            (x - start).as_secs_f64() * 1e3,
            text,
        )
    }

    fn spawn(a: &Args) {
        println!("\n## Spawn to output: zsh -f -c 'printf x' (ms; min / median)\n");
        println!("| mode | runs | spawn() returns | first byte | the `x` |");
        println!("|---|---:|---:|---:|---:|");
        let mut modes = vec![
            ("plain", Login::None, a.runs.max(10)),
            ("direct login (-zsh)", Login::Direct, a.runs.max(10)),
        ];
        if a.login {
            // A setuid program that also writes the login records: keep it short.
            modes.push(("login -flp wrapper", Login::Wrapper, 3));
        }
        let mut sample = Vec::new();
        for (name, login, runs) in modes {
            let mut cmd = Command::new("/bin/zsh");
            cmd.args(["-f", "-c", "printf x"]).login(login);
            let (mut s, mut f, mut x) = (vec![], vec![], vec![]);
            for _ in 0..runs {
                let r = first_byte(&cmd);
                s.push(r.0);
                f.push(r.1);
                x.push(r.2);
                if login == Login::Wrapper {
                    sample.push(r.3);
                }
            }
            let fmt = |v: Vec<f64>| {
                let (min, med) = stats(v);
                format!("{min:.2} / {med:.2}")
            };
            println!("| {name} | {runs} | {} | {} | {} |", fmt(s), fmt(f), fmt(x));
        }
        for s in sample.iter().take(1) {
            println!("\nOutput through the login wrapper: {s:?}");
        }
    }

    /// A bare loop reading the master of a PTY that `cat path` writes to: the
    /// ceiling for any pipeline. Returns (seconds, bytes).
    fn bare_read(path: &Path, bufsize: usize, opts_kqueue: bool) -> (f64, usize) {
        let (sizes, t, n) = probe(path, bufsize, opts_kqueue, None, false, false);
        let _ = sizes;
        (t, n)
    }

    /// Spawns `cat path` on a fresh PTY (plain fork/exec, no controlling
    /// terminal needed) and reads the master in a loop. Returns the read
    /// sizes histogram (max, mean), seconds and bytes.
    fn probe(
        path: &Path,
        bufsize: usize,
        kq: bool,
        speed: Option<libc::speed_t>,
        pkt: bool,
        spin: bool,
    ) -> ((usize, f64), f64, usize) {
        use std::ffi::CString;
        let file = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        let cat = c"/bin/cat";
        // SAFETY: plain system calls on descriptors created here; the child
        // only makes async-signal-safe calls before exec.
        unsafe {
            let (mut m, mut s) = (0, 0);
            assert_eq!(
                libc::openpty(
                    &mut m,
                    &mut s,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut()
                ),
                0
            );
            libc::fcntl(m, libc::F_SETFD, libc::FD_CLOEXEC);
            if let Some(sp) = speed {
                let mut t: libc::termios = std::mem::zeroed();
                libc::tcgetattr(s, &mut t);
                libc::cfsetospeed(&mut t, sp);
                libc::tcsetattr(s, libc::TCSANOW, &t);
            }
            if pkt {
                let one: libc::c_int = 1;
                libc::ioctl(m, libc::TIOCPKT, &one);
            }
            let argv = [cat.as_ptr(), file.as_ptr(), std::ptr::null()];
            let start = Instant::now();
            let pid = libc::fork();
            if pid == 0 {
                libc::dup2(s, 1);
                libc::execv(cat.as_ptr(), argv.as_ptr());
                libc::_exit(127);
            }
            libc::close(s);
            if kq {
                libc::fcntl(m, libc::F_SETFL, libc::O_NONBLOCK);
            }
            let kqfd = libc::kqueue();
            let ev = libc::kevent {
                ident: m as usize,
                filter: libc::EVFILT_READ,
                flags: libc::EV_ADD | libc::EV_CLEAR,
                fflags: 0,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            libc::kevent(kqfd, &ev, 1, std::ptr::null_mut(), 0, std::ptr::null());
            let mut buf = vec![0u8; bufsize];
            let (mut total, mut reads, mut max) = (0usize, 0usize, 0usize);
            let mut retries = 0;
            loop {
                let n = libc::read(m, buf.as_mut_ptr().cast(), bufsize);
                if n > 0 {
                    retries = 0;
                    total += n as usize;
                    reads += 1;
                    max = max.max(n as usize);
                    continue;
                }
                if n < 0 && *libc::__error() == libc::EAGAIN {
                    if spin && retries < 64 {
                        retries += 1;
                        continue;
                    }
                    let mut out: libc::kevent = std::mem::zeroed();
                    libc::kevent(kqfd, std::ptr::null(), 0, &mut out, 1, std::ptr::null());
                    continue;
                }
                if n < 0 && *libc::__error() == libc::EINTR {
                    continue;
                }
                break;
            }
            let t = start.elapsed().as_secs_f64();
            let mut st = 0;
            libc::waitpid(pid, &mut st, 0);
            libc::close(m);
            libc::close(kqfd);
            if pkt {
                // Each read carries one status byte in packet mode.
                total -= reads;
            }
            ((max, total as f64 / reads.max(1) as f64), t, total)
        }
    }

    fn reads(a: &Args) {
        let Some((name, path)) = files(a).into_iter().next() else {
            return;
        };
        println!(
            "\n## read(2) sizes on the master, `cat {name}.txt` ({} runs, best MB/s / median MB/s)\n",
            a.runs
        );
        println!("| setup | max read | mean read | MB/s |");
        println!("|---|---:|---:|---:|");
        type Setup = (&'static str, usize, bool, Option<libc::speed_t>, bool, bool);
        let setups: Vec<Setup> = vec![
            ("blocking, 1 KiB buffer", 1024, false, None, false, false),
            ("blocking, 64 KiB buffer", 65536, false, None, false, false),
            ("blocking, 1 MiB buffer", 1 << 20, false, None, false, false),
            (
                "non-blocking + kqueue, 64 KiB",
                65536,
                true,
                None,
                false,
                false,
            ),
            (
                "non-blocking, up to 64 re-reads before kqueue",
                65536,
                true,
                None,
                false,
                true,
            ),
            ("blocking, TIOCPKT", 65536, false, None, true, false),
            (
                "blocking, ospeed 300",
                65536,
                false,
                Some(300),
                false,
                false,
            ),
            (
                "blocking, ospeed 230400",
                65536,
                false,
                Some(230400),
                false,
                false,
            ),
        ];
        for (label, buf, kq, speed, pkt, spin) in setups {
            let mut times = Vec::new();
            let mut sizes = (0, 0.0);
            let mut bytes = 0;
            for _ in 0..a.runs {
                let (s, t, n) = probe(&path, buf, kq, speed, pkt, spin);
                sizes = s;
                times.push(t);
                bytes = n;
            }
            let (min, med) = stats(times);
            let mb = bytes as f64 / 1e6;
            println!(
                "| {label} | {} | {:.0} | {:.0} / {:.0} |",
                sizes.0,
                sizes.1,
                mb / min,
                mb / med
            );
        }
    }
}
