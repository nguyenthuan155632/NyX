//! The newest part of a conversation, and what changed in it from one moment
//! to the next.
//!
//! The Mac keeps the items that a phone has in a [`Window`]. A [`Moment`] of it
//! costs little, as those that did not change are shared. What a phone is sent
//! is found out from the moment it was sent last to the newest, so it can skip
//! any number between them.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};

use crate::agent::{AgentAsk, AgentChange, AgentInfo, AgentItem, AgentStatus, AgentView, is_false};
use crate::clip;
use crate::latest::Snapshot;
use crate::limits::{MAX_AGENT_BYTES, MAX_AGENT_ITEMS};

/// The newest items of a conversation, as many as are sent at once.
#[derive(Default)]
pub(crate) struct Window {
    status: AgentStatus,
    ask: Option<AgentAsk>,
    info: Option<AgentInfo>,
    agents_running: u32,
    /// Each with how many bytes it is written as.
    items: VecDeque<(Arc<AgentItem>, usize)>,
    bytes: usize,
    /// The ids of those that made room. One that changes later is not new.
    gone: HashSet<String>,
}

/// A window at one moment.
#[derive(Debug)]
pub(crate) struct Moment {
    /// Higher for a later one.
    pub revision: u64,
    /// Another one when the pane had another conversation in between.
    pub conversation: u64,
    status: AgentStatus,
    ask: Option<AgentAsk>,
    info: Option<AgentInfo>,
    agents_running: u32,
    items: Vec<Arc<AgentItem>>,
}

/// How a phone gets from one moment to a later one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AgentNews {
    /// Nothing of the items from before is left.
    #[serde(skip_serializing_if = "is_false")]
    pub reset: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<AgentStatus>,
    /// `null` when nothing is asked any more.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub ask: Option<Option<AgentAsk>>,
    /// All of it, or `null` when nothing is known any more.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "given")]
    pub info: Option<Option<AgentInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents_running: Option<u32>,
    /// How many of the oldest items are not in the window any more.
    #[serde(skip_serializing_if = "is_zero")]
    pub drop: usize,
    /// Those that are different, in the place of the ones with their ids, and
    /// after all others those that are new.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<AgentItem>,
}

/// What is there, also when it is `null`.
fn given<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl Window {
    pub(crate) fn new(view: AgentView) -> Self {
        let mut window = Self::default();
        window.apply(AgentChange { status: Some(view.status), ask: Some(view.ask), info: Some(view.info), agents_running: Some(view.agents_running), upserts: view.items, reset: true });
        window
    }

    pub(crate) fn apply(&mut self, change: AgentChange) {
        if change.reset {
            self.items.clear();
            self.gone.clear();
            self.bytes = 0;
        }
        if let Some(status) = change.status {
            self.status = status.tidy();
        }
        if let Some(ask) = change.ask {
            self.ask = ask.and_then(AgentAsk::tidy);
        }
        if let Some(info) = change.info {
            self.info = info.map(AgentInfo::tidy);
        }
        self.agents_running = change.agents_running.unwrap_or(self.agents_running);
        change.upserts.into_iter().filter_map(AgentItem::tidy).for_each(|item| self.put(item));
    }

    fn put(&mut self, item: AgentItem) {
        // It is most often one of the last.
        let place = self.items.iter().rposition(|(old, _)| old.id() == item.id());
        if place.is_none() && self.gone.contains(item.id()) {
            return;
        }
        let size = clip::size(&item) + 1;
        let item = Arc::new(item);
        self.bytes += size;
        match place {
            Some(place) => self.bytes -= std::mem::replace(&mut self.items[place], (item, size)).1,
            None => self.items.push_back((item, size)),
        }
        while self.items.len() > MAX_AGENT_ITEMS || self.bytes > MAX_AGENT_BYTES {
            let Some((old, size)) = self.items.pop_front() else { break };
            self.bytes -= size;
            self.gone.insert(old.id().into());
        }
    }

    pub(crate) fn moment(&self, revision: u64, conversation: u64) -> Moment {
        let items = self.items.iter().map(|(item, _)| item.clone()).collect();
        Moment { revision, conversation, status: self.status.clone(), ask: self.ask.clone(), info: self.info.clone(), agents_running: self.agents_running, items }
    }
}

impl Moment {
    /// All of it, as the reply to a phone that opens the conversation.
    pub(crate) fn view(&self) -> AgentView {
        AgentView { status: self.status.clone(), items: self.items.iter().map(|item| (**item).clone()).collect(), ask: self.ask.clone(), info: self.info.clone(), agents_running: self.agents_running }
    }
}

impl Snapshot for Moment {
    fn revision(&self) -> u64 {
        self.revision
    }

    fn looks_like(&self, other: &Self) -> bool {
        (self.conversation, &self.status, &self.ask, &self.info, self.agents_running) == (other.conversation, &other.status, &other.ask, &other.info, other.agents_running) && self.items == other.items
    }
}

/// How many of the first items of `old` are gone in `new`, when the rest of
/// them are the first of `new`.
fn dropped(old: &Moment, new: &Moment) -> Option<usize> {
    if old.conversation != new.conversation {
        return None;
    }
    if old.items.is_empty() {
        return Some(0);
    }
    let first = new.items.first()?;
    let drop = old.items.iter().position(|item| item.id() == first.id())?;
    let left = &old.items[drop..];
    (left.len() <= new.items.len() && left.iter().zip(&new.items).all(|(old, new)| old.id() == new.id())).then_some(drop)
}

/// What to send to a phone that has `old`, for it to have `new`.
pub(crate) fn news(old: &Moment, new: &Moment) -> AgentNews {
    let drop = dropped(old, new);
    let had = |place: usize| drop.and_then(|drop| old.items.get(drop + place));
    let differs = |(place, item): &(usize, &Arc<AgentItem>)| had(*place) != Some(*item);
    AgentNews {
        reset: drop.is_none(),
        status: (old.status != new.status).then(|| new.status.clone()),
        ask: (old.ask != new.ask).then(|| new.ask.clone()),
        info: (old.info != new.info).then(|| new.info.clone()),
        agents_running: (old.agents_running != new.agents_running).then_some(new.agents_running),
        drop: drop.unwrap_or_default(),
        items: new.items.iter().enumerate().filter(differs).map(|(_, item)| (**item).clone()).collect(),
    }
}

impl AgentNews {
    /// Make `view` the one after it.
    pub(crate) fn apply(self, view: &mut AgentView) {
        if self.reset {
            view.items.clear();
        }
        if let Some(status) = self.status {
            view.status = status;
        }
        if let Some(ask) = self.ask {
            view.ask = ask;
        }
        if let Some(info) = self.info {
            view.info = info;
        }
        view.agents_running = self.agents_running.unwrap_or(view.agents_running);
        view.items.drain(..self.drop.min(view.items.len()));
        for item in self.items {
            match view.items.iter().rposition(|old| old.id() == item.id()) {
                Some(place) => view.items[place] = item,
                None => view.items.push(item),
            }
        }
        // However much comes, no more is kept than the Mac says there is.
        let over = view.items.len().saturating_sub(MAX_AGENT_ITEMS);
        view.items.drain(..over);
    }
}
