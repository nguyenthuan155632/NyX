//! What a phone does with the conversations of the agents: each request about
//! one, and the words in which the host is asked.

use std::sync::Arc;

use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use super::uploads;
use crate::clip::check;
use crate::limits::{MAX_AGENT_ITEMS, MAX_AGENTS, MAX_ID, MAX_REPLY};
use crate::outbox::Outbox;
use crate::picture;

/// Why there is no conversation of a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentGone {
    /// This NyX does not show conversations to a phone.
    Unsupported,
    /// There is no such pane, or no agent in it.
    Closed,
    /// It cannot be read, and why.
    Failed(String),
}

/// How a phone answers what an agent asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentAnswer {
    /// It may.
    Approve,
    /// It may not.
    Deny,
    /// The option at this place, from 0.
    Choose(u32),
}

pub(crate) const NO_AGENTS: &str = "this NyX does not show the conversations of agents";

/// How often a conversation that changes faster than it is read is read again.
const TRIES: usize = 3;

impl std::fmt::Display for AgentGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            AgentGone::Unsupported => NO_AGENTS,
            AgentGone::Closed => "there is no agent in this pane",
            AgentGone::Failed(why) => why,
        })
    }
}

impl std::error::Error for AgentGone {}

/// Read the conversation of `pane`. Once the reply with it is on its way, the
/// phone is sent what changes: see [`Agents::begin`](super::agents::Agents::begin).
pub(crate) fn open(visit: &Visit, outbox: &Arc<Outbox>, pane: u64) -> (Outcome, Then) {
    if !outbox.has_agent_room(pane) {
        return (Err(format!("only {MAX_AGENTS} conversations can be open at once")), Then::Nothing);
    }
    let agents = &visit.shared.agents;
    let mut error = "the conversation changes faster than it can be read".to_owned();
    for _ in 0..TRIES {
        agents.prepare(pane, visit.id);
        match visit.shared.host.agent_view(pane) {
            Ok(view) => {
                if let Some(moment) = agents.open(pane, visit.id, outbox, view) {
                    return (value(moment.view()), Then::Follow { pane, moment });
                }
            }
            Err(gone) => {
                error = gone.to_string();
                break;
            }
        }
    }
    // Also when it was open: after an error it is not.
    let _ = close(visit, outbox, pane);
    (Err(error), Then::Nothing)
}

pub(crate) fn close(visit: &Visit, outbox: &Outbox, pane: u64) -> Outcome {
    visit.shared.agents.close(pane, visit.id);
    outbox.close_agent(pane);
    Ok(Value::Null)
}

/// Never more than was asked for, and of items so long that they do not fit
/// into a reply only the last ones.
pub(crate) fn older(shared: &Shared, pane: u64, before: &str, count: u32) -> Outcome {
    check("id", before, MAX_ID)?;
    let count = count.min(MAX_AGENT_ITEMS as u32);
    value(shared.host.agent_older(pane, before, count)?.tidy(count as usize))
}

pub(crate) fn detail(shared: &Shared, pane: u64, item: &str) -> Outcome {
    check("id", item, MAX_ID)?;
    value(shared.host.agent_detail(pane, item)?.tidy())
}

/// The host makes it as small as was asked for. What is still too large is not
/// sent.
pub(crate) fn picture(shared: &Shared, pane: u64, item: &str, id: &str, max: u32) -> Outcome {
    check("id", item, MAX_ID)?;
    check("id", id, MAX_ID)?;
    picture::side(max)?;
    let read = shared.host.agent_picture(pane, item, id, max)?;
    picture::fits(read.data.len())?;
    value(read)
}

pub(crate) fn reply(shared: &Shared, pane: u64, text: &str, files: &[String]) -> Outcome {
    check("text", text, MAX_REPLY)?;
    if files.is_empty() {
        return shared.host.agent_reply(pane, text).map(Value::from);
    }
    uploads::known(shared, files)?;
    shared.host.agent_reply_with(pane, text, files).map(Value::from)
}

pub(crate) fn answer(shared: &Shared, pane: u64, ask: &str, answer: AgentAnswer) -> Outcome {
    check("id", ask, MAX_ID)?;
    shared.host.agent_answer(pane, ask, answer).map(Value::from)
}
