//! What can be wanted. Who may want it is said in one place, [`Do::whose`]:
//! what only the person may do has no verb for an agent, and is refused here
//! once more.

use serde::{Deserialize, Serialize};

use crate::decision::Wording;
use crate::envelope::Answer;
use crate::evidence::Watch;
use crate::ids::{BranchId, DecisionId, Hash, Millis, OpId, SeatId, TurnId, none};
use crate::limits::{Budget, Policy, WAKES};
use crate::refs::Ref;
use crate::seat::AgentKind;
use crate::stance::{Because, Becomes, Confidence, Say};
use crate::state::{Ground, Mode};
use crate::turn::{Brings, TurnKind};

pub use crate::what::Do;
pub use crate::whose::Whose;

/// One intent: what, in which branch, and under which name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Act {
    #[serde(default = "BranchId::main")]
    pub branch: BranchId,
    /// None: one is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<OpId>,
    /// The same words as before are meant.
    #[serde(default, skip_serializing_if = "none")]
    pub again: bool,
    /// When a phone made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Millis>,
    #[serde(rename = "do")]
    pub what: Do,
}

impl Act {
    pub fn new(what: Do) -> Self {
        Self { branch: BranchId::main(), op: None, again: false, made: None, what }
    }

    pub fn on(mut self, branch: &BranchId) -> Self {
        self.branch = branch.clone();
        self
    }

    pub fn op(mut self, op: &str) -> Self {
        self.op = Some(op.into());
        self
    }

    /// What has to be on the disk, under its hash, before the events of this
    /// act are written: the words that no event has.
    pub fn body(&self) -> Option<(Hash, &Answer)> {
        match &self.what {
            Do::Seal { answer: Some(answer), .. } => Some((answer.hash(), answer)),
            _ => None,
        }
    }
}

impl From<Do> for Act {
    fn from(what: Do) -> Self {
        Self::new(what)
    }
}

/// Everything that is chosen before a Council begins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub objective: String,
    pub mode: Mode,
    /// Think alone first. None: as the mode has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alone: Option<bool>,
    #[serde(default)]
    pub policy: Policy,
    #[serde(default)]
    pub budget: Budget,
    pub seats: Vec<AgentKind>,
    /// NyX may commit for a seat that cannot. Off unless it was ticked.
    #[serde(default)]
    pub commits_for_seats: bool,
    /// Consent to wake. Off unless it was ticked.
    #[serde(default)]
    pub wakes: bool,
    #[serde(default = "wakes")]
    pub wake_limit: u32,
    /// Each company may read what the other's agent publishes.
    #[serde(default)]
    pub shared: bool,
    /// Agents are told who the others are.
    #[serde(default, skip_serializing_if = "none")]
    pub names: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub phone_may_land: bool,
    /// The repository, by the key of its project.
    #[serde(default, skip_serializing_if = "none")]
    pub repository: String,
    #[serde(default, skip_serializing_if = "none")]
    pub ground: Ground,
}

fn wakes() -> u32 {
    WAKES
}

impl Start {
    pub fn new(objective: &str, mode: Mode, seats: &[AgentKind]) -> Self {
        Self {
            objective: objective.to_owned(),
            mode,
            alone: None,
            policy: Policy::default(),
            budget: Budget::default(),
            seats: seats.to_vec(),
            commits_for_seats: false,
            wakes: false,
            wake_limit: WAKES,
            shared: false,
            names: false,
            phone_may_land: false,
            repository: String::new(),
            ground: Ground::default(),
        }
    }
}

/// Which wording is meant: by its number, its hash or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rev {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

impl Rev {
    pub fn hash(hash: &Hash) -> Self {
        Self { n: None, hash: Some(hash.0.clone()) }
    }

    /// Reads what stands behind the `@` of `d3@2#9f2c41`.
    pub fn parse(text: &str) -> Option<Self> {
        let (n, hash) = match text.split_once('#') {
            Some((n, hash)) => (n, Some(hash)),
            None => (text, None),
        };
        let is_hash =
            |h: &str| (6..=64).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit());
        let n = if n.is_empty() { None } else { Some(n.parse().ok()?) };
        match hash {
            Some(hash) if is_hash(hash) => Some(Self { n, hash: Some(hash.to_ascii_lowercase()) }),
            Some(_) => None,
            None => n.map(|n| Self { n: Some(n), hash: None }),
        }
    }
}

/// Reads `d3@2#9f2c41` or `d3`.
pub fn named(text: &str) -> Option<(DecisionId, Rev)> {
    let (id, rev) = match text.split_once('@') {
        Some((id, rev)) => (id, Rev::parse(rev)?),
        None => (text, Rev::default()),
    };
    let id = id.to_ascii_lowercase();
    crate::ids::is_numbered(&id, "dc").then_some((DecisionId(id), rev))
}

/// A stance as it is given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    #[serde(flatten)]
    pub say: Say,
    #[serde(default, skip_serializing_if = "none")]
    pub why: String,
    #[serde(default, skip_serializing_if = "none")]
    pub because: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Because>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
}

impl From<Say> for Signature {
    fn from(say: Say) -> Self {
        Self { say, why: String::new(), because: Vec::new(), reason: None, confidence: None }
    }
}

/// A turn as it is given.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<DecisionId>,
    #[serde(default)]
    pub kind: TurnKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<SeatId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub re: Option<TurnId>,
    pub text: String,
    #[serde(default, skip_serializing_if = "none")]
    pub cites: Vec<Ref>,
    #[serde(default, skip_serializing_if = "none")]
    pub brings: Brings,
}

/// A new point of the plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub title: String,
    /// None: its words are still to be found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wording: Option<Wording>,
    #[serde(default, skip_serializing_if = "none")]
    pub rests_on: Vec<DecisionId>,
    /// Turns it was said in first.
    #[serde(default, skip_serializing_if = "none")]
    pub turns: Vec<TurnId>,
    /// Points that it puts together.
    #[serde(default, skip_serializing_if = "none")]
    pub parents: Vec<String>,
}

/// What may be changed of a decision beside its wording.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Links {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rests_on: Option<Vec<DecisionId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wires: Option<Vec<Watch>>,
    /// Only by the person: who has to answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circle: Option<Vec<SeatId>>,
    /// Only by the person: what the concern of a seat becomes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concern: Option<(SeatId, Becomes)>,
    /// Only by the person: a suggestion is taken up.
    #[serde(skip_serializing_if = "none")]
    pub take_up: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wording_is_named_by_number_and_hash() {
        let (id, rev) = named("d3@2#9f2c41").unwrap();
        assert_eq!((id.as_str(), rev.n, rev.hash.as_deref()), ("d3", Some(2), Some("9f2c41")));
        assert_eq!(named("C1@4").unwrap().1, Rev { n: Some(4), hash: None });
        assert_eq!(named("d3").unwrap().1, Rev::default());
        for bad in ["d3@", "d3@x", "d3@2#xyz", "d3@2#9f", "t3@1", "@2"] {
            assert!(named(bad).is_none(), "{bad}");
        }
    }
}
