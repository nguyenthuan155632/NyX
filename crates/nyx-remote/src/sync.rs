//! Locks that a panic elsewhere does not spoil, and random bytes.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Lock `mutex`. No holder of a lock in this crate leaves what it guards half
/// changed, so one that panicked is no reason to panic too.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait to be woken, at most `most` when there is one.
pub(crate) fn wait<'a, T>(ready: &Condvar, guard: MutexGuard<'a, T>, most: Option<Duration>) -> MutexGuard<'a, T> {
    match most {
        Some(most) => ready.wait_timeout(guard, most).unwrap_or_else(PoisonError::into_inner).0,
        None => ready.wait(guard).unwrap_or_else(PoisonError::into_inner),
    }
}

/// `N` bytes nobody can guess.
///
/// # Panics
///
/// When the system has none to give: nothing here is safe without.
pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes
}
