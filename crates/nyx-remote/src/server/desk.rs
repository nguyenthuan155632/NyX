//! What the keeper has to do, and when. Everybody else only leaves a word
//! here, so that nobody waits for the host.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use super::Notice;
use crate::sync::{lock, wait};

#[derive(Default)]
pub(crate) struct Desk {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    notices: VecDeque<Notice>,
    /// Somebody watches. Without, a change is nothing to do.
    watched: bool,
    /// The workspace may have changed since the host was asked.
    changed: bool,
    /// When the host may be asked next.
    next: Option<Instant>,
    /// Something is different that the keeper has to look at.
    poked: bool,
    stopped: bool,
}

/// What to do next.
pub(crate) enum Job {
    Tell(Notice),
    /// Ask for the workspace and show it.
    Show,
    /// Look at the pairing code, the uploads and the phones that are awaited, and
    /// come back.
    Look,
    End,
}

impl Desk {
    pub(crate) fn tell(&self, notice: Notice) {
        lock(&self.state).notices.push_back(notice);
        self.ready.notify_all();
    }

    pub(crate) fn changed(&self) {
        let mut state = lock(&self.state);
        // Whoever starts to watch gets the workspace anyway. And a keeper that
        // knows already is not woken again.
        if state.watched && !std::mem::replace(&mut state.changed, true) {
            self.ready.notify_all();
        }
    }

    /// Somebody watches. With `at_once` they wait for their first look, and
    /// get it whenever the host was asked last.
    pub(crate) fn watch(&self, at_once: bool) {
        let mut state = lock(&self.state);
        state.watched = true;
        state.changed = true;
        if at_once {
            state.next = None;
        }
        self.ready.notify_all();
    }

    /// Somebody does watch, as the keeper found.
    pub(crate) fn watched(&self) {
        lock(&self.state).watched = true;
    }

    /// Do not ask the host for `gap`. With `again`, do ask then.
    pub(crate) fn rest(&self, gap: Duration, again: bool) {
        let mut state = lock(&self.state);
        // Somebody who came meanwhile waits for their first look.
        let urgent = state.changed && state.next.is_none();
        if !urgent {
            state.next = Some(Instant::now() + gap);
        }
        state.changed |= again;
    }

    pub(crate) fn poke(&self) {
        lock(&self.state).poked = true;
        self.ready.notify_all();
    }

    pub(crate) fn stop(&self) {
        lock(&self.state).stopped = true;
        self.ready.notify_all();
    }

    /// Wait for something to do, for `most` at most when there is one.
    pub(crate) fn next(&self, most: Option<Duration>) -> Job {
        let end = most.map(|most| Instant::now() + most);
        let mut state = lock(&self.state);
        loop {
            if state.stopped {
                return Job::End;
            }
            if let Some(notice) = state.notices.pop_front() {
                return Job::Tell(notice);
            }
            let now = Instant::now();
            if state.changed && state.next.is_none_or(|next| next <= now) {
                // Taken back at once when there still is somebody: see `show`
                // in the keeper.
                state.watched = false;
                state.changed = false;
                state.next = Some(now);
                return Job::Show;
            }
            if std::mem::take(&mut state.poked) || end.is_some_and(|end| end <= now) {
                return Job::Look;
            }
            let next = if state.changed { state.next } else { None };
            let until = [next, end].into_iter().flatten().min();
            state = wait(&self.ready, state, until.map(|until| until.saturating_duration_since(now)));
        }
    }
}
