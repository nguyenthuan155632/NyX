//! The connections there are, who is at the other end of each, and how they
//! are closed from outside.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};

use crate::id::DeviceId;
use crate::limits::{MAX_PEERS, MAX_PER_DEVICE, MAX_STRANGERS};
use crate::outbox::Outbox;
use crate::sync::lock;

/// The number of a connection. None is given twice, and later ones are higher.
pub(crate) type PeerId = u64;

#[derive(Default)]
pub(crate) struct Peers {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next: PeerId,
    stopped: bool,
    live: BTreeMap<PeerId, Peer>,
}

struct Peer {
    stream: Arc<TcpStream>,
    /// Who it is, once it proved it.
    known: Option<Known>,
}

struct Known {
    device: DeviceId,
    outbox: Arc<Outbox>,
    watches: bool,
}

impl Peer {
    fn is(&self, device: &DeviceId) -> bool {
        self.known.as_ref().is_some_and(|known| known.device == *device)
    }

    /// Its threads notice and end; nobody waits for them here.
    fn cut(&self) {
        if let Some(known) = &self.known {
            known.outbox.abandon();
        }
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

impl Peers {
    /// Take in a connection, unless there are too many or the server stopped.
    pub(crate) fn enter(&self, stream: &Arc<TcpStream>) -> Option<PeerId> {
        let mut state = lock(&self.state);
        let strangers = state.live.values().filter(|peer| peer.known.is_none()).count();
        if state.stopped || state.live.len() >= MAX_PEERS || strangers >= MAX_STRANGERS {
            return None;
        }
        state.next += 1;
        let id = state.next;
        state.live.insert(id, Peer { stream: stream.clone(), known: None });
        Some(id)
    }

    /// The peer `id` is `device`. Its oldest connection goes when it has too
    /// many. `false` when the server stopped.
    pub(crate) fn know(&self, id: PeerId, device: DeviceId, outbox: Arc<Outbox>) -> bool {
        let mut state = lock(&self.state);
        if state.stopped {
            return false;
        }
        let Some(peer) = state.live.get_mut(&id) else { return false };
        peer.known = Some(Known { device, outbox, watches: false });
        let theirs: Vec<PeerId> = state.live.iter().filter(|(_, peer)| peer.is(&device)).map(|(id, _)| *id).collect();
        for old in theirs.iter().take(theirs.len().saturating_sub(MAX_PER_DEVICE)) {
            state.live[old].cut();
        }
        true
    }

    /// The peer `id` wants to see the workspace. Whether it did not before.
    pub(crate) fn watch(&self, id: PeerId) -> bool {
        let mut state = lock(&self.state);
        let known = state.live.get_mut(&id).and_then(|peer| peer.known.as_mut());
        known.is_some_and(|known| !std::mem::replace(&mut known.watches, true))
    }

    pub(crate) fn watchers(&self) -> Vec<Arc<Outbox>> {
        let state = lock(&self.state);
        state.live.values().filter_map(|peer| peer.known.as_ref()).filter(|known| known.watches).map(|known| known.outbox.clone()).collect()
    }

    pub(crate) fn connected(&self) -> BTreeSet<DeviceId> {
        lock(&self.state).live.values().filter_map(|peer| Some(peer.known.as_ref()?.device)).collect()
    }

    /// Whose connection `id` is.
    pub(crate) fn device(&self, id: PeerId) -> Option<DeviceId> {
        Some(lock(&self.state).live.get(&id)?.known.as_ref()?.device)
    }

    /// The connection `id` ended. The device it was of, when that was known.
    pub(crate) fn leave(&self, id: PeerId) -> Option<DeviceId> {
        let peer = lock(&self.state).live.remove(&id)?;
        peer.cut();
        peer.known.map(|known| known.device)
    }

    /// Close every connection of `device` but `except`.
    pub(crate) fn cut(&self, device: &DeviceId, except: Option<PeerId>) {
        let state = lock(&self.state);
        state.live.iter().filter(|(id, peer)| Some(**id) != except && peer.is(device)).for_each(|(_, peer)| peer.cut());
    }

    /// Close every connection and take no more. `false` when that was done
    /// before.
    pub(crate) fn stop(&self) -> bool {
        let mut state = lock(&self.state);
        state.live.values().for_each(Peer::cut);
        !std::mem::replace(&mut state.stopped, true)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        lock(&self.state).live.len()
    }

    pub(crate) fn stopped(&self) -> bool {
        lock(&self.state).stopped
    }
}
