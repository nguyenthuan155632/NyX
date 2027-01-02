//! A signature under one wording of one decision, and what the person decided.

use serde::{Deserialize, Serialize};

use crate::ids::{Hash, SeatId, Seq, none};
use crate::refs::Ref;

/// Only the first two are agreement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub enum Say {
    Agree,
    AgreeBut {
        concern: Concern,
    },
    Object {
        /// It says so itself: more talk will not help.
        #[serde(default, rename = "final", skip_serializing_if = "none")]
        last: bool,
    },
    /// "I have no view, and it does not hold me up."
    Abstain,
}

impl Say {
    pub fn is_yes(&self) -> bool {
        matches!(self, Self::Agree | Self::AgreeBut { .. })
    }

    pub fn is_no(&self) -> bool {
        matches!(self, Self::Object { .. })
    }

    pub fn concern(&self) -> Option<&Concern> {
        match self {
            Self::AgreeBut { concern } => Some(concern),
            _ => None,
        }
    }

    pub fn word(&self) -> &'static str {
        match self {
            Self::Agree => "agree",
            Self::AgreeBut { .. } => "agree_but",
            Self::Object { .. } => "object",
            Self::Abstain => "abstain",
        }
    }
}

/// A concern has to become something, or it is only noise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concern {
    pub text: String,
    #[serde(default)]
    pub becomes: Becomes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Becomes {
    Test,
    Check,
    /// A line in the result, under "to watch".
    #[default]
    Watch,
    Later,
    Condition,
}

/// As the agent says it. It has no weight in any rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Uncertain,
    Low,
    Moderate,
    High,
}

/// Why a mind changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Because {
    Evidence,
    Failed,
    Assumption,
    Counterexample,
    Objective,
    Argument,
    Person,
    NoReason,
}

impl Because {
    pub fn needs_ref(self) -> bool {
        matches!(self, Self::Evidence | Self::Failed | Self::Assumption | Self::Counterexample)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stance {
    pub seat: SeatId,
    /// Which of its occupants: a successor did not sign this.
    pub occupant: usize,
    pub revision: Hash,
    #[serde(flatten)]
    pub say: Say,
    #[serde(default, skip_serializing_if = "none")]
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Because>,
    #[serde(default, skip_serializing_if = "none")]
    pub because: Vec<Ref>,
    /// After a whisper. Set by NyX, and told to the person only.
    #[serde(default, skip_serializing_if = "none")]
    pub guided: bool,
    /// Its signer left while the decision was open: kept, and not counted.
    #[serde(default, skip_serializing_if = "none")]
    pub void: bool,
    pub at: Seq,
}

/// Where the person was. Never a seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Person {
    Window,
    /// The id of a paired phone.
    Phone(String),
}

impl Person {
    pub fn is_phone(&self) -> bool {
        matches!(self, Self::Phone(_))
    }

    pub fn place(&self) -> &'static str {
        if self.is_phone() { "on the phone" } else { "on the Mac" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ruling {
    pub yes: bool,
    pub revision: Hash,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    pub by: Person,
    pub at: Seq,
}
