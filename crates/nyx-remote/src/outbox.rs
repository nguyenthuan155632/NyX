//! What waits to be sent on one connection, and the loop that sends it.
//!
//! Whoever puts something in never waits for the network. Messages are sent in
//! order, and there are only so many of them: a peer that does not take its
//! replies loses the connection. Of the workspace only the newest waits, and of
//! each pane only its newest screen, so a slow phone skips what it had no time
//! for.

use std::collections::VecDeque;
use std::io;
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::limits::{MAX_TERMS, MAX_WAITING};
use crate::seal::Sealer;
use crate::sync::{lock, wait};
use crate::term::{TermScreen, TermStatus};
use crate::views::{Due, Views};
use crate::wire;

#[derive(Default)]
pub(crate) struct Outbox {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    messages: VecDeque<Vec<u8>>,
    /// The newest workspace, until it is sent.
    newest: Option<Arc<[u8]>>,
    /// The one that was sent last.
    shown: Option<Arc<[u8]>>,
    /// The panes that are open.
    views: Views,
    /// Nothing more is taken.
    closed: bool,
}

/// What to send next.
enum Next {
    Message(Vec<u8>),
    Workspace(Arc<[u8]>),
    Term(Due),
    /// Nothing came for as long as was asked.
    Idle,
    End,
}

impl Outbox {
    /// Send `message` after what waits already. `false` when it is not taken:
    /// too much waits, or the connection ends.
    pub(crate) fn send(&self, message: Vec<u8>) -> bool {
        let mut state = lock(&self.state);
        if state.closed || state.messages.len() >= MAX_WAITING {
            return false;
        }
        state.messages.push_back(message);
        self.ready.notify_all();
        true
    }

    /// Show `workspace`, in place of one that still waits. Nothing is sent
    /// when it is what the phone has already.
    pub(crate) fn show(&self, workspace: &Arc<[u8]>) {
        let mut state = lock(&self.state);
        if !state.closed {
            state.newest = (state.shown.as_ref() != Some(workspace)).then(|| workspace.clone());
            self.ready.notify_all();
        }
    }

    /// Send the next workspace even when the phone has it already.
    pub(crate) fn show_again(&self) {
        lock(&self.state).shown = None;
    }

    /// Whether one more pane may be open, or `pane` is already.
    pub(crate) fn has_room(&self, pane: u64) -> bool {
        let state = lock(&self.state);
        state.views.has(pane) || state.views.len() < MAX_TERMS
    }

    /// Send `reply`, which has `screen` in it, and from then on what is shown
    /// of `pane` after it. As with [`send`](Self::send), `false` when it is
    /// not taken.
    pub(crate) fn open_term(&self, reply: Vec<u8>, pane: u64, screen: Arc<TermScreen>) -> bool {
        let mut state = lock(&self.state);
        if state.closed || state.messages.len() >= MAX_WAITING {
            return false;
        }
        state.messages.push_back(reply);
        state.views.begin(pane, screen);
        self.ready.notify_all();
        true
    }

    /// Send nothing more of `pane`.
    pub(crate) fn close_term(&self, pane: u64) {
        lock(&self.state).views.close(pane);
    }

    /// Show `screen` in the view `number`, which is the revision of the screen
    /// it was opened with. One that is closed takes nothing.
    pub(crate) fn show_term(&self, number: u64, screen: &Arc<TermScreen>) {
        lock(&self.state).views.show(number, screen);
        self.ready.notify_all();
    }

    /// Say why the view `number` ends, after its last screen.
    pub(crate) fn end_term(&self, number: u64, status: TermStatus) {
        lock(&self.state).views.end(number, status);
        self.ready.notify_all();
    }

    /// Take nothing more, and end once the messages that wait are sent.
    pub(crate) fn finish(&self) {
        self.close(false);
    }

    /// End now, and drop what waits.
    pub(crate) fn abandon(&self) {
        self.close(true);
    }

    fn close(&self, drop: bool) {
        let mut state = lock(&self.state);
        state.closed = true;
        state.newest = None;
        state.views.clear();
        if drop {
            state.messages.clear();
        }
        self.ready.notify_all();
    }

    fn next(&self, idle: Option<Duration>) -> Next {
        let mut state = lock(&self.state);
        let mut waited = false;
        loop {
            if let Some(message) = state.messages.pop_front() {
                return Next::Message(message);
            }
            if let Some(workspace) = state.newest.take() {
                state.shown = Some(workspace.clone());
                return Next::Workspace(workspace);
            }
            if let Some(due) = state.views.next() {
                return Next::Term(due);
            }
            if state.closed {
                return Next::End;
            }
            if waited && idle.is_some() {
                return Next::Idle;
            }
            // Woken for nothing, it says so a little early, which is harmless.
            state = wait(&self.ready, state, idle);
            waited = true;
        }
    }

    /// Send what comes until there is an end to it. With `idle`, whenever
    /// nothing was sent for that long, what its function gives.
    pub(crate) fn run(&self, stream: &TcpStream, sealer: &mut Sealer, patience: Duration, idle: Option<(Duration, &dyn Fn() -> Vec<u8>)>) -> io::Result<()> {
        stream.set_write_timeout(Some(patience))?;
        let mut to = stream;
        loop {
            match self.next(idle.map(|(time, _)| time)) {
                Next::Message(message) => sealer.send(&mut to, &message)?,
                Next::Workspace(workspace) => sealer.send(&mut to, &workspace)?,
                // What changed is found out here, with no lock held.
                Next::Term(due) => sealer.send(&mut to, &wire::bytes(&due.message()))?,
                Next::Idle => sealer.send(&mut to, &idle.map(|(_, message)| message()).unwrap_or_default())?,
                Next::End => return Ok(()),
            }
        }
    }
}
