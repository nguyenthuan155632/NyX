//! The conversations that the app has open. The Mac sends what changed, and
//! this puts it together, so that the app only sees whole views.

use std::collections::HashMap;

use serde::Deserialize;

use crate::agent::AgentView;
use crate::agent_news::AgentNews;
use crate::whose::Whose;
use crate::wire::Reply;

#[derive(Default)]
pub(crate) struct Agents {
    /// Without a view until the first one came.
    talks: HashMap<Whose, Option<AgentView>>,
    /// The requests to open one that have no reply yet, and which one.
    asked: HashMap<u64, Whose>,
}

impl Agents {
    /// The app opens the conversation of `whose` with the request `id`.
    pub(crate) fn open(&mut self, id: u64, whose: Whose) {
        self.talks.entry(whose.clone()).or_default();
        self.asked.insert(id, whose);
    }

    /// What still comes of `whose` is passed over.
    pub(crate) fn close(&mut self, whose: &Whose) {
        self.talks.remove(whose);
    }

    /// The request `id` was not sent.
    pub(crate) fn unsent(&mut self, id: u64) {
        if let Some(whose) = self.asked.remove(&id) {
            self.forget_empty(&whose);
        }
    }

    /// One that could not be opened is not open.
    fn forget_empty(&mut self, whose: &Whose) {
        if self.talks.get(whose).is_some_and(Option::is_none) && !self.asked.values().any(|asked| asked == whose) {
            self.talks.remove(whose);
        }
    }

    /// The reply to the request `id` came. When it opened a conversation,
    /// that and what it has.
    pub(crate) fn reply(&mut self, id: u64, reply: &Reply) -> Option<(Whose, AgentView)> {
        let whose = self.asked.remove(&id)?;
        // Closed in the meantime, when there is none.
        let held = self.talks.get_mut(&whose)?;
        // Whoever waits for the reply is told of an error by that.
        *held = reply.result.as_ref().filter(|_| reply.ok).and_then(|result| AgentView::deserialize(result).ok());
        let view = held.clone();
        self.forget_empty(&whose);
        Some((whose, view?))
    }

    /// The Mac sent `news` of `whose`. What it has now, and whether nothing of
    /// what it had before counts any more.
    pub(crate) fn news(&mut self, whose: &Whose, news: AgentNews) -> Option<(AgentView, bool)> {
        // What comes before the reply that opens it is of an earlier time.
        let view = self.talks.get_mut(whose)?.as_mut()?;
        let reset = news.reset;
        news.apply(view);
        Some((view.clone(), reset))
    }
}
