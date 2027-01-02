//! What the Mac sent on its own and the app has not taken yet.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::{AgentView, is_false};
use crate::findings::{AgentTarget, Review};
use crate::git::{GitStatus, Repo};
use crate::loaded::Loaded;
use crate::look::{LookTarget, Shot};
use crate::limits::MAX_NOTES;
use crate::model::Workspace;
use crate::note::PhoneNote;
use crate::sync::{lock, wait};
use crate::term::{TermScreen, TermStatus};
use crate::topic::Topic;
use crate::whose::Whose;

/// Something that happened in a session. As JSON,
/// `{"t":"workspace","workspace":{…}}`, `{"t":"term","pane":7,"screen":{…}}`,
/// `{"t":"term_status","pane":7,"status":{"type":"closed"}}`,
/// `{"t":"agent","pane":7,"view":{…},"reset":true}`,
/// `{"t":"agent_sub","pane":7,"item":"…","view":{…}}`,
/// `{"t":"git_repos","repos":[…]}`,
/// `{"t":"git_status","repo":"…","status":{"type":"ready","value":{…}}}`,
/// `{"t":"findings","reviews":{"type":"ready","value":[…]},"agents":[…]}`,
/// `{"t":"councils","councils":{"type":"ready","value":[…]}}`,
/// `{"t":"council","council":"cn_7k2m9p4x","view":{"type":"ready","value":{…}}}`,
/// `{"t":"look","target":{…},"shot":{…}}`,
/// `{"t":"look_failed","target":{…},"error":"…"}`,
/// `{"t":"note","note":{…}}` or
/// `{"t":"closed","reason":"…"}`.
// Each is made once and read once: none of them is kept in a list.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Event {
    /// What there is on the Mac now.
    Workspace { workspace: Workspace },
    /// What a pane that is open shows now, all of it.
    Term { pane: u64, screen: TermScreen },
    /// The pane is not open any more, and why.
    TermStatus { pane: u64, status: TermStatus },
    /// The newest part of a conversation that is open, all of it. An item that
    /// is not in it any more, but was in the one before, only made room for
    /// newer ones. With `reset` that is not so: nothing from before, also what
    /// was read with [`Session::agent_older`](crate::Session::agent_older),
    /// goes with it.
    Agent {
        pane: u64,
        view: AgentView,
        #[serde(default, skip_serializing_if = "is_false")]
        reset: bool,
    },
    /// The same of the conversation of a subagent that is open, which the step `item`
    /// started.
    AgentSub {
        pane: u64,
        item: String,
        view: AgentView,
        #[serde(default, skip_serializing_if = "is_false")]
        reset: bool,
    },
    /// The repositories there are, while they are watched.
    GitRepos { repos: Vec<Repo> },
    /// What changed in a repository, while that is watched. It is never
    /// [`Loaded::Loading`].
    GitStatus { repo: String, status: Loaded<GitStatus> },
    /// The reviews, the newest first, and who can take a request, while they
    /// are watched. They are never [`Loaded::Loading`].
    Findings { reviews: Loaded<Vec<Review>>, agents: Vec<AgentTarget> },
    /// The Councils there are, each in a line, while the list is watched. They are
    /// never [`Loaded::Loading`].
    Councils { councils: Loaded<Vec<Value>> },
    /// One of them, as it stands now, while it is watched. Without a `branch` it
    /// is the first one.
    Council {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        view: Loaded<Value>,
    },
    /// What something looks like now, while it is watched.
    Look { target: LookTarget, shot: Shot },
    /// No picture of it could be taken, and why, in words for the person. It is
    /// still watched, and tried again.
    LookFailed { target: LookTarget, error: String },
    /// Something on the Mac has something to show, while the notes are watched.
    /// One with an id that was there before is the same again. Of those that
    /// are not taken only the last [`MAX_NOTES`] are kept.
    Note { note: PhoneNote },
    /// The session is over.
    Closed { reason: String },
}

impl Event {
    /// Whether it has the conversation of `whose`.
    fn is_of(&self, whose: &Whose) -> bool {
        match self {
            Event::Agent { pane, .. } => *pane == whose.pane && whose.sub.is_none(),
            Event::AgentSub { pane, item, .. } => *pane == whose.pane && whose.sub.as_ref() == Some(item),
            _ => false,
        }
    }

