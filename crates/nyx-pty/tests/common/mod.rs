//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use nyx_pty::{Command, Event, Options, Pty, Sink, TermLock, WindowSize};

/// Keeps everything the child printed.
#[derive(Default)]
pub struct Buf {
    pub data: Vec<u8>,
    pub calls: usize,
}

impl Sink for Buf {
    fn advance(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
        self.calls += 1;
    }
}

pub struct Session {
    pub pty: Option<Pty>,
    pub term: Arc<TermLock<Buf>>,
    pub events: Receiver<Event>,
}

pub fn sh(script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", script]);
    cmd
}

pub fn start(cmd: &Command) -> Session {
    start_with(cmd, Options::default())
}

pub fn start_with(cmd: &Command, opts: Options) -> Session {
    let pty = Pty::spawn(cmd, WindowSize::with_cells(80, 24, 8, 16), opts).expect("spawn");
    let term = Arc::new(TermLock::new(Buf::default()));
    let (tx, events) = mpsc::channel();
    pty.attach(term.clone(), move |ev| {
        let _ = tx.send(ev);
    })
    .expect("attach");
    Session {
        pty: Some(pty),
        term,
        events,
    }
}

impl Session {
    pub fn pty(&self) -> &Pty {
        self.pty.as_ref().unwrap()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.term.lock().data).into_owned()
    }

    /// Waits until the output contains `needle`.
    pub fn wait_for(&self, needle: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.text().contains(needle) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            let _ = self.events.recv_timeout(Duration::from_millis(20));
        }
    }

    /// Waits for the exit event; returns the output as it was at that point.
    pub fn wait_exit(
        &self,
        timeout: Duration,
    ) -> Option<(Option<std::process::ExitStatus>, Vec<u8>)> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Event::Exit(status)) => return Some((status, self.term.lock().data.clone())),
                Ok(Event::Wakeup) => {}
                Err(_) => return None,
            }
        }
    }

    pub fn close(&mut self, timeout: Duration) -> bool {
        self.pty.take().unwrap().close(timeout)
    }
}

/// Whether process `pid` no longer exists (not even as a zombie).
pub fn gone(pid: u32) -> bool {
    // SAFETY: signal 0 only checks for existence.
    let r = unsafe { libc::kill(pid as i32, 0) };
    r == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

pub fn wait_gone(pid: u32, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if gone(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    gone(pid)
}

/// Iterations for the stress loops (`NYX_PTY_STRESS`, default 10).
pub fn iterations() -> usize {
    std::env::var("NYX_PTY_STRESS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10)
}

/// FNV-1a, enough to compare streams.
pub fn hash(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

pub const FNV_START: u64 = 0xcbf29ce484222325;

pub fn scratch_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("nyx-pty-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
