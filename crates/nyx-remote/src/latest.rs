//! What one phone watches, and what of it still has to be sent.
//!
//! Of each there is what was sent last and, at most, the one to send next. So
//! nothing piles up for a phone that falls behind: it skips what it had no time
//! for, and what it gets follows what it has.

use std::collections::VecDeque;
use std::sync::Arc;

/// Something at one moment.
pub(crate) trait Snapshot {
    /// Higher for a later one of the same.
    fn revision(&self) -> u64;
    /// Whether a phone that has `other` has nothing to learn from this.
    fn looks_like(&self, other: &Self) -> bool;
}

pub(crate) struct Latest<K, S> {
    /// The one whose turn it is comes first.
    open: VecDeque<Entry<K, S>>,
}

struct Entry<K, S> {
    key: K,
    /// The revision of the newest there was, also of one that was not worth
    /// sending. What was found out before it comes too late.
    newest: u64,
    sent: Option<Arc<S>>,
    next: Option<Arc<S>>,
}

/// Something to send, and what the phone has of it.
pub(crate) struct Due<K, S> {
    pub key: K,
    pub from: Option<Arc<S>>,
    pub to: Arc<S>,
}

impl<K, S> Default for Latest<K, S> {
    fn default() -> Self {
        Self { open: VecDeque::new() }
    }
}

impl<K: Clone + PartialEq, S: Snapshot> Latest<K, S> {
    pub(crate) fn has_room(&self, key: &K, most: usize) -> bool {
        self.open.len() < most || self.open.iter().any(|entry| entry.key == *key)
    }

    /// The same, when only those that are `such` count.
    pub(crate) fn has_room_among(&self, key: &K, most: usize, such: impl Fn(&K) -> bool) -> bool {
        self.open.iter().filter(|entry| such(&entry.key)).count() < most || self.open.iter().any(|entry| entry.key == *key)
    }

    /// The phone is sent `sent` in a reply now, in place of what it had.
    pub(crate) fn begin(&mut self, key: K, sent: Arc<S>) {
        self.close(&key);
        self.open.push_back(Entry { key, newest: sent.revision(), sent: Some(sent), next: None });
    }

    /// The phone is to be sent `first`, whatever it had.
    pub(crate) fn begin_with(&mut self, key: K, first: Arc<S>) {
        self.close(&key);
        self.open.push_back(Entry { key, newest: first.revision(), sent: None, next: Some(first) });
    }

    /// The phone is to be sent the first there is after `revision`, whatever it
    /// had.
    pub(crate) fn expect(&mut self, key: K, revision: u64) {
        self.close(&key);
        self.open.push_back(Entry { key, newest: revision, sent: None, next: None });
    }

    pub(crate) fn close(&mut self, key: &K) {
        self.open.retain(|entry| entry.key != *key);
    }

    pub(crate) fn clear(&mut self) {
        self.open.clear();
    }

    /// Show `snapshot`, in place of one that still waits. Nothing is sent when
    /// the phone has the same already, or does not watch it.
    pub(crate) fn show(&mut self, key: &K, snapshot: &Arc<S>) {
        if let Some(entry) = self.open.iter_mut().find(|entry| entry.key == *key && entry.newest < snapshot.revision()) {
            entry.newest = snapshot.revision();
            let same = entry.sent.as_ref().is_some_and(|sent| snapshot.looks_like(sent));
            entry.next = (!same).then(|| snapshot.clone());
        }
    }

    /// What to send next. It counts as sent.
    pub(crate) fn next(&mut self) -> Option<Due<K, S>> {
        let turn = self.open.iter().position(|entry| entry.next.is_some())?;
        let mut entry = self.open.remove(turn)?;
        let to = entry.next.take()?;
        let from = entry.sent.replace(to.clone());
        let key = entry.key.clone();
        self.open.push_back(entry);
        Some(Due { key, from, to })
    }
}
