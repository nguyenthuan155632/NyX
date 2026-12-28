//! What an agent is doing, as its hooks say it event by event: one state for
//! the agent that has a pane.
//!
//! A hook that speaks is always believed. What is seen from outside
//! ([`fallback`]) moves the state only once the hooks have been silent since.
//! What a subagent does never changes what the agent itself is doing, but a
//! permission it asks for is asked of the person all the same, and is kept.

use std::path::PathBuf;

use crate::Millis;
use crate::hook::{Agent, HookEvent, Kind};
use crate::info::Info;

pub(crate) mod ask;
pub mod fallback;
mod risky;
mod subs;

pub use ask::{Ask, AskKind, Choice};
pub use fallback::Shown;
pub use risky::risky;
pub use subs::Sub;
use subs::Subs;

/// What the agent is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// It has nothing to do: it just started, or its turn was stopped.
    Idle,
    /// A turn runs. `activity` is the tool that runs now, as "Running pnpm test".
    Working { activity: Option<String> },
    /// It goes on once the person has answered.
    Waiting,
    /// Its turn ended by itself.
    Finished,
    /// Its session ended.
    Stopped,
}

/// The session an agent is in, and where it writes its transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRef {
    pub session_id: String,
    pub transcript_path: Option<PathBuf>,
}

/// What an event changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// The status, or what the agent is working on.
    pub status: bool,
    /// What is asked first.
    pub ask: bool,
    /// The session, or its transcript: what is read of the old one is over.
    pub session: bool,
    /// What it runs with.
    pub info: bool,
    /// Which subagents work, or what is known of one.
    pub subs: bool,
}

impl Changed {
    pub fn any(self) -> bool {
        self.status || self.ask || self.session || self.info || self.subs
    }
}

/// Most tools that are remembered as started, to give what they ask the id of
/// their call.
const STARTED: usize = 32;

/// See the module.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentState {
    pub agent: Agent,
    pub status: Status,
    /// What the person is asked first, while it waits for that.
    pub ask: Option<Ask>,
    /// Since when it is in this status.
    pub since: Millis,
    pub session: Option<SessionRef>,
    /// What it said last when its turn ended.
    pub last_message: Option<String>,
    /// What it waits for, when nothing more is known of that than a word,
    /// as "permission prompt".
    pub waiting_for: Option<String>,
    /// What it runs with, as its hooks said it last.
    pub info: Info,
    /// When it began: its session did, or was gone on with by another process.
    pub began: Option<Millis>,
    subs: Subs,
    /// What is asked after `ask`.
    queued: Vec<Ask>,
    started: Vec<Started>,
    asked: u64,
    /// When a hook spoke last.
    hook_at: Option<Millis>,
}

#[derive(Clone, Debug, PartialEq)]
struct Started {
    tool: String,
    input: serde_json::Value,
    id: String,
}

impl AgentState {
    /// An agent that was just seen at `now`, of which nothing is known yet.
    pub fn new(agent: Agent, now: Millis) -> Self {
        Self { agent, status: Status::Idle, ask: None, since: now, session: None, last_message: None, waiting_for: None, info: Info::default(), began: None, subs: Subs::default(), queued: Vec::new(), started: Vec::new(), asked: 0, hook_at: None }
    }

    /// Everything that is asked and not answered, the first one first.
    pub fn asks(&self) -> impl Iterator<Item = &Ask> {
        self.ask.iter().chain(&self.queued)
    }

    /// The subagents that its hooks told of in this session, those that ended too.
    pub fn subs(&self) -> &[Sub] {
        self.subs.all()
    }

    fn subs_of(&mut self, event: &HookEvent, now: Millis) {
        if let (None, Kind::SessionStart { source }) = (&event.subagent, &event.kind)
            && source != "compact"
        {
            self.subs.clear();
            self.began = Some(now);
        }
        self.subs.hear(event, now);
    }

    /// Takes in what a hook said at `now`.
    pub fn apply(&mut self, event: &HookEvent, now: Millis) -> Changed {
        let before = self.clone();
        self.hook_at = Some(now);
        self.subs_of(event, now);
        if event.subagent.is_some() {
            self.apply_of_subagent(event);
        } else {
            self.runs_with(event);
            self.bind(event);
            self.apply_own(event);
        }
        self.settle(&before, now)
    }

    /// The ask with this id was not answered and is no longer asked: the hook
    /// that waited for the answer is gone.
    pub fn withdraw(&mut self, ask_id: &str, now: Millis) -> Changed {
        let before = self.clone();
        if self.remove_ask(|ask| ask.id == ask_id) && self.ask.is_none() {
            self.status = Status::Working { activity: None };
        }
        self.settle(&before, now)
    }

    /// The program of the agent ended.
    pub fn ended(&mut self, now: Millis) -> Changed {
        let before = self.clone();
        self.clear_asks();
        self.subs.clear();
        self.status = Status::Stopped;
        self.settle(&before, now)
    }

