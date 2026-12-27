//! The open sessions, by the number that Kotlin has for each.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use nyx_remote::Session;

static OPEN: LazyLock<Mutex<Open>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Open {
    sessions: HashMap<i64, Arc<Session>>,
    /// The number of the last one. None is used twice.
    last: i64,
}

fn open() -> MutexGuard<'static, Open> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keep `session`, and say under which number.
pub(crate) fn keep(session: Session) -> i64 {
    let mut open = open();
    open.last += 1;
    let handle = open.last;
    open.sessions.insert(handle, Arc::new(session));
    handle
}

/// The session `handle`, unless it was closed or never was. Nobody else has to
/// wait while the caller uses it.
pub(crate) fn get(handle: i64) -> Option<Arc<Session>> {
    open().sessions.get(&handle).cloned()
}

/// Take the session out, for the caller to close.
pub(crate) fn take(handle: i64) -> Option<Arc<Session>> {
    open().sessions.remove(&handle)
}
