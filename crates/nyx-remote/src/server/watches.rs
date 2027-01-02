//! What the phones watch, which of it changed, and the thread that asks the
//! host for that. As with the terminals, whoever says that something changed
//! only leaves a word here.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::looks;
use super::peers::PeerId;
use super::shared::Shared;
use crate::outbox::Outbox;
use crate::sync::{lock, wait};
use crate::topic::{Shot, Topic};

#[derive(Default)]
pub(crate) struct Watches {
    state: Mutex<State>,
    ready: Condvar,
    /// How many topics are watched, to know without the lock that none is.
    watched: AtomicUsize,
    /// How often anything changed, watched or not.
    changes: AtomicU64,
    revisions: AtomicU64,
}

#[derive(Default)]
struct State {
    topics: BTreeMap<Topic, Entry>,
    stopped: bool,
}

/// A topic that at least one phone watches.
struct Entry {
    watchers: Vec<(PeerId, Arc<Outbox>)>,
    /// It may be different since the host was asked.
    changed: bool,
    /// When the host may be asked next.
    next: Instant,
}

/// How many changes there were as the host was asked for a first look.
#[derive(Clone, Copy)]
pub(crate) struct Mark(u64);

impl Watches {
    fn change(&self, with: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        with(&mut state);
        state.topics.retain(|_, entry| !entry.watchers.is_empty());
        self.watched.store(state.topics.len(), Ordering::SeqCst);
        self.ready.notify_all();
    }

    /// To be taken before the host is asked for what a phone sees first.
    pub(crate) fn mark(&self) -> Mark {
        Mark(self.changes.load(Ordering::SeqCst))
    }

    /// A number for what the host is about to be asked.
    pub(crate) fn revision(&self) -> u64 {
        self.revisions.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Look at `topic` for `peer`, which is sent what there was at `mark`.
    pub(crate) fn begin(&self, topic: Topic, peer: PeerId, outbox: &Arc<Outbox>, mark: Mark) {
        self.change(|state| {
            let entry = state.topics.entry(topic).or_insert_with(|| Entry { watchers: Vec::new(), changed: false, next: Instant::now() });
            entry.watchers.retain(|(other, _)| *other != peer);
            entry.watchers.push((peer, outbox.clone()));
        });
        // A change from here on finds it. One before that is counted.
        if self.changes.load(Ordering::SeqCst) != mark.0 {
            self.change(|state| state.topics.values_mut().for_each(|entry| entry.changed |= entry.watchers.iter().any(|(other, _)| *other == peer)));
        }
    }

    pub(crate) fn end(&self, topic: &Topic, peer: PeerId) {
        self.change(|state| {
            if let Some(entry) = state.topics.get_mut(topic) {
                entry.watchers.retain(|(other, _)| *other != peer);
            }
        });
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        self.change(|state| state.topics.values_mut().for_each(|entry| entry.watchers.retain(|(other, _)| *other != peer)));
    }

    pub(crate) fn changed(&self, topic: &Topic) {
        self.changed_where(|other| other == topic);
    }

    /// All that are `such` may be different.
    pub(crate) fn changed_where(&self, such: impl Fn(&Topic) -> bool) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        if self.watched.load(Ordering::SeqCst) == 0 {
            return;
        }
        let mut state = lock(&self.state);
        // One that is known to have changed wakes nobody again.
        let mut fresh = false;
        for (_, entry) in state.topics.iter_mut().filter(|(topic, _)| such(topic)) {
            fresh |= !std::mem::replace(&mut entry.changed, true);
        }
        if fresh {
            self.ready.notify_all();
        }
    }

    pub(crate) fn stop(&self) {
        self.change(|state| {
            state.stopped = true;
            state.topics.clear();
        });
    }

    /// The host could not say. Ask it again after `time`.
    fn again(&self, topic: &Topic, time: Duration) {
        self.change(|state| {
            if let Some(entry) = state.topics.get_mut(topic) {
                entry.changed = true;
                entry.next = Instant::now() + time;
            }
        });
    }

    /// Wait for a topic to look at, and who watches it. Each comes up once in
    /// `gap` at most. `None` when the server stopped.
    fn next(&self, gap: Duration) -> Option<(Topic, Vec<Arc<Outbox>>)> {
        let mut state = lock(&self.state);
        loop {
            if state.stopped {
                return None;
            }
            let now = Instant::now();
            let first = state.topics.iter_mut().filter(|(_, entry)| entry.changed).min_by_key(|(_, entry)| entry.next);
            let left = match first {
                Some((topic, entry)) if entry.next <= now => {
                    // Before the host is asked: a change from here on may not
                    // be in what it says, and has to count.
                    entry.changed = false;
                    entry.next = now + gap;
                    return Some((topic.clone(), entry.watchers.iter().map(|(_, outbox)| outbox.clone()).collect()));
                }
                Some((_, entry)) => Some(entry.next - now),
                None => None,
            };
            state = wait(&self.ready, state, left);
        }
    }

    /// The thread that asks the host. Some topics take it a while, so those
    /// that have nothing to do with each other are not in one of these.
    pub(crate) fn run(&self, shared: &Shared) {
        while let Some((topic, outboxes)) = self.next(shared.timing.gap) {
            let revision = self.revision();
            // As in `pump`, it outlives a bug of the app.
            let read = catch_unwind(AssertUnwindSafe(|| looks::look(shared, &topic))).unwrap_or_else(|_| Err("NyX could not read it".into()));
            match read.or_else(|error| looks::failed(&topic, error).ok_or(())) {
                Ok(message) => {
                    let shot = Arc::new(Shot { revision, message });
                    outboxes.iter().for_each(|outbox| outbox.show_topic(&topic, &shot));
                }
                Err(()) => self.again(&topic, shared.timing.retry),
            }
        }
    }
}
