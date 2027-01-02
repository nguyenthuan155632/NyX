//! What a phone does with the Councils, checked before the host is asked.

use serde_json::{Value, json};

use super::connection::Visit;
use super::dispatch::Then;
use super::looks;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::{check, size};
use crate::council::{self, tidy_turns};
use crate::id::DeviceId;
use crate::limits::{MAX_COUNCIL_ID, MAX_COUNCIL_PIECE, MAX_COUNCIL_TURNS, MAX_REPLY};
use crate::outbox::Outbox;
use crate::request::Request;
use crate::topic::Topic;

pub(crate) const NO_COUNCIL: &str = "this NyX has no Council";

/// Said to an app that did not name the feature in its `hello`: it would not
/// know what to do with what comes.
pub(crate) const NOT_KNOWN: &str = "this app is too old for a Council: update it";

fn known(what: &str, id: &str) -> Result<(), String> {
    check(what, id, MAX_COUNCIL_ID)
}

/// The name of a Council and of a branch in it. The branch that every one has
/// is none from here on.
fn place(council: &str, branch: Option<String>) -> Result<Option<String>, String> {
    known("council", council)?;
    known("branch", branch.as_deref().unwrap_or_default())?;
    Ok(council::branch(branch))
}

/// Any request of the family, on the thread of the phone that asks: what one
/// phone does is done in its order.
pub(crate) fn answer(visit: &Visit, outbox: &Outbox, device: DeviceId, request: Request) -> (Outcome, Then) {
    if !outbox.knows_council() {
        return (Err(NOT_KNOWN.into()), Then::Nothing);
    }
    let shared = &visit.shared;
    let outcome = match request {
        Request::CouncilWatch { council, branch } => match topic(council, branch) {
            Ok(topic) => return looks::watch(visit, outbox, topic),
            Err(error) => Err(error),
        },
        Request::CouncilUnwatch { council, branch } => topic(council, branch).and_then(|topic| looks::unwatch(visit, outbox, &topic)),
        Request::CouncilTurns { council, branch, decision, before, count } => turns(shared, &council, branch, &decision, before, count),
        Request::CouncilThing { council, branch, thing, from, max } => self::thing(shared, &council, branch, &thing, from, max),
        Request::CouncilAct { council, op, made, branch, act } => self::act(shared, device, &council, &op, made, branch, act),
        _ => Err(NO_COUNCIL.into()),
    };
    (outcome, Then::Nothing)
}

fn topic(council: Option<String>, branch: Option<String>) -> Result<Topic, String> {
    match council {
        None => Ok(Topic::Councils),
        Some(council) => place(&council, branch).map(|branch| Topic::Council { council, branch }),
    }
}

fn turns(shared: &Shared, council: &str, branch: Option<String>, decision: &str, before: Option<u64>, count: u32) -> Outcome {
    let branch = place(council, branch)?;
    known("decision", decision)?;
    shared.host.council_turns(council, branch.as_deref(), decision, before, count.clamp(1, MAX_COUNCIL_TURNS)).map(tidy_turns)
}

fn thing(shared: &Shared, council: &str, branch: Option<String>, id: &str, from: u64, max: u32) -> Outcome {
    let branch = place(council, branch)?;
    known("id", id)?;
    let max = max.clamp(4, MAX_COUNCIL_PIECE);
    let piece = shared.host.council_thing(council, branch.as_deref(), id, from, max)?;
    // Written as JSON, a piece can have six bytes for one.
    if size(&piece) > 6 * MAX_COUNCIL_PIECE as usize + MAX_REPLY { Err("that is too long to send".into()) } else { Ok(piece) }
}

/// The body is what `nyx_council::wire::phone_act` reads.
fn act(shared: &Shared, device: DeviceId, council: &str, op: &str, made: u64, branch: Option<String>, act: Value) -> Outcome {
    let branch = place(council, branch)?;
    known("op", op)?;
    if op.is_empty() {
        return Err("what is done has to have a name of its own".into());
    }
    if size(&act) > MAX_REPLY {
        return Err(format!("that is too long: {MAX_REPLY} bytes at most"));
    }
    let mut body = json!({ "op": op, "made": made, "do": act });
    if let Some(branch) = branch {
        body["branch"] = branch.into();
    }
    value(shared.host.council_act(device, council, &body)?.tidy())
}
