//! Writes the web history on a thread of its own: a full one takes longer than
//! a frame. There is one thread at a time, which ends when nothing is left to
//! write; while it writes one history, only the newest of the others waits.

use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::webhistory::History;

type Write = dyn Fn(&History, &Path) -> io::Result<()> + Send + Sync;

/// How a history is written, and the thread started that does it. Tests hold
/// the one up and have both fail.
pub struct Io {
    pub write: Box<Write>,
    pub start: fn(Box<dyn FnOnce() + Send>) -> io::Result<()>,
}

impl Default for Io {
    fn default() -> Io {
        let start = |run| std::thread::Builder::new().name("nyx-web-history".into()).spawn(run).map(drop);
        Io { write: Box::new(History::save), start }
    }
}

pub struct Writer(Arc<Shared>);

/// What became of a history that was to be on disk at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// It is there.
    Saved,
    /// The disk has an older one, and nothing is being written. Why.
    Failed(String),
    /// Time was up. The one that is being written may still come to the disk,
    /// and this one after it.
    TimedOut,
}

struct Shared {
    path: PathBuf,
    io: Io,
    state: Mutex<State>,
    /// The thread is over.
    over: Condvar,
}

#[derive(Default)]
struct State {
    /// The thread is there, and takes what is `next`.
    runs: bool,
    next: Option<History>,
    /// `History::changes` of the one that is on disk.
    saved: u64,
    /// The same of the newest one given: it is on disk, or on its way there.
    given: u64,
    /// Why the last one written is not on disk.
    failed: Option<String>,
}

impl Writer {
    /// For the history that was loaded from `path`.
    pub fn new(path: PathBuf, io: Io) -> Writer {
        Writer(Arc::new(Shared { path, io, state: Mutex::default(), over: Condvar::new() }))
    }

    /// Has `history` written soon, if it is not on disk or on its way there.
    pub fn save(&self, history: &History) {
        let mut state = self.0.lock();
        if state.given == history.changes() {
            return;
        }
        state.given = history.changes();
        state.next = Some(history.clone());
        if std::mem::replace(&mut state.runs, true) {
            return;
        }
        drop(state);
        let shared = self.0.clone();
        if let Err(err) = (self.0.io.start)(Box::new(move || shared.run())) {
            eprintln!("nyx: no thread to save the web history: {err}");
            self.0.run();
        }
    }

    /// Has `history` written, and waits for it, for `most` at the longest.
    /// Nothing older comes to the disk after it.
    pub fn save_now(&self, history: &History, most: Duration) -> Written {
        let start = Instant::now();
        let mut failed = None;
        // Twice: what was on its way may have failed.
        for _ in 0..2 {
            self.save(history);
            let left = most.saturating_sub(start.elapsed());
            let wait = self.0.over.wait_timeout_while(self.0.lock(), left, |state| state.runs);
            let state = &mut wait.unwrap_or_else(PoisonError::into_inner).0;
            if state.runs {
                return Written::TimedOut;
            }
            // That the thread is over does not say that it got it there.
            if state.saved == history.changes() {
                return Written::Saved;
            }
            failed = state.failed.take();
        }
        Written::Failed(failed.unwrap_or_default())
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes what is next until nothing is.
    fn run(&self) {
        let mut state = self.lock();
        while let Some(history) = state.next.take() {
            drop(state);
            let write = || (self.io.write)(&history, &self.path).inspect_err(|err| eprintln!("nyx: cannot save the web history: {err}"));
            // Else whoever waits for the thread would wait for ever.
            let done = catch_unwind(AssertUnwindSafe(write)).unwrap_or_else(|_| Err(io::Error::other("NyX failed while it wrote")));
            let changes = history.changes();
            // Not while the lock is held: it is a lot to free.
            drop(history);
            state = self.lock();
            match done {
                Ok(()) => state.saved = changes,
                Err(err) => {
                    state.failed = Some(err.to_string());
                    if state.given == changes {
                        // So that the next save gives it again.
                        state.given = state.saved;
                    }
                }
            }
        }
        state.runs = false;
        self.over.notify_all();
    }
}

impl fmt::Debug for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Writer").field(&self.0.path).finish()
    }
}

#[cfg(test)]
mod tests;
