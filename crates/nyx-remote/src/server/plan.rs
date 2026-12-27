//! Who looks at what, and when the host is asked for the next shot. It has no
//! clock and no lock: whoever calls says what time it is.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::peers::PeerId;
use crate::limits::{MAX_LOOKS, MAX_LOOKS_IN_ALL};
use crate::look::LookTarget;

/// `V` is where a shot goes.
pub(crate) struct Plan<V> {
    watches: Vec<Watch<V>>,
}

struct Watch<V> {
    peer: PeerId,
    view: V,
    target: LookTarget,
    /// The longest side of the picture that the phone wants.
    max: u32,
    every: Duration,
    /// When the host was asked for it last.
    last: Option<Instant>,
    /// When it is asked next; not before the phone has its reply.
    next: Option<Instant>,
    /// When it was seen last, and whether nothing came of it since.
    good: Option<Instant>,
    fails: bool,
}

/// What to do at some moment.
#[derive(Debug, PartialEq)]
pub(crate) enum Due<V> {
    /// Ask for a shot of `target`, for all of `views`.
    Look { target: LookTarget, max: u32, views: Vec<V> },
    /// Nothing before so much time went by.
    In(Duration),
    /// Nothing until somebody looks.
    Nothing,
}

impl<V> Default for Plan<V> {
    fn default() -> Self {
        Self { watches: Vec::new() }
    }
}

impl<V: Clone> Plan<V> {
    /// Keep a place for `peer` to look at `target`, instead of how it did so
    /// far. It begins with [`begin`](Self::begin).
    pub(crate) fn keep(&mut self, peer: PeerId, view: V, target: LookTarget, max: u32, every: Duration) -> Result<(), String> {
        let others = |of: Option<PeerId>| {
            let watches = self.watches.iter().filter(|watch| watch.target != target && of.is_none_or(|peer| watch.peer == peer));
            watches.map(|watch| watch.target).collect::<BTreeSet<_>>().len()
        };
        if others(Some(peer)) >= MAX_LOOKS {
            return Err(format!("only {MAX_LOOKS} things can be looked at at once"));
        }
        if others(None) >= MAX_LOOKS_IN_ALL {
            return Err(format!("the phones look at {MAX_LOOKS_IN_ALL} things already, and NyX shows no more at once"));
        }
        self.end(peer, &target);
        self.watches.push(Watch { peer, view, target, max, every, last: None, next: None, good: None, fails: false });
        Ok(())
    }

    pub(crate) fn begin(&mut self, peer: PeerId, target: &LookTarget, now: Instant) {
        if let Some(watch) = self.watches.iter_mut().find(|watch| watch.peer == peer && watch.target == *target) {
            watch.next = Some(now);
        }
    }

    pub(crate) fn end(&mut self, peer: PeerId, target: &LookTarget) {
        self.watches.retain(|watch| watch.peer != peer || watch.target != *target);
    }

    pub(crate) fn leave(&mut self, peer: PeerId) {
        self.watches.retain(|watch| watch.peer != peer);
    }

    pub(crate) fn clear(&mut self) {
        self.watches.clear();
    }

    /// Who looks at what `now`. One that gets nothing but errors sees nothing: so it is
    /// from `still` after its last picture, or from the first error when it had none.
    pub(crate) fn watched(&self, now: Instant, still: Duration) -> impl Iterator<Item = (PeerId, LookTarget)> + '_ {
        let sees = move |watch: &&Watch<V>| !watch.fails || watch.good.is_some_and(|at| now.saturating_duration_since(at) < still);
        self.watches.iter().filter(|watch| watch.next.is_some()).filter(sees).map(|watch| (watch.peer, watch.target))
    }

    /// What came of the shot of `target` in this size that was asked for last.
    pub(crate) fn came(&mut self, target: &LookTarget, max: u32, good: bool, now: Instant) {
        for watch in self.watches.iter_mut().filter(|watch| (&watch.target, watch.max) == (target, max) && watch.last.is_some()) {
            watch.fails = !good;
            if good {
                watch.good = Some(now);
            }
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.watches.len()
    }

    /// `target` is different now. It does not have to wait for its time, but
    /// for `least` after the last shot. Whether anybody looks at it.
    pub(crate) fn changed(&mut self, target: &LookTarget, least: Duration) -> bool {
        let mut any = false;
        for watch in self.watches.iter_mut().filter(|watch| watch.target == *target) {
            if let (Some(last), Some(next)) = (watch.last, &mut watch.next) {
                *next = (*next).min(last + least);
                any = true;
            }
        }
        any
    }

    /// What to do `now`. A shot counts as taken: what changes from here on is
    /// for the next. Of several the one that waits longest comes first.
    pub(crate) fn due(&mut self, now: Instant) -> Due<V> {
        let first = self.watches.iter().filter_map(|watch| Some((watch.next?, watch.target, watch.max))).min_by_key(|(next, ..)| *next);
        let Some((next, target, max)) = first else { return Due::Nothing };
        if next > now {
            return Due::In(next - now);
        }
        let mut views = Vec::new();
        for watch in &mut self.watches {
            if (watch.target, watch.max) == (target, max) && watch.next.is_some_and(|next| next <= now) {
                (watch.last, watch.next) = (Some(now), Some(now + watch.every));
                views.push(watch.view.clone());
            }
        }
        Due::Look { target, max, views }
    }
}
