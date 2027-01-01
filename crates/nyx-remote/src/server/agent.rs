//! What a phone does with the conversations of the agents: each request about
//! one, and the words in which the host is asked.

use std::sync::Arc;

use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use super::uploads;
use crate::agent::AgentStarted;
use crate::agent_notes;
use crate::clip::check;
use crate::limits::{MAX_AGENT_ITEMS, MAX_AGENT_SUBS, MAX_AGENTS, MAX_ID, MAX_REPLY};
use crate::outbox::Outbox;
use crate::picture;
use crate::whose::Whose;

/// Why there is no conversation of a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentGone {
    /// This NyX does not show conversations to a phone.
    Unsupported,
    /// There is no such pane, or no agent in it.
    Closed,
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
pub(crate) const NO_LIKE: &str = "this NyX does not start agents";

/// How often a conversation that changes faster than it is read is read again.
const TRIES: usize = 3;

impl std::fmt::Display for AgentGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            AgentGone::Unsupported => NO_AGENTS,
            AgentGone::Closed => "there is no agent in this pane",
        })
    }
}

impl std::error::Error for AgentGone {}

/// The same for the subagent that the step `item` started.
pub(crate) fn open_sub(visit: &Visit, outbox: &Arc<Outbox>, pane: u64, item: String) -> (Outcome, Then) {
    match check("id", &item, MAX_ID) {
        Ok(()) => open(visit, outbox, Whose::sub(pane, item)),
        Err(error) => (Err(error), Then::Nothing),
    }
}

/// Read the conversation of `whose`. Once the reply with it is on its way, the
/// phone is sent what changes: see [`Agents::begin`](super::agents::Agents::begin).
pub(crate) fn open(visit: &Visit, outbox: &Arc<Outbox>, whose: Whose) -> (Outcome, Then) {
    if !outbox.has_agent_room(&whose) {
        let most = match whose.sub {
            Some(_) => format!("only {MAX_AGENT_SUBS} subagents can be open at once"),
            None => format!("only {MAX_AGENTS} conversations can be open at once"),
        };
        return (Err(most), Then::Nothing);
    }
    let agents = &visit.shared.agents;
    let mut error = "the conversation changes faster than it can be read".to_owned();
    for _ in 0..TRIES {
        agents.prepare(&whose, visit.id);
        let host = &visit.shared.host;
        match whose.sub.as_deref().map_or_else(|| host.agent_view(whose.pane), |item| host.agent_sub(whose.pane, item)) {
            Ok(view) => {
                if let Some(moment) = agents.open(&whose, visit.id, outbox, view) {
                    return (value(moment.view()), Then::Follow { whose, moment });
                }
            }
            Err(gone) => {
                error = match (&gone, &whose.sub) {
                    (AgentGone::Closed, Some(_)) => "nothing is known of what this subagent does".into(),
                    _ => gone.to_string(),
                };
                break;
            }
        }
    }
    // Also when it was open: after an error it is not.
    let _ = close(visit, outbox, &whose);
    (Err(error), Then::Nothing)
}

pub(crate) fn close(visit: &Visit, outbox: &Outbox, whose: &Whose) -> Outcome {
    visit.shared.agents.close(whose, visit.id);
    outbox.close_agent(whose);
    Ok(Value::Null)
}

/// Whether `sub` can be the step that started a subagent.
fn of(sub: Option<&str>) -> Result<(), String> {
    sub.map_or(Ok(()), |sub| check("id", sub, MAX_ID))
}

/// Never more than was asked for, and of items so long that they do not fit
/// into a reply only the last ones. `notes` says whether the phone knows those.
pub(crate) fn older(shared: &Shared, notes: bool, pane: u64, sub: Option<&str>, before: &str, count: u32) -> Outcome {
    check("id", before, MAX_ID)?;
    let count = count.min(MAX_AGENT_ITEMS as u32);
    of(sub)?;
    let host = &shared.host;
    let read = |before: &str, count| sub.map_or_else(|| host.agent_older(pane, before, count), |sub| host.agent_sub_older(pane, sub, before, count));
    let page = if notes { read(before, count)? } else { agent_notes::plain_page(before, count, read)? };
    value(page.tidy(count as usize))
}

pub(crate) fn detail(shared: &Shared, pane: u64, sub: Option<&str>, item: &str) -> Outcome {
    check("id", item, MAX_ID)?;
    of(sub)?;
    let host = &shared.host;
    value(sub.map_or_else(|| host.agent_detail(pane, item), |sub| host.agent_sub_detail(pane, sub, item))?.tidy())
}

/// The host makes it as small as was asked for. What is still too large is not
/// sent.
pub(crate) fn picture(shared: &Shared, pane: u64, sub: Option<&str>, item: &str, id: &str, max: u32) -> Outcome {
    check("id", item, MAX_ID)?;
    check("id", id, MAX_ID)?;
    picture::side(max)?;
    of(sub)?;
    let host = &shared.host;
    let read = sub.map_or_else(|| host.agent_picture(pane, item, id, max), |sub| host.agent_sub_picture(pane, sub, item, id, max))?;
    picture::fits(read.data.len())?;
    value(read)
}

pub(crate) fn like(shared: &Shared, pane: u64) -> Outcome {
    value(AgentStarted { pane: shared.host.agent_like(pane)? })
}

pub(crate) fn reply(shared: &Shared, pane: u64, text: &str, files: &[String]) -> Outcome {
    check("text", text, MAX_REPLY)?;
    if files.is_empty() {
        return shared.host.agent_reply(pane, text).map(Value::from);
    }
    uploads::known(shared, files)?;
    shared.host.agent_reply_with(pane, text, files).map(Value::from)
}

/// Read from the files of the person, so it can take a while.
pub(crate) fn commands(shared: &Shared, pane: u64) -> Outcome {
    value(shared.host.agent_commands(pane)?.tidy())
}

pub(crate) fn answer(shared: &Shared, pane: u64, ask: &str, answer: AgentAnswer) -> Outcome {
    check("id", ask, MAX_ID)?;
    shared.host.agent_answer(pane, ask, answer).map(Value::from)
}
