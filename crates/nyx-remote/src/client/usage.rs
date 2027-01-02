//! How much of their limits the agents have used.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::request::Request;
use crate::usage::Usage;

impl Session {
    /// Of each agent that there can be. `fresh` when the person asked to see it anew.
    pub fn usage(&self, fresh: bool, timeout: Duration) -> Result<Usage, RequestError> {
        self.ask(Request::Usage { fresh }, timeout)
    }
}
