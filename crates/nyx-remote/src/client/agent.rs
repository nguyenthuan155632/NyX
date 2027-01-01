//! What a phone does with the conversations of the agents, each a request and
//! its reply.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::agent::{AgentPage, AgentStarted, AgentView, StepDetail};
use crate::agent_command::AgentCommands;
use crate::picture::Picture;
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`].
impl Session {
    /// Open the conversation of the agent in `pane`: the newest of it now, and
    /// an [`Event::Agent`](crate::Event::Agent) with this one and with each
    /// after it. When it is open already, all of it is sent again.
    ///
    /// Without a reply in time it may be open all the same, until
    /// [`agent_close`](Self::agent_close).
    pub fn agent_open(&self, pane: u64, timeout: Duration) -> Result<AgentView, RequestError> {
        self.ask(Request::AgentOpen { pane }, timeout)
    }

    /// Hear no more of it, from now on and whatever comes of this.
    pub fn agent_close(&self, pane: u64, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentClose { pane }, timeout)
    }

    /// Up to `count` items just before the one with the id `before`, the oldest
    /// first. There are never more than
    /// [`MAX_AGENT_ITEMS`](crate::limits::MAX_AGENT_ITEMS) at once.
    pub fn agent_older(&self, pane: u64, before: &str, count: u32, timeout: Duration) -> Result<AgentPage, RequestError> {
        self.ask(Request::AgentOlder { pane, before: before.into(), count, sub: None }, timeout)
    }

    /// What the step with the id `item` did. It is only in this reply, never in
    /// an event.
    pub fn agent_detail(&self, pane: u64, item: &str, timeout: Duration) -> Result<StepDetail, RequestError> {
        self.ask(Request::AgentDetail { pane, item: item.into(), sub: None }, timeout)
    }

    /// The picture with the id `picture` of the item with the id `item`, with
    /// `max` pixels on its longest side. There can be
    /// [`MAX_ERRANDS`](crate::limits::MAX_ERRANDS) of these and of what else
    /// takes long under way at once.
    pub fn agent_picture(&self, pane: u64, item: &str, picture: &str, max: u32, timeout: Duration) -> Result<Picture, RequestError> {
        self.ask(Request::AgentPicture { pane, item: item.into(), picture: picture.into(), max, sub: None }, timeout)
    }

    /// Open the conversation of the subagent that the step `item` started: one with
    /// an [`AgentStep::agent`](crate::AgentStep::agent), in the conversation of the
    /// agent or in that of another subagent. As with
    /// [`agent_open`](Self::agent_open), what comes of it are
    /// [`Event::AgentSub`](crate::Event::AgentSub)s. Up to
    /// [`MAX_AGENT_SUBS`](crate::limits::MAX_AGENT_SUBS) can be open at once.
    pub fn agent_sub(&self, pane: u64, item: &str, timeout: Duration) -> Result<AgentView, RequestError> {
        self.ask(Request::AgentSub { pane, item: item.into() }, timeout)
    }

    pub fn agent_sub_close(&self, pane: u64, item: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentSubClose { pane, item: item.into() }, timeout)
    }

    /// The same as [`agent_older`](Self::agent_older), and the two after it, in the
    /// conversation of the subagent that the step `sub` started.
    pub fn agent_sub_older(&self, pane: u64, sub: &str, before: &str, count: u32, timeout: Duration) -> Result<AgentPage, RequestError> {
        self.ask(Request::AgentOlder { pane, before: before.into(), count, sub: Some(sub.into()) }, timeout)
    }

    pub fn agent_sub_detail(&self, pane: u64, sub: &str, item: &str, timeout: Duration) -> Result<StepDetail, RequestError> {
        self.ask(Request::AgentDetail { pane, item: item.into(), sub: Some(sub.into()) }, timeout)
    }

    pub fn agent_sub_picture(&self, pane: u64, sub: &str, item: &str, picture: &str, max: u32, timeout: Duration) -> Result<Picture, RequestError> {
        self.ask(Request::AgentPicture { pane, item: item.into(), picture: picture.into(), max, sub: Some(sub.into()) }, timeout)
    }

    pub fn agent_reply(&self, pane: u64, text: &str, timeout: Duration) -> Result<(), RequestError> {
        self.agent_reply_with(pane, text, &[], timeout)
    }

    /// The same with `files` that [`upload`](Self::upload) gave. With one of
    /// those `text` may be empty.
    pub fn agent_reply_with(&self, pane: u64, text: &str, files: &[String], timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentReply { pane, text: text.into(), files: files.into() }, timeout)
    }

    /// What can be typed after a `/` or a `$` to the agent in `pane`. A Mac of before does not
    /// know this and refuses it.
    pub fn agent_commands(&self, pane: u64, timeout: Duration) -> Result<AgentCommands, RequestError> {
        self.ask(Request::AgentCommands { pane }, timeout)
    }

    /// Let the agent do what it asks for in `ask`. The Mac refuses this and the
    /// two after it when the agent does not ask that any more.
    pub fn agent_approve(&self, pane: u64, ask: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentApprove { pane, ask: ask.into() }, timeout)
    }

    pub fn agent_deny(&self, pane: u64, ask: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentDeny { pane, ask: ask.into() }, timeout)
    }

    /// Take the option at `index`, from 0.
    pub fn agent_choose(&self, pane: u64, ask: &str, index: u32, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentChoose { pane, ask: ask.into(), index }, timeout)
    }

    /// Start an agent that has stopped again.
    pub fn agent_restart(&self, pane: u64, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::AgentRestart { pane }, timeout)
    }

    /// Start another agent like the one in `pane`, in a new tab: the pane it starts in.
    /// For a Mac with the feature [`AGENT_LIKE`](crate::feature::AGENT_LIKE).
    pub fn agent_like(&self, pane: u64, timeout: Duration) -> Result<AgentStarted, RequestError> {
        self.ask(Request::AgentLike { pane }, timeout)
    }
}
