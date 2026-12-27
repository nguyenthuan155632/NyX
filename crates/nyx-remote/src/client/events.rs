//! What the Mac sent on its own and the app has not taken yet.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::model::Workspace;
use crate::sync::{lock, wait};

/// Something that happened in a session. As JSON,
/// `{"t":"workspace","workspace":{…}}` or `{"t":"closed","reason":"…"}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Event {
    /// What there is on the Mac now.
    Workspace { workspace: Workspace },
    /// The session is over.
    Closed { reason: String },
}

#[derive(Default)]
pub(crate) struct Events {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Event>,
    /// Why there will be no more.
    closed: Option<String>,
}

impl Events {
    /// Add the newest workspace, in place of one that was not taken yet.
    pub(crate) fn show(&self, workspace: Workspace) {
        let mut state = lock(&self.state);
        state.waiting.retain(|event| !matches!(event, Event::Workspace { .. }));
        state.waiting.push_back(Event::Workspace { workspace });
        self.ready.notify_all();
    }

    /// Nothing comes any more. The first reason counts.
    pub(crate) fn close(&self, reason: &str) {
        lock(&self.state).closed.get_or_insert_with(|| reason.into());
        self.ready.notify_all();
    }

    /// The next event, `None` when none came in `time`. Once the rest is taken,
    /// a session that is over says so every time.
    pub(crate) fn next(&self, time: Duration) -> Option<Event> {
        let until = Instant::now().checked_add(time);
        let mut state = lock(&self.state);
        loop {
            if let Some(event) = state.waiting.pop_front() {
                return Some(event);
            }
            if let Some(reason) = &state.closed {
                return Some(Event::Closed { reason: reason.clone() });
            }
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return None;
            }
            state = wait(&self.ready, state, left);
        }
    }
}
