//! The conversations that the phones have open, as the host said they are. The
//! host says what changes, and each phone is left the newest of it. What is new
//! to a phone is found out on that phone's own thread.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::peers::PeerId;
use crate::agent::{AgentChange, AgentView};
use crate::agent_news::{Moment, Window};
use crate::outbox::Outbox;
use crate::sync::lock;
use crate::whose::Whose;

/// Most changes that are kept while the host reads a conversation.
const MAX_CHANGES: usize = 256;

#[derive(Default)]
pub(crate) struct Agents {
    panes: Mutex<BTreeMap<Whose, Pane>>,
    /// How many there are, to know without the lock that there is none.
    open: AtomicUsize,
    /// How many moments there were.
    revisions: AtomicU64,
}

/// A conversation that at least one phone has open, or is about to.
#[derive(Default)]
struct Pane {
    window: Window,
    newest: Option<Arc<Moment>>,
    /// How many other conversations the pane had before.
    conversation: u64,
    viewers: Vec<(PeerId, Arc<Outbox>)>,
    opening: Vec<Opening>,
}

/// The host reads a conversation for `peer`, and this is what it said of it
/// meanwhile. It may not be in what is read.
struct Opening {
    peer: PeerId,
    changes: Vec<AgentChange>,
    /// There were more than are kept.
    lost: bool,
}

impl Agents {
    fn change<T>(&self, with: impl FnOnce(&mut BTreeMap<Whose, Pane>) -> T) -> T {
        let mut panes = lock(&self.panes);
        let result = with(&mut panes);
        panes.retain(|_, pane| !pane.viewers.is_empty() || !pane.opening.is_empty());
        self.open.store(panes.len(), Ordering::SeqCst);
        result
    }

    fn revision(&self) -> u64 {
        self.revisions.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The host is about to be asked for `whose`.
    pub(crate) fn prepare(&self, whose: &Whose, peer: PeerId) {
        self.change(|panes| {
            let opening = &mut panes.entry(whose.clone()).or_default().opening;
            opening.retain(|opening| opening.peer != peer);
            opening.push(Opening { peer, changes: Vec::new(), lost: false });
        });
    }

    /// The host said that `whose` has `view`. `None` when it has to be asked
    /// again. Until [`begin`](Self::begin) nothing reaches the phone.
    pub(crate) fn open(&self, whose: &Whose, peer: PeerId, outbox: &Arc<Outbox>, view: AgentView) -> Option<Arc<Moment>> {
        let (moment, others) = self.change(|panes| {
            let pane = panes.get_mut(whose)?;
            let place = pane.opening.iter().position(|opening| opening.peer == peer)?;
            let opening = pane.opening.remove(place);
            if opening.lost {
                return None;
            }
            // For all who have it open: it is what the host says.
            pane.window = Window::new(view);
            opening.changes.into_iter().for_each(|change| pane.window.apply(change));
            let others = pane.viewers.iter().filter(|(other, _)| *other != peer).map(|(_, outbox)| outbox.clone()).collect::<Vec<_>>();
            pane.viewers.retain(|(other, _)| *other != peer);
            pane.viewers.push((peer, outbox.clone()));
            Some((pane.moment(self.revision()), others))
        })?;
        others.iter().for_each(|outbox| outbox.show_agent(whose, &moment));
        Some(moment)
    }

    /// The reply with the conversation is on its way to `peer`. Show it what
    /// changed since, and from now on.
    pub(crate) fn begin(&self, whose: &Whose, peer: PeerId) {
        let newest = lock(&self.panes).get(whose).and_then(|pane| {
            let (_, outbox) = pane.viewers.iter().find(|(other, _)| *other == peer)?;
            Some((outbox.clone(), pane.newest.clone()?))
        });
        if let Some((outbox, moment)) = newest {
            outbox.show_agent(whose, &moment);
        }
    }

    pub(crate) fn close(&self, whose: &Whose, peer: PeerId) {
        self.change(|panes| panes.get_mut(whose).into_iter().for_each(|pane| pane.leave(peer)));
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        self.change(|panes| panes.values_mut().for_each(|pane| pane.leave(peer)));
    }

    pub(crate) fn is_open(&self, whose: &Whose) -> bool {
        lock(&self.panes).contains_key(whose)
    }

    pub(crate) fn changed(&self, whose: &Whose, change: AgentChange) {
        if self.open.load(Ordering::SeqCst) == 0 {
            return;
        }
        let shown = lock(&self.panes).get_mut(whose).map(|pane| {
            pane.conversation += u64::from(change.reset);
            for opening in &mut pane.opening {
                opening.lost |= opening.changes.len() >= MAX_CHANGES;
                if opening.lost {
                    opening.changes.clear();
                } else {
                    opening.changes.push(change.clone());
                }
            }
            if pane.viewers.is_empty() {
                return None;
            }
            pane.window.apply(change);
            Some((pane.moment(self.revision()), pane.viewers.clone()))
        });
        // Two at once may come here in the wrong order. Whoever is late is
        // passed over, by its revision.
        if let Some((moment, viewers)) = shown.flatten() {
            viewers.iter().for_each(|(_, outbox)| outbox.show_agent(whose, &moment));
        }
    }
}

impl Pane {
    fn moment(&mut self, revision: u64) -> Arc<Moment> {
        let moment = Arc::new(self.window.moment(revision, self.conversation));
        self.newest = Some(moment.clone());
        moment
    }

    fn leave(&mut self, peer: PeerId) {
        self.viewers.retain(|(other, _)| *other != peer);
        self.opening.retain(|opening| opening.peer != peer);
    }
}
