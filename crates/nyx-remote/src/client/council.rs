//! What a phone does with the Councils, each a request and its reply. A Mac
//! that does not name the feature is asked nothing of it.

use std::time::Duration;

use serde_json::Value;

use super::error::RequestError;
use super::session::Session;
use crate::council::CouncilAnswer;
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. Without a `branch`
/// it is the first one, `main`. What is an act has no method here but one: it
/// is made by [`CouncilTaps`](crate::CouncilTaps), which keeps it until an
/// answer came.
impl Session {
    /// Hear of the list of Councils now and whenever it changes, with an
    /// [`Event::Councils`](crate::Event::Councils).
    pub fn councils_watch(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::CouncilWatch { council: None, branch: None }, timeout)
    }

    pub fn councils_unwatch(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::CouncilUnwatch { council: None, branch: None }, timeout)
    }

    /// Hear of one of them, with an [`Event::Council`](crate::Event::Council).
    pub fn council_watch(&self, council: &str, branch: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::CouncilWatch { council: Some(council.into()), branch: branch.map(Into::into) }, timeout)
    }

    pub fn council_unwatch(&self, council: &str, branch: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::CouncilUnwatch { council: Some(council.into()), branch: branch.map(Into::into) }, timeout)
    }

    /// The up to `count` turns about `decision` just before the one with the
    /// number `before`, or the newest. An empty `decision` is the open talk.
    pub fn council_turns(&self, council: &str, branch: Option<&str>, decision: &str, before: Option<u64>, count: u32, timeout: Duration) -> Result<Value, RequestError> {
        self.ask(Request::CouncilTurns { council: council.into(), branch: branch.map(Into::into), decision: decision.into(), before, count }, timeout)
    }

    /// A piece of one thing in full, such as `d3`, `e1` or `plan`: the up to
    /// `max` bytes from byte `from` on.
    pub fn council_thing(&self, council: &str, branch: Option<&str>, id: &str, from: u64, max: u32, timeout: Duration) -> Result<Value, RequestError> {
        self.ask(Request::CouncilThing { council: council.into(), branch: branch.map(Into::into), thing: id.into(), from, max }, timeout)
    }

    /// Send an act that [`CouncilTaps`](crate::CouncilTaps) gave, and tell that
    /// what came of it.
    pub fn council_act(&self, act: Request, timeout: Duration) -> Result<CouncilAnswer, RequestError> {
        self.ask(act, timeout)
    }
}
