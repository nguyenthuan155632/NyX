//! What is done for each request.

use serde_json::Value;

use super::connection::Visit;
use crate::id::DeviceId;
use crate::wire::Request;

/// What happens once the reply is on its way.
pub(crate) enum Then {
    Nothing,
    /// Send the workspace now and whenever it changes.
    Watch,
    Close,
}

/// Do what `device` asks. The reply is the result, `null` when there is
/// nothing to say, or why it was not done.
pub(crate) fn answer(visit: &Visit, device: DeviceId, request: Request) -> (Result<Value, String>, Then) {
    let shared = &visit.shared;
    let host = &shared.host;
    let outcome = match request {
        Request::Hello { .. } => serde_json::to_value(&shared.welcome).map_err(|error| error.to_string()),
        Request::Ping => Ok("pong".into()),
        Request::Watch => return (Ok(Value::Null), Then::Watch),
        Request::NewTab { window } => host.new_tab(window).map(Value::from),
        Request::Answer { pane, text } => host.answer(pane, &text).map(Value::from),
        Request::Forget => {
            let removed = shared.remove(&device, Some(visit.id));
            let outcome = removed.map(|_| Value::Null).map_err(|error| format!("the Mac could not save that this phone is unpaired: {error}"));
            return (outcome, Then::Close);
        }
        Request::Unknown => Err("this NyX does not know the request".into()),
    };
    (outcome, Then::Nothing)
}
