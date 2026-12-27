//! The conversations that the app has open. The Mac sends what changed, and
//! this puts it together, so that the app only sees whole views.

use std::collections::HashMap;

use serde::Deserialize;

use crate::agent::AgentView;
use crate::agent_news::AgentNews;
use crate::wire::Reply;

#[derive(Default)]
pub(crate) struct Agents {
    /// Without a view until the first one came.
    panes: HashMap<u64, Option<AgentView>>,
    /// The requests to open one that have no reply yet, and of which pane.
    asked: HashMap<u64, u64>,
}

impl Agents {
    /// The app opens the conversation of `pane` with the request `id`.
    pub(crate) fn open(&mut self, id: u64, pane: u64) {
        self.panes.entry(pane).or_default();
        self.asked.insert(id, pane);
    }

    /// What still comes of `pane` is passed over.
    pub(crate) fn close(&mut self, pane: u64) {
        self.panes.remove(&pane);
    }

    /// The request `id` was not sent.
    pub(crate) fn unsent(&mut self, id: u64) {
        if let Some(pane) = self.asked.remove(&id) {
            self.forget_empty(pane);
        }
    }

    /// One that could not be opened is not open.
    fn forget_empty(&mut self, pane: u64) {
        if self.panes.get(&pane).is_some_and(Option::is_none) && !self.asked.values().any(|asked| *asked == pane) {
            self.panes.remove(&pane);
        }
    }

    /// The reply to the request `id` came. When it opened a pane, that and
    /// what it has.
    pub(crate) fn reply(&mut self, id: u64, reply: &Reply) -> Option<(u64, AgentView)> {
        let pane = self.asked.remove(&id)?;
        // Closed in the meantime, when there is none.
        let held = self.panes.get_mut(&pane)?;
        // Whoever waits for the reply is told of an error by that.
        *held = reply.result.as_ref().filter(|_| reply.ok).and_then(|result| AgentView::deserialize(result).ok());
        let view = held.clone();
        self.forget_empty(pane);
        Some((pane, view?))
    }

    /// The Mac sent `news` of `pane`. What it has now, and whether nothing of
    /// what it had before counts any more.
    pub(crate) fn news(&mut self, pane: u64, news: AgentNews) -> Option<(AgentView, bool)> {
        // What comes before the reply that opens it is of an earlier time.
        let view = self.panes.get_mut(&pane)?.as_mut()?;
        let reset = news.reset;
        news.apply(view);
        Some((view.clone(), reset))
    }
}