    fn apply_own(&mut self, event: &HookEvent) {
        match &event.kind {
            // Its context was made shorter in the middle of what it does.
            Kind::SessionStart { source } if source == "compact" => {}
            Kind::SessionStart { .. } => self.rest(Status::Idle),
            Kind::PromptSubmitted { .. } => self.rest(Status::Working { activity: None }),
            Kind::ToolStarting { tool, input, tool_use_id } => {
                self.start(tool, input, tool_use_id.as_deref());
                if self.ask.is_none() {
                    self.status = Status::Working { activity: Some(ask::activity(tool, input)) };
                }
            }
            Kind::PermissionAsked { tool, input, .. } => self.asked(event, tool, input),
            Kind::ToolDone { tool, tool_use_id, .. } => {
                self.done(tool, tool_use_id.as_deref());
                if self.ask.is_none() {
                    self.status = Status::Working { activity: None };
                }
            }
            Kind::TurnEnded { last_message, .. } => {
                self.rest(Status::Finished);
                self.last_message = last_message.clone();
            }
            Kind::TurnFailed | Kind::Interrupted { .. } => self.rest(Status::Idle),
            Kind::SessionEnded { .. } => self.rest(Status::Stopped),
            // It waits for something that no other event told of.
            Kind::Notification { kind, message } if self.ask.is_none() && fallback::asks_the_person(kind) => {
                self.status = Status::Waiting;
                self.waiting_for = Some(message.clone()).filter(|message| !message.is_empty());
            }
            Kind::Notification { .. } | Kind::SubagentStarted | Kind::SubagentStopped | Kind::Other(_) => {}
        }
    }

    fn apply_of_subagent(&mut self, event: &HookEvent) {
        match &event.kind {
            Kind::ToolStarting { tool, input, tool_use_id } => self.start(tool, input, tool_use_id.as_deref()),
            Kind::PermissionAsked { tool, input, .. } => self.asked(event, tool, input),
            Kind::ToolDone { tool, tool_use_id, .. } => {
                let waited = self.ask.is_some();
                self.done(tool, tool_use_id.as_deref());
                if waited && self.ask.is_none() {
                    self.status = Status::Working { activity: None };
                }
            }
            _ => {}
        }
    }

    /// What it runs with was said beside its hooks, as in its status line.
    pub fn says(&mut self, info: Info) -> Changed {
        let info = info.over(self.info.clone());
        let changed = info != self.info;
        self.info = info;
        Changed { info: changed, ..Changed::default() }
    }

    /// A new session forgets what the one before ran with.
    fn runs_with(&mut self, event: &HookEvent) {
        let starts = matches!(&event.kind, Kind::SessionStart { source } if source != "compact");
        let other = self.session.as_ref().is_some_and(|session| !event.session_id.is_empty() && session.session_id != event.session_id);
        let old = std::mem::take(&mut self.info);
        self.info = event.info.clone().over(if starts || other { Info::default() } else { old });
    }

    /// The session of `event` is the one it is in from now on.
    fn bind(&mut self, event: &HookEvent) {
        if event.session_id.is_empty() {
            return;
        }
        match &mut self.session {
            Some(session) if session.session_id == event.session_id => {
                if event.transcript_path.is_some() {
                    session.transcript_path.clone_from(&event.transcript_path);
                }
            }
            session => *session = Some(SessionRef { session_id: event.session_id.clone(), transcript_path: event.transcript_path.clone() }),
        }
    }

    /// Nothing is asked any more, and it is in `status`.
    fn rest(&mut self, status: Status) {
        self.clear_asks();
        self.status = status;
    }

    fn start(&mut self, tool: &str, input: &serde_json::Value, id: Option<&str>) {
        let Some(id) = id else {
            return;
        };
        if self.started.len() == STARTED {
            self.started.remove(0);
        }
        self.started.push(Started { tool: tool.into(), input: input.clone(), id: id.into() });
    }

    fn asked(&mut self, event: &HookEvent, tool: &str, input: &serde_json::Value) {
        // The call that asks was started just before, and has an id.
        let taken = |id: &str| self.asks().any(|ask| ask.id == id);
        let call = self.started.iter().rev().find(|s| s.tool == tool && s.input == *input && !taken(&s.id)).map(|s| s.id.clone());
        let id = call.unwrap_or_else(|| {
            self.asked += 1;
            format!("{}#{}", event.session_id, self.asked)
        });
        let ask = Ask { subagent: event.subagent.clone(), ..ask::of(id, tool, input, event.cwd.as_deref()) };
        match self.ask {
            Some(_) => self.queued.push(ask),
            None => self.ask = Some(ask),
        }
        self.status = Status::Waiting;
    }

    fn done(&mut self, tool: &str, id: Option<&str>) {
        self.started.retain(|s| Some(s.id.as_str()) != id);
        // By the id of its call; an ask that has none, by its tool.
        if !id.is_some_and(|id| self.remove_ask(|ask| ask.id == id)) {
            let numbered = |ask: &Ask| ask.id.contains('#');
            self.remove_ask(|ask| numbered(ask) && ask.tool() == tool);
        }
    }

    /// Takes the first ask that `is` out; whether there was one.
    fn remove_ask(&mut self, is: impl Fn(&Ask) -> bool) -> bool {
        if self.ask.as_ref().is_some_and(&is) {
            self.ask = (!self.queued.is_empty()).then(|| self.queued.remove(0));
            return true;
        }
        let found = self.queued.iter().position(is);
        found.map(|at| self.queued.remove(at)).is_some()
    }

    fn clear_asks(&mut self) {
        self.ask = None;
        self.queued.clear();
        self.started.clear();
    }

    /// What changed since `before`, with the state made whole again.
    fn settle(&mut self, before: &Self, now: Millis) -> Changed {
        if self.status != Status::Waiting {
            self.waiting_for = None;
        }
        let id = |state: &Self| state.ask.as_ref().map(|ask| ask.id.clone());
        let changed = Changed { status: self.status != before.status, ask: id(self) != id(before), session: self.session != before.session, info: self.info != before.info, subs: self.subs != before.subs };
        if std::mem::discriminant(&self.status) != std::mem::discriminant(&before.status) {
            self.since = now;
        }
        changed
    }
}

#[cfg(test)]
mod tests;
