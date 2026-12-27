//! How many threads the server has, so that `stop` can wait for them, but not
//! forever.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::sync::{lock, wait};

#[derive(Default)]
pub(crate) struct Threads {
    running: Mutex<usize>,
    ended: Condvar,
}

impl Threads {
    pub(crate) fn begin(&self) {
        *lock(&self.running) += 1;
    }

    pub(crate) fn end(&self) {
        *lock(&self.running) -= 1;
        self.ended.notify_all();
    }

    #[cfg(test)]
    pub(crate) fn running(&self) -> usize {
        *lock(&self.running)
    }

    /// Wait until none runs, for `most` at most.
    pub(crate) fn wait(&self, most: Duration) {
        let until = Instant::now() + most;
        let mut running = lock(&self.running);
        while *running > 0 {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            running = wait(&self.ended, running, Some(left));
        }
    }
}
