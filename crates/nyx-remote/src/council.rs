//! What a phone is told of the Councils, and what comes of what it does there.
//!
//! This crate knows none of the rules. What a Council is comes from the app as
//! JSON and goes to the phone as it is: `nyx-council` makes it, in its
//! `wire::entry`, `wire::whole`, `wire::phone_turns` and `wire::phone_thing`.
//! Here it is only bounded, for what is not as it should be costs a phone more
//! than it is worth.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::is_false;
use crate::clip::{self, size};
use crate::limits::{MAX_COUNCIL, MAX_COUNCIL_ENTRY, MAX_COUNCIL_TURNS, MAX_COUNCIL_TURNS_BYTES, MAX_COUNCILS, MAX_LINE};
use crate::request::Request;

/// The branch that every Council has. Whoever names none means it.
const MAIN: &str = "main";

/// What came of an act: done, or why not. It is the JSON of `nyx-council`, for
/// its refusals word for word, so that the phone can say what is in force now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CouncilAnswer {
    pub ok: bool,
    /// It was done before, under the same `op`: this is the answer of then.
    #[serde(default, skip_serializing_if = "is_false")]
    pub again: bool,
    /// Where the Council stands after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// The wording that is in force now, such as `d3@2#9f2c41`, when the act
    /// made one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Why not, as a word for programs: `stale`, `stale_revision`, `old`,
    /// `not_allowed`, `op_conflict` and the others of the protocol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The same for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    /// What is in force now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Value>,
    /// The same may be sent once more, as it is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub retry: bool,
}

impl CouncilAnswer {
    pub fn done(seq: u64) -> Self {
        Self { ok: true, seq: Some(seq), ..Self::default() }
    }

    /// From what `nyx_council::Refusal::json` gives.
    pub fn refused(refusal: &Value) -> Self {
        Self::deserialize(refusal).ok().filter(|answer| !answer.ok).unwrap_or_else(|| Self { say: Some("NyX did not say why".into()), ..Self::default() })
    }

    pub(crate) fn tidy(mut self) -> Self {
        clip::maybe(&mut self.say, MAX_LINE);
        if self.now.as_ref().is_some_and(|now| size(now) > MAX_COUNCIL) {
            self.now = None;
        }
        self
    }
}

/// `branch` as a topic and a reply name it: the first of all is none.
pub(crate) fn branch(branch: Option<String>) -> Option<String> {
    branch.filter(|branch| branch != MAIN)
}

/// How much waits for the person in one of the list.
fn waits(entry: &Value) -> Option<u64> {
    entry.get("need").map(|need| need.get("waits").and_then(Value::as_u64).unwrap_or(0))
}

/// The list as it is sent: the one for which most waits first, then the others
/// as they came. What is no entry is left out.
pub(crate) fn tidy_list(mut all: Vec<Value>) -> Vec<Value> {
    all.retain(|entry| entry.get("id").is_some_and(Value::is_string) && size(entry) <= MAX_COUNCIL_ENTRY);
    all.sort_by_key(|entry| std::cmp::Reverse(waits(entry)));
    all.truncate(MAX_COUNCILS);
    all
}

/// One Council, if it can be sent.
pub(crate) fn tidy(council: Value) -> Result<Value, String> {
    if size(&council) <= MAX_COUNCIL { Ok(council) } else { Err("this Council is too large to show here: look at it on the Mac".into()) }
}

/// A page of turns. Of too many the newest stay, and it says that there are
/// more.
pub(crate) fn tidy_turns(mut page: Value) -> Value {
    if let Some(Value::Array(turns)) = page.get_mut("turns")
        && clip::last(turns, MAX_COUNCIL_TURNS as usize, MAX_COUNCIL_TURNS_BYTES)
    {
        page["more"] = true.into();
    }
    page
}

impl Request {
    /// Whether it is one of the feature `council`.
    pub(crate) fn is_of_council(&self) -> bool {
        matches!(
            self,
            Request::CouncilWatch { .. } | Request::CouncilUnwatch { .. } | Request::CouncilTurns { .. } | Request::CouncilThing { .. } | Request::CouncilAct { .. }
        )
    }
}
