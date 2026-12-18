//! A mutex that the PTY consumer thread yields to everyone else.
//!
//! The consumer wants the lock nearly all the time during a flood; a plain
//! mutex would let it re-acquire right after releasing and starve the
//! renderer. Here other threads announce themselves before blocking, and the
//! consumer (a) does not re-acquire while anyone is announced and (b) checks
//! for announcements between small chunks while it holds the lock, releasing
//! early. A renderer therefore waits for at most one chunk of parsing.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// Shared state (the terminal) fed by the PTY and read by the UI.
pub struct TermLock<T: ?Sized> {
    waiting: AtomicUsize,
    inner: Mutex<T>,
}

/// Guard returned by [`TermLock::lock`].
pub struct TermGuard<'a, T: ?Sized> {
    guard: MutexGuard<'a, T>,
}

impl<T> TermLock<T> {
    pub fn new(value: T) -> Self {
        Self {
            waiting: AtomicUsize::new(0),
            inner: Mutex::new(value),
        }
    }

    pub fn into_inner(self) -> T {
        self.inner.into_inner().unwrap_or_else(|e| e.into_inner())
    }
}

impl<T: ?Sized> TermLock<T> {
    /// Locks with priority over the PTY consumer: it lets go within one
    /// chunk of parsing and does not take the lock back until this guard and
    /// every other prioritised waiter are done.
    pub fn lock(&self) -> TermGuard<'_, T> {
        if let Ok(guard) = self.try_lock_inner() {
            return TermGuard { guard };
        }
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        TermGuard { guard }
    }

    pub fn try_lock(&self) -> Option<TermGuard<'_, T>> {
        self.try_lock_inner().ok().map(|guard| TermGuard { guard })
    }

    fn try_lock_inner(&self) -> Result<MutexGuard<'_, T>, ()> {
        match self.inner.try_lock() {
            Ok(g) => Ok(g),
            Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => Err(()),
        }
    }

    /// True while some thread is blocked in [`lock`](Self::lock).
    pub fn contended(&self) -> bool {
        self.waiting.load(Ordering::SeqCst) != 0
    }

    /// The consumer's way in: waits until no prioritised thread is waiting.
    pub(crate) fn lock_yielding(&self) -> MutexGuard<'_, T> {
        loop {
            self.wait_uncontended();
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !self.contended() {
                return guard;
            }
            drop(guard);
        }
    }

    /// Spins briefly, then yields, then sleeps in short steps until no one
    /// is waiting. The waiter is about to get the mutex, so this is short.
    fn wait_uncontended(&self) {
        let start = Instant::now();
        let mut spins = 0u32;
        while self.contended() {
            if spins < 64 {
                std::hint::spin_loop();
                spins += 1;
            } else if start.elapsed() < Duration::from_micros(200) {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_micros(50));
            }
        }
    }
}

impl<T: ?Sized> Deref for TermGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T: ?Sized> DerefMut for TermGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}
