//! Who asks a vendor: one at a time, and the others wait for what it is told.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use super::account::No;

const LOOKS: Duration = Duration::from_millis(20);

/// How it went with asking.
#[derive(Clone, Copy, Default)]
pub struct Turn {
    /// When the last answer was there, or none came.
    pub asked: Option<u64>,
    /// Not before this, whoever wants it.
    pub after: u64,
    pub no: Option<No>,
}

#[derive(Default)]
pub struct Line {
    turn: Mutex<Turn>,
    waits: AtomicUsize,
}

impl Line {
    /// `None` once `gone` says that nobody waits for it any more.
    pub fn wait(&self, gone: &dyn Fn() -> bool) -> Option<MutexGuard<'_, Turn>> {
        self.waits.fetch_add(1, Ordering::SeqCst);
        let turn = loop {
            match self.turn.try_lock() {
                Ok(turn) => break Some(turn),
                Err(TryLockError::Poisoned(turn)) => break Some(turn.into_inner()),
                Err(TryLockError::WouldBlock) if gone() => break None,
                Err(TryLockError::WouldBlock) => std::thread::sleep(LOOKS),
            }
        };
        self.waits.fetch_sub(1, Ordering::SeqCst);
        turn
    }

    /// Whether somebody waits for what the one whose turn it is will be told.
    pub fn is_waited_for(&self) -> bool {
        self.waits.load(Ordering::SeqCst) > 0
    }
}
