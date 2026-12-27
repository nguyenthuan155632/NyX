//! Which panes the phones have open, and which of them changed. Whoever says
//! that one changed only leaves a word here, and not even that when no phone
//! has it open.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::peers::PeerId;
use crate::outbox::Outbox;
use crate::sync::{lock, wait};
use crate::term::TermStatus;

#[derive(Default)]
pub(crate) struct Terms {
    state: Mutex<State>,
    ready: Condvar,
    /// How many panes are open, to know without the lock that none is.
    open: AtomicUsize,
    revisions: AtomicU64,
}

#[derive(Default)]
struct State {
    panes: BTreeMap<u64, Pane>,
    stopped: bool,
}

/// A pane that at least one phone has open.
struct Pane {
    viewers: Vec<Viewer>,
    /// It may look different since the host was asked.
    changed: bool,
    /// When the host may be asked next.
    next: Instant,
    /// Why it is over.
    ended: Option<TermStatus>,
}

/// A phone that has a pane open.
#[derive(Clone)]
pub(crate) struct Viewer {
    pub peer: PeerId,
    /// Which of the views of its outbox it is.
    pub number: u64,
    pub outbox: Arc<Outbox>,
}

/// What to do next.
pub(crate) enum Job {
    /// Ask for the screen of `pane` and show it.
    Look { pane: u64, viewers: Vec<Viewer> },
    /// `pane` is over and forgotten here. With `changed`, it had more to show.
    End { pane: u64, viewers: Vec<Viewer>, status: TermStatus, changed: bool },
    Stop,
}

impl Terms {
    /// A number for a screen, higher than all before.
    pub(crate) fn revision(&self) -> u64 {
        self.revisions.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Change what is open, and count it.
    fn change(&self, with: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        with(&mut state);
        state.panes.retain(|_, pane| !pane.viewers.is_empty());
        self.open.store(state.panes.len(), Ordering::SeqCst);
        self.ready.notify_all();
    }

    /// Look at `pane` for `viewer`, in place of what that phone had of it. It
    /// has a screen already, and what changed since is found by looking again.
    pub(crate) fn open(&self, pane: u64, viewer: Viewer) {
        self.change(|state| {
            let entry = state.panes.entry(pane).or_insert_with(|| Pane { viewers: Vec::new(), changed: true, next: Instant::now(), ended: None });
            entry.viewers.retain(|other| other.peer != viewer.peer);
            entry.viewers.push(viewer);
            entry.changed = true;
        });
    }

    pub(crate) fn close(&self, pane: u64, peer: PeerId) {
        self.change(|state| {
            if let Some(entry) = state.panes.get_mut(&pane) {
                entry.viewers.retain(|viewer| viewer.peer != peer);
            }
        });
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        self.change(|state| state.panes.values_mut().for_each(|pane| pane.viewers.retain(|viewer| viewer.peer != peer)));
    }

    /// These `viewers` see no more of `pane`. Who opened it since still does.
    pub(crate) fn drop_viewers(&self, pane: u64, viewers: &[Viewer]) {
        self.change(|state| {
            if let Some(entry) = state.panes.get_mut(&pane) {
                entry.viewers.retain(|viewer| viewers.iter().all(|gone| gone.number != viewer.number));
            }
        });
    }

    /// `pane`, when somebody has it open.
    fn with_pane(&self, pane: u64, with: impl FnOnce(&mut Pane) -> bool) {
        if self.open.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut state = lock(&self.state);
        if state.panes.get_mut(&pane).is_some_and(with) {
            self.ready.notify_all();
        }
    }

    pub(crate) fn changed(&self, pane: u64) {
        // One that is known to have changed wakes nobody again.
        self.with_pane(pane, |pane| !std::mem::replace(&mut pane.changed, true));
    }

    pub(crate) fn gone(&self, pane: u64, status: TermStatus) {
        self.with_pane(pane, |pane| {
            pane.ended = Some(status);
            true
        });
    }

    pub(crate) fn stop(&self) {
        self.change(|state| {
            state.stopped = true;
            state.panes.clear();
        });
    }

    /// Wait for something to do. A pane comes up once in `frame` at most, and
    /// of several the one that waited longest.
    pub(crate) fn next(&self, frame: Duration) -> Job {
        let mut state = lock(&self.state);
        loop {
            if state.stopped {
                return Job::Stop;
            }
            let ended = state.panes.iter_mut().find_map(|(id, pane)| Some((*id, pane.ended.take()?)));
            if let Some((id, status)) = ended {
                let pane = state.panes.remove(&id);
                self.open.store(state.panes.len(), Ordering::SeqCst);
                let (viewers, changed) = pane.map(|pane| (pane.viewers, pane.changed)).unwrap_or_default();
                return Job::End { pane: id, viewers, status, changed };
            }
            let now = Instant::now();
            let first = state.panes.iter_mut().filter(|(_, pane)| pane.changed).min_by_key(|(_, pane)| pane.next);
            let left = match first {
                Some((id, pane)) if pane.next <= now => {
                    // Before the host is asked: a change from here on may not
                    // be in what it says, and has to count.
                    pane.changed = false;
                    pane.next = now + frame;
                    return Job::Look { pane: *id, viewers: pane.viewers.clone() };
                }
                Some((_, pane)) => Some(pane.next - now),
                None => None,
            };
            state = wait(&self.ready, state, left);
        }
    }
}
