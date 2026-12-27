//! What is done for each request.

use std::sync::Arc;

use serde_json::Value;

use super::agent::{self, AgentAnswer};
use super::connection::Visit;
use super::terminal::{self, TermInput};
use crate::agent_news::Moment;
use crate::id::DeviceId;
use crate::outbox::Outbox;
use crate::term::TermScreen;
use crate::request::Request;
use crate::wire::Welcome;

/// What happens as the reply goes on its way, or once it is.
pub(crate) enum Then {
    Nothing,
    /// Send the workspace now and whenever it changes.
    Watch,
    /// The reply has this screen of `pane`. Send what comes after it.
    View { pane: u64, screen: Arc<TermScreen> },
    /// The reply has this moment of the conversation of `pane`. Send what
    /// changes after it.
    Follow { pane: u64, moment: Arc<Moment> },
    Close,
}

/// Do what `device` asks. The reply is the result, `null` when there is
/// nothing to say, or why it was not done.
pub(crate) fn answer(visit: &Visit, outbox: &Arc<Outbox>, device: DeviceId, request: Request) -> (Result<Value, String>, Then) {
    let shared = &visit.shared;
    let host = &shared.host;
    let outcome = match request {
        Request::Hello { .. } => welcome(visit),
        Request::Ping => Ok("pong".into()),
        Request::Watch => return (Ok(Value::Null), Then::Watch),
        Request::NewTab { window } => host.new_tab(window).map(Value::from),
        Request::Answer { pane, text } => host.answer(pane, &text).map(Value::from),
        Request::Forget => {
            let removed = shared.remove(&device, Some(visit.id));
            let outcome = removed.map(|_| Value::Null).map_err(|error| format!("the Mac could not save that this phone is unpaired: {error}"));
            return (outcome, Then::Close);
        }
        Request::TermOpen { pane } => return terminal::open(visit, outbox, pane),
        Request::TermClose { pane } => terminal::close(visit, outbox, pane),
        Request::TermHistory { pane, before, count } => terminal::history(visit, pane, before, count),
        Request::TermType { pane, text } => terminal::typed(visit, pane, text),
        Request::TermKey { pane, key, ctrl, alt, shift } => host.term_input(pane, TermInput::Key { key, ctrl, alt, shift }).map(Value::from),
        Request::TermPaste { pane, text } => terminal::pasted(visit, pane, text),
        Request::TermResize { pane, cols, rows } => terminal::resize(visit, pane, cols, rows),
        Request::PaneSplit { pane, right } => host.pane_split(pane, right).map(Value::from),
        Request::PaneClose { pane, force } => terminal::close_pane(visit, pane, force),
        Request::AgentOpen { pane } => return agent::open(visit, outbox, pane),
        Request::AgentClose { pane } => agent::close(visit, outbox, pane),
        Request::AgentOlder { pane, before, count } => agent::older(visit, pane, &before, count),
        Request::AgentDetail { pane, item } => agent::detail(visit, pane, &item),
        Request::AgentReply { pane, text } => agent::reply(visit, pane, &text),
        Request::AgentApprove { pane, ask } => agent::answer(visit, pane, &ask, AgentAnswer::Approve),
        Request::AgentDeny { pane, ask } => agent::answer(visit, pane, &ask, AgentAnswer::Deny),
        Request::AgentChoose { pane, ask, index } => agent::answer(visit, pane, &ask, AgentAnswer::Choose(index)),
        Request::AgentRestart { pane } => host.agent_restart(pane).map(Value::from),
        Request::Unknown => Err("this NyX does not know the request".into()),
    };
    (outcome, Then::Nothing)
}

/// Where the phone is, and what the host does there.
pub(crate) fn welcome(visit: &Visit) -> Result<Value, String> {
    let features = visit.shared.host.features().iter().map(|feature| feature.to_string()).collect();
    serde_json::to_value(Welcome { features, ..visit.shared.welcome.clone() }).map_err(|error| error.to_string())
}
