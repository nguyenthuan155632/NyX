//! Why something was not done: a code, a sentence that says what to do, and
//! the state as it is now.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    NotMember,
    NotYou,
    Sealed,
    StaleRevision,
    /// Of an approval: with the parts that differ.
    Stale,
    NotYourTurn,
    SameText,
    QuotesPrivate,
    WrongBranch,
    NotAllowed,
    NotSureWho,
    OpConflict,
    Unknown,
    /// Made more than a day ago on a phone.
    Old,
    Limit,
    Frozen,
    Paused,
    Assigned,
    NeedsPerson,
    Held,
    TooLarge,
    CannotSave,
    Busy,
    Closed,
    /// It is not what the verb takes.
    WrongUse,
    ParentMoved,
}

impl Code {
    pub fn word(self) -> String {
        match serde_json::to_value(self) {
            Ok(Value::String(word)) => word,
            _ => String::new(),
        }
    }

    /// If the same may be sent once more, as it is.
    fn again(self) -> bool {
        matches!(self, Self::CannotSave | Self::Busy | Self::NotYourTurn | Self::Sealed)
            || matches!(self, Self::Frozen | Self::Paused | Self::Held)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub code: Code,
    /// What is wrong and what to do, by NyX. Never a word of an agent.
    pub say: String,
    /// What is in force now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<Value>,
    pub retry: bool,
}

impl Refusal {
    pub fn new(code: Code, say: impl Into<String>) -> Self {
        Self { code, say: say.into(), now: None, retry: code.again() }
    }

    pub fn now(mut self, now: Value) -> Self {
        self.now = Some(now);
        self
    }

    pub fn json(&self) -> Value {
        let mut map = Map::new();
        map.insert("ok".into(), false.into());
        map.insert("error".into(), self.code.word().into());
        map.insert("say".into(), self.say.clone().into());
        if let Some(now) = &self.now {
            map.insert("now".into(), now.clone());
        }
        map.insert("retry".into(), self.retry.into());
        Value::Object(map)
    }
}

pub(crate) fn no<T>(code: Code, say: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal::new(code, say))
}
