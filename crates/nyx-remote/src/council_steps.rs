//! [`CouncilTaps`] for an app that keeps them as JSON: what happened goes in as
//! a step, and what has to be kept and sent comes out.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::council::CouncilAnswer;
use crate::council_taps::{CouncilTaps, TapState};
use crate::request::Request;

/// Something that happened, as `{"t":"lost","op":"op_…"}`. Times are in
/// milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum CouncilStep {
    /// The app was started.
    Reopened,
    /// The person did something.
    Tap {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(rename = "do")]
        act: Value,
        now: u64,
    },
    Answered { op: String, answer: CouncilAnswer },
    /// No answer came, and none will.
    Lost { op: String },
    /// The person lets it be, or the Mac could not do it at all.
    Forget { op: String },
    /// A Council as it is now, as the event `council` has it.
    Seen {
        council: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        view: Value,
        now: u64,
    },
    /// The person was asked, and wants it.
    Again { op: String, now: u64 },
}

/// What came of a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CouncilStepped {
    /// To be kept from now on, and before anything is sent.
    pub taps: CouncilTaps,
    /// The request to send then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send: Option<Request>,
    /// Why what the person wants again is not sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<TapState>,
}

impl CouncilTaps {
    /// Fails only when there are too many taps for one more.
    pub fn step(mut self, step: CouncilStep) -> Result<CouncilStepped, String> {
        let (mut send, mut not) = (None, None);
        match step {
            CouncilStep::Reopened => self.reopened(),
            CouncilStep::Tap { council, branch, act, now } => send = Some(self.tap(&council, branch.as_deref(), act, now)?),
            CouncilStep::Answered { op, answer } => self.answered(&op, &answer),
            CouncilStep::Lost { op } => self.lost(&op),
            CouncilStep::Forget { op } => self.forget(&op),
            CouncilStep::Seen { council, branch, view, now } => self.seen(&council, branch.as_deref(), &view, now),
            CouncilStep::Again { op, now } => match self.again(&op, now) {
                Ok(request) => send = Some(request),
                Err(state) => not = Some(state),
            },
        }
        Ok(CouncilStepped { taps: self, send, not })
    }
}