    /// The pane it is about, if it is about the terminal of one.
    fn pane(&self) -> Option<u64> {
        match self {
            Event::Term { pane, .. } | Event::TermStatus { pane, .. } => Some(*pane),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Events {
    state: Mutex<State>,
    ready: Condvar,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Event>,
    /// Why there will be no more.
    closed: Option<String>,
}

impl Events {
    /// Add the newest workspace, in place of one that was not taken yet.
    pub(crate) fn show(&self, workspace: Workspace) {
        let mut state = lock(&self.state);
        state.waiting.retain(|event| !matches!(event, Event::Workspace { .. }));
        state.waiting.push_back(Event::Workspace { workspace });
        self.ready.notify_all();
    }

    /// Add the newest screen of `pane`, in place of one that was not taken yet.
    /// It keeps the place of that one, so a pane that changes all the time does
    /// not keep another waiting. But it stays after what was said of the pane
    /// since.
    pub(crate) fn show_term(&self, pane: u64, screen: TermScreen) {
        let mut state = lock(&self.state);
        let last = state.waiting.iter_mut().rev().find(|event| event.pane() == Some(pane));
        match last {
            Some(Event::Term { screen: old, .. }) => *old = screen,
            _ => state.waiting.push_back(Event::Term { pane, screen }),
        }
        self.ready.notify_all();
    }

    /// `pane` is over. What it showed last is still given first.
    pub(crate) fn end_term(&self, pane: u64, status: TermStatus) {
        let mut state = lock(&self.state);
        state.waiting.retain(|event| !matches!(event, Event::TermStatus { pane: other, .. } if *other == pane));
        state.waiting.push_back(Event::TermStatus { pane, status });
        self.ready.notify_all();
    }

    /// The app wants to hear no more of `pane`.
    pub(crate) fn forget_term(&self, pane: u64) {
        lock(&self.state).waiting.retain(|event| event.pane() != Some(pane));
    }

    /// Add the newest of the conversation of `whose`, in the place of one that
    /// was not taken yet. That the one before has nothing to do with it still
    /// counts then.
    pub(crate) fn show_agent(&self, whose: Whose, view: AgentView, reset: bool) {
        let mut state = lock(&self.state);
        let old = state.waiting.iter_mut().find(|event| event.is_of(&whose)).and_then(|event| match event {
            Event::Agent { view, reset, .. } | Event::AgentSub { view, reset, .. } => Some((view, reset)),
            _ => None,
        });
        match old {
            Some((old, before)) => (*old, *before) = (view, *before || reset),
            None => state.waiting.push_back(match whose {
                Whose { pane, sub: None } => Event::Agent { pane, view, reset },
                Whose { pane, sub: Some(item) } => Event::AgentSub { pane, item, view, reset },
            }),
        }
        self.ready.notify_all();
    }

    /// The app wants to hear no more of the conversation of `whose`.
    pub(crate) fn forget_agent(&self, whose: &Whose) {
        lock(&self.state).waiting.retain(|event| !event.is_of(whose));
    }

    /// Add `event`, all there is of `topic`, in the place of one that was not
    /// taken yet.
    pub(crate) fn see(&self, topic: &Topic, event: Event) {
        let mut state = lock(&self.state);
        match state.waiting.iter_mut().find(|old| Topic::of(old).as_ref() == Some(topic)) {
            Some(old) => *old = event,
            None => state.waiting.push_back(event),
        }
        self.ready.notify_all();
    }

    /// Add `note`, after all others, and once only.
    pub(crate) fn add_note(&self, note: PhoneNote) {
        let mut state = lock(&self.state);
        let of = |event: &Event| if let Event::Note { note } = event { Some(note.id) } else { None };
        state.waiting.retain(|event| of(event) != Some(note.id));
        if state.waiting.iter().filter_map(of).count() >= MAX_NOTES
            && let Some(oldest) = state.waiting.iter().position(|event| of(event).is_some())
        {
            state.waiting.remove(oldest);
        }
        state.waiting.push_back(Event::Note { note });
        self.ready.notify_all();
    }

    /// The app wants to hear no more of `topic`.
    pub(crate) fn forget(&self, topic: &Topic) {
        lock(&self.state).waiting.retain(|event| Topic::of(event).as_ref() != Some(topic));
    }

    /// Nothing comes any more. The first reason counts.
    pub(crate) fn close(&self, reason: &str) {
        lock(&self.state).closed.get_or_insert_with(|| reason.into());
        self.ready.notify_all();
    }

    /// The next event, `None` when none came in `time`. Once the rest is taken,
    /// a session that is over says so every time.
    pub(crate) fn next(&self, time: Duration) -> Option<Event> {
        let until = Instant::now().checked_add(time);
        let mut state = lock(&self.state);
        loop {
            if let Some(event) = state.waiting.pop_front() {
                return Some(event);
            }
            if let Some(reason) = &state.closed {
                return Some(Event::Closed { reason: reason.clone() });
            }
            let left = until.map(|until| until.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) {
                return None;
            }
            state = wait(&self.ready, state, left);
        }
    }
}
