//! What happens on the threads of a session: taking what the Mac sends, and
//! sending what waits.

use std::net::Shutdown;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::error::lost;
use super::events::Event;
use super::held::{Held, Outcome};
use super::session::Inner;
use crate::agent_news::AgentNews;
use crate::incoming::Incoming;
use crate::request::Request;
use crate::seal::Sealer;
use crate::sync::lock;
use crate::term::TermStatus;
use crate::topic::Topic;
use crate::whose::Whose;
use crate::wire::{self, Call, FromMac, Numbered};

impl Inner {
    pub(super) fn fresh(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The app is about to send `request` with this id. Some say what it wants
    /// to hear of from now on.
    pub(super) fn asks(&self, id: u64, request: &Request) {
        match request {
            Request::TermOpen { pane } => lock(&self.held).open(id, *pane),
            Request::TermClose { pane } => self.close_term(*pane),
            Request::AgentOpen { pane } => lock(&self.agents).open(id, (*pane).into()),
            Request::AgentSub { pane, item } => lock(&self.agents).open(id, Whose::sub(*pane, item)),
            Request::AgentClose { pane } => self.close_agent(&(*pane).into()),
            Request::AgentSubClose { pane, item } => self.close_agent(&Whose::sub(*pane, item)),
            Request::GitWatch { repo } => self.watch(Topic::git(repo.clone())),
            Request::GitUnwatch { repo } => self.unwatch(&Topic::git(repo.clone())),
            Request::FindingsWatch => self.watch(Topic::Findings),
            Request::FindingsUnwatch => self.unwatch(&Topic::Findings),
            Request::CouncilWatch { council, branch } => self.watch(Topic::council(council.clone(), branch.clone())),
            Request::CouncilUnwatch { council, branch } => self.unwatch(&Topic::council(council.clone(), branch.clone())),
            Request::LookWatch { target, .. } => self.watch(Topic::Look(*target)),
            Request::LookUnwatch { target } => self.unwatch(&Topic::Look(*target)),
            _ => {}
        }
    }

    fn close_agent(&self, whose: &Whose) {
        lock(&self.agents).close(whose);
        self.events.forget_agent(whose);
    }

    fn watch(&self, topic: Topic) {
        lock(&self.watched).insert(topic);
    }

    fn unwatch(&self, topic: &Topic) {
        lock(&self.watched).remove(topic);
        self.events.forget(topic);
    }

    /// The Mac sent something that is watched as a whole. What the app does not
    /// watch any more is passed over.
    fn see(&self, event: Event) {
        let watched = lock(&self.watched);
        if let Some(topic) = Topic::of(&event)
            && watched.contains(&topic)
        {
            self.events.see(&topic, event);
        }
    }

    /// The request with this id was not sent, so there is no reply to it.
    pub(super) fn unsent(&self, id: u64) {
        lock(&self.held).unsent(id);
        lock(&self.agents).unsent(id);
    }

    /// Take what the Mac sends until the connection ends.
    pub(super) fn read(&self, mut incoming: Incoming) {
        loop {
            let message = match incoming.next() {
                Ok(message) => message,
                Err(error) => return self.end(&lost(&error)),
            };
            match serde_json::from_slice(&message) {
                Ok(FromMac::Reply(numbered)) => {
                    self.take_screen(&numbered);
                    self.take_agent(&numbered);
                    // Nobody waits for the one to a ping, or for one too late.
                    if let Some(call) = lock(&self.waiting).calls.remove(&numbered.id) {
                        let _ = call.send(numbered.reply);
                    }
                }
                Ok(FromMac::Workspace { workspace }) => self.events.show(workspace),
                Ok(FromMac::Term { pane, news }) => {
                    let mut held = lock(&self.held);
                    let outcome = held.news(pane, news);
                    self.settle(&mut held, pane, outcome);
                }
                Ok(FromMac::TermStatus { pane, status }) => {
                    let mut held = lock(&self.held);
                    if held.over(pane) {
                        self.events.end_term(pane, status);
                    }
                }
                Ok(FromMac::Agent { pane, news }) => self.agent_news(pane.into(), news),
                Ok(FromMac::AgentSub { pane, item, news }) => self.agent_news(Whose::sub(pane, item), news),
                Ok(FromMac::GitRepos { repos }) => self.see(Event::GitRepos { repos }),
                Ok(FromMac::GitStatus { repo, status }) => self.see(Event::GitStatus { repo, status }),
                Ok(FromMac::Findings { reviews, agents }) => self.see(Event::Findings { reviews, agents }),
                Ok(FromMac::Councils { councils }) => self.see(Event::Councils { councils }),
                Ok(FromMac::Council { council, branch, view }) => self.see(Event::Council { council, branch, view }),
                Ok(FromMac::Look { target, shot }) => self.see(Event::Look { target, shot }),
                Ok(FromMac::LookFailed { target, error }) => self.see(Event::LookFailed { target, error }),
                Ok(FromMac::Note { note }) => self.events.add_note(note),
                // A newer Mac may have more to say than this knows.
                Ok(FromMac::Unknown) => {}
                Err(error) => return self.end(&format!("the Mac sent something this app does not understand: {error}")),
            }
        }
    }

    fn agent_news(&self, whose: Whose, news: AgentNews) {
        let mut agents = lock(&self.agents);
        if let Some((view, reset)) = agents.news(&whose, news) {
            self.events.show_agent(whose, view, reset);
        }
    }

    /// The reply may be to a request for a screen. What the Mac sends next
    /// follows it, so it has to be here before anything else is read.
    fn take_screen(&self, numbered: &Numbered) {
        let mut held = lock(&self.held);
        if let Some((pane, outcome)) = held.reply(numbered.id, &numbered.reply) {
            self.settle(&mut held, pane, outcome);
        }
    }

    /// The same for a conversation.
    fn take_agent(&self, numbered: &Numbered) {
        let mut agents = lock(&self.agents);
        if let Some((whose, view)) = agents.reply(numbered.id, &numbered.reply) {
            self.events.show_agent(whose, view, true);
        }
    }

    fn settle(&self, held: &mut Held, pane: u64, outcome: Outcome) {
        match outcome {
            Outcome::Shows(screen) => self.events.show_term(pane, screen),
            Outcome::Failed(message) => self.events.end_term(pane, TermStatus::Failed { message }),
            Outcome::Lost => {
                let id = self.fresh();
                // When it is not taken, the next delta asks again.
                if self.outbox.send(wire::bytes(&Call { id, request: &Request::TermOpen { pane } })) {
                    held.ask(id, pane);
                }
            }
            Outcome::Nothing => {}
        }
    }

    fn close_term(&self, pane: u64) {
        lock(&self.held).close(pane);
        self.events.forget_term(pane);
    }

    pub(super) fn write(&self, mut sealer: Sealer, silence: Duration, ping: Duration) {
        let message = || wire::bytes(&Call { id: self.fresh(), request: &Request::Ping });
        if let Err(error) = self.outbox.run(&self.stream, &mut sealer, silence, Some((ping, &message))) {
            self.end(&lost(&error));
        }
    }

    /// The session is over. The first reason counts.
    pub(super) fn end(&self, reason: &str) {
        {
            let mut waiting = lock(&self.waiting);
            waiting.closed.get_or_insert_with(|| reason.into());
            // Whoever waits for a reply notices that nobody can send it.
            waiting.calls.clear();
        }
        self.events.close(reason);
        self.outbox.abandon();
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
