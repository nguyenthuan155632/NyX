//! The thread that asks the host for shots of what the phones look at. Nobody
//! else does on the server's own account, and it only does while somebody
//! looks. Each phone is left the newest shot, when it shows something else than
//! the one before.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::look;
use super::peers::PeerId;
use super::plan::{Due, Plan};
use super::shared::Shared;
use crate::look::LookTarget;
use crate::outbox::Outbox;
use crate::sync::{lock, wait};
use crate::topic::{Shot, Topic};
use crate::wire::FromMac;

/// So long somebody counts as looking at what one picture was sent of.
const GLANCE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(crate) struct Gaze {
    state: Mutex<State>,
    ready: Condvar,
    /// How many look, to know without the lock that nobody does.
    looking: AtomicUsize,
    revisions: AtomicU64,
}

#[derive(Default)]
struct State {
    plan: Plan<Arc<Outbox>>,
    /// The pictures that were asked for once, and when.
    glances: Vec<(PeerId, LookTarget, Instant)>,
    stopped: bool,
}

/// Ask for a shot of `target`, and show it to these.
struct Job {
    target: LookTarget,
    max: u32,
    outboxes: Vec<Arc<Outbox>>,
}

impl Gaze {
    fn change<T>(&self, with: impl FnOnce(&mut Plan<Arc<Outbox>>) -> T) -> T {
        let mut state = lock(&self.state);
        let result = with(&mut state.plan);
        self.looking.store(state.plan.len(), Ordering::SeqCst);
        self.ready.notify_all();
        result
    }

    /// A number for what the host is about to be asked.
    pub(crate) fn revision(&self) -> u64 {
        self.revisions.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) fn keep(&self, peer: PeerId, outbox: &Arc<Outbox>, target: LookTarget, max: u32, every: Duration) -> Result<(), String> {
        self.change(|plan| plan.keep(peer, outbox.clone(), target, max, every))
    }

    /// The reply is on its way, so the first shot may follow.
    pub(crate) fn begin(&self, peer: PeerId, target: &LookTarget) {
        self.change(|plan| plan.begin(peer, target, Instant::now()));
    }

    pub(crate) fn end(&self, peer: PeerId, target: &LookTarget) {
        self.change(|plan| plan.end(peer, target));
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        self.change(|plan| plan.leave(peer));
    }

    /// `peer` got one picture of `target`.
    pub(crate) fn glanced(&self, peer: PeerId, target: LookTarget) {
        let (mut state, now) = (lock(&self.state), Instant::now());
        state.glances.retain(|(who, what, at)| (*who, *what) != (peer, target) && now.duration_since(*at) < GLANCE);
        state.glances.push((peer, target, now));
    }

    /// Who looks at what, or did so a moment ago.
    pub(crate) fn seen(&self) -> Vec<(PeerId, LookTarget)> {
        let state = lock(&self.state);
        let glances = state.glances.iter().filter(|(.., at)| at.elapsed() < GLANCE).map(|(peer, target, _)| (*peer, *target));
        state.plan.watched(Instant::now(), GLANCE).chain(glances).collect()
    }

    pub(crate) fn changed(&self, target: &LookTarget, least: Duration) {
        if self.looking.load(Ordering::SeqCst) > 0 && lock(&self.state).plan.changed(target, least) {
            self.ready.notify_all();
        }
    }

    pub(crate) fn stop(&self) {
        lock(&self.state).stopped = true;
        self.change(Plan::clear);
    }

    /// Wait for something to look at. `None` when the server stopped.
    fn next(&self) -> Option<Job> {
        let mut state = lock(&self.state);
        loop {
            if state.stopped {
                return None;
            }
            let most = match state.plan.due(Instant::now()) {
                Due::Look { target, max, views } => return Some(Job { target, max, outboxes: views }),
                Due::In(time) => Some(time),
                Due::Nothing => None,
            };
            state = wait(&self.ready, state, most);
        }
    }

    pub(crate) fn run(&self, shared: &Shared) {
        while let Some(Job { target, max, outboxes }) = self.next() {
            let revision = self.revision();
            // As in `pump`, it outlives a bug of the app.
            let shot = catch_unwind(AssertUnwindSafe(|| look::take(shared, target, max))).unwrap_or_else(|_| Err("NyX could not take the picture".into()));
            lock(&self.state).plan.came(&target, max, shot.is_ok(), Instant::now());
            let message = match shot {
                Ok(shot) => FromMac::Look { target, shot },
                Err(error) => FromMac::LookFailed { target, error },
            };
            let shot = Arc::new(Shot { revision, message });
            outboxes.iter().for_each(|outbox| outbox.show_topic(&Topic::Look(target), &shot));
        }
    }
}
