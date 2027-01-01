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
    whole: Kept,
    /// The same without notes, for the phones that do not know them. It has as many
    /// items as the other, so it goes back further.
    plain: Kept,
    /// How many other conversations the pane had before.
    conversation: u64,
    viewers: Vec<(PeerId, Arc<Outbox>)>,
    opening: Vec<Opening>,
}

#[derive(Default)]
struct Kept {
    window: Window,
    newest: Option<Arc<Moment>>,
}

/// One moment of both.
struct Moments {
    whole: Arc<Moment>,
    plain: Arc<Moment>,
}

impl Moments {
    fn of(&self, outbox: &Outbox) -> &Arc<Moment> {
        if outbox.knows_notes() { &self.whole } else { &self.plain }
    }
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
        let (moments, others) = self.change(|panes| {
            let pane = panes.get_mut(whose)?;
            let place = pane.opening.iter().position(|opening| opening.peer == peer)?;
            let opening = pane.opening.remove(place);
            if opening.lost {
                return None;
            }
            // For all who have it open: it is what the host says.
            pane.plain.window = Window::new(view.clone().plain());
            pane.whole.window = Window::new(view);
            opening.changes.into_iter().for_each(|change| pane.apply(change));
            let others = pane.viewers.iter().filter(|(other, _)| *other != peer).map(|(_, outbox)| outbox.clone()).collect::<Vec<_>>();
            pane.viewers.retain(|(other, _)| *other != peer);
            pane.viewers.push((peer, outbox.clone()));
            Some((pane.moments(self.revision()), others))
        })?;
        others.iter().for_each(|outbox| outbox.show_agent(whose, moments.of(outbox)));
        Some(moments.of(outbox).clone())
    }

    /// The reply with the conversation is on its way to `peer`. Show it what
    /// changed since, and from now on.
    pub(crate) fn begin(&self, whose: &Whose, peer: PeerId) {
        let newest = lock(&self.panes).get(whose).and_then(|pane| {
            let (_, outbox) = pane.viewers.iter().find(|(other, _)| *other == peer)?;
            Some((outbox.clone(), pane.of(outbox).newest.clone()?))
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
            pane.apply(change);
            Some((pane.moments(self.revision()), pane.viewers.clone()))
        });
        // Two at once may come here in the wrong order. Whoever is late is
        // passed over, by its revision.
        if let Some((moments, viewers)) = shown.flatten() {
            viewers.iter().for_each(|(_, outbox)| outbox.show_agent(whose, moments.of(outbox)));
        }
    }
}

impl Pane {
    fn apply(&mut self, change: AgentChange) {
        self.plain.window.apply(change.clone().plain());
        self.whole.window.apply(change);
    }

    fn moments(&mut self, revision: u64) -> Moments {
        let conversation = self.conversation;
        let moment = |kept: &mut Kept| {
            let moment = Arc::new(kept.window.moment(revision, conversation));
            kept.newest = Some(moment.clone());
            moment
        };
        Moments { whole: moment(&mut self.whole), plain: moment(&mut self.plain) }
    }

    fn of(&self, outbox: &Outbox) -> &Kept {
        if outbox.knows_notes() { &self.whole } else { &self.plain }
    }

    fn leave(&mut self, peer: PeerId) {
        self.viewers.retain(|(other, _)| *other != peer);
        self.opening.retain(|opening| opening.peer != peer);
    }
}
