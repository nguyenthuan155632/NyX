//! Answers that are kept sealed until a condition is met.
//!
//! What is in a closed envelope is in no event and in no state: there is only
//! its hash. The text is kept beside ([`Act::body`](crate::Act::body) has what
//! to write before the event, [`Council::hold`](crate::Council::hold) takes it
//! in), and goes into the event `opened` when the envelope opens.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::canon;
use crate::claim::Proposal;
use crate::ids::{ClaimId, DecisionId, EnvelopeId, Hash, Millis, SeatId, Seq, TaskId, none};
use crate::refs::Ref;
use crate::seat::Knowledge;
use crate::stance::{Because, Confidence, Say};

/// What is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asked {
    Proposal,
    Map,
    Opinion,
    Reconsider,
    Split,
    Review,
    /// The person, of two results without names.
    Judgement,
    /// A deadlock: its own position, in two sentences.
    Position,
    /// If its position, or the objection to it, was given fairly.
    Fair,
    /// The one objection that it would not give up.
    Objection,
    /// To defend the side of the other, in a turn that all can read.
    Sides,
    /// To break the plan.
    Challenge,
    /// The checks of the joined tree failed: whose task is it?
    Whose,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Opens {
    #[default]
    AllIn,
    Person,
    OneIn,
}

/// How a claim of the other stands to one of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Same {
    Same,
    Part,
    Conflicts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    pub mine: ClaimId,
    pub theirs: ClaimId,
    pub is: Same,
    /// What both are about, as a noun or a question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A piece of work as one agent would cut it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// A word by which `needs` of this answer names it.
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<SeatId>,
    #[serde(default, skip_serializing_if = "none")]
    pub carries_out: Vec<DecisionId>,
    #[serde(default, skip_serializing_if = "none")]
    pub contracts: Vec<DecisionId>,
    #[serde(default, skip_serializing_if = "none")]
    pub needs: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub area: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub done_when: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub why: String,
}

/// What is in an envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Proposal(Proposal),
    Map(Vec<Relation>),
    Opinion {
        choice: String,
        #[serde(default)]
        why: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<Confidence>,
        /// Where it stands now, if the question is about a wording.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        say: Option<Say>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<Because>,
        #[serde(default, skip_serializing_if = "none")]
        because: Vec<Ref>,
    },
    Reconsider {
        same: bool,
        #[serde(default)]
        why: String,
    },
    Split(Vec<Piece>),
    Review {
        text: String,
    },
    Judgement {
        /// `X`, `Y`, or parts of both.
        winner: String,
        #[serde(default)]
        why: String,
    },
    Position {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence: Option<Ref>,
        #[serde(default)]
        would_change_if: String,
        /// If it can be changed later, when it turns out to be wrong.
        #[serde(default)]
        if_wrong: String,
    },
    Fair {
        fair: bool,
        #[serde(default)]
        why: String,
    },
    Objection {
        text: String,
    },
    /// "I found nothing" is an answer, as good as another.
    Found {
        #[serde(default)]
        text: Option<String>,
    },
    Whose {
        task: TaskId,
        #[serde(default)]
        why: String,
    },
}

impl Answer {
    pub fn fits(&self, asked: Asked) -> bool {
        matches!(
            (self, asked),
            (Self::Proposal(_), Asked::Proposal)
                | (Self::Map(_), Asked::Map)
                | (Self::Opinion { .. }, Asked::Opinion)
                | (Self::Reconsider { .. }, Asked::Reconsider)
                | (Self::Split(_), Asked::Split)
                | (Self::Review { .. }, Asked::Review)
                | (Self::Judgement { .. }, Asked::Judgement)
                | (Self::Position { .. }, Asked::Position)
                | (Self::Fair { .. }, Asked::Fair)
                | (Self::Objection { .. }, Asked::Objection)
                | (Self::Found { .. }, Asked::Challenge)
                | (Self::Whose { .. }, Asked::Whose)
        )
    }

    pub fn hash(&self) -> Hash {
        canon::hash(self)
    }
}

/// How free an answer was, made by NyX from what it gave to that seat. For the
/// person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knew {
    #[serde(default, skip_serializing_if = "none")]
    pub session: Knowledge,
    /// Turns of this topic that it had.
    #[serde(default, skip_serializing_if = "none")]
    pub turns: u32,
    /// Rounds of the same question that it had seen.
    #[serde(default, skip_serializing_if = "none")]
    pub rounds: u32,
    /// After private advice.
    #[serde(default, skip_serializing_if = "none")]
    pub advice: bool,
    /// It came when the others were open.
    #[serde(default, skip_serializing_if = "none")]
    pub late: bool,
}

/// One answer, as long as nobody may read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub hash: Hash,
    pub knew: Knew,
    /// The number of the objective it was written for.
    pub objective: u32,
    /// How often it was sealed anew.
    #[serde(default, skip_serializing_if = "none")]
    pub again: u32,
    pub at: Seq,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub at: Seq,
    pub by: Actor,
    #[serde(default, skip_serializing_if = "none")]
    pub missing: Vec<SeatId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub id: EnvelopeId,
    pub asks: Asked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<DecisionId>,
    /// Who has to answer.
    pub from: Vec<SeatId>,
    #[serde(default)]
    pub opens: Opens,
    #[serde(default, skip_serializing_if = "none")]
    pub question: String,
    /// What only one of them is asked.
    #[serde(default, skip_serializing_if = "none")]
    pub each: BTreeMap<SeatId, String>,
    #[serde(default, skip_serializing_if = "none")]
    pub round: u32,
    #[serde(default, skip_serializing_if = "none")]
    pub sealed: BTreeMap<SeatId, Sealed>,
    /// Sealed for an earlier objective: kept aside until its author confirms it
    /// or writes another.
    #[serde(default, skip_serializing_if = "none")]
    pub earlier: BTreeMap<SeatId, Sealed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened: Option<Opened>,
    /// What was in it. Empty while it is closed.
    #[serde(default, skip_serializing_if = "none")]
    pub answers: BTreeMap<SeatId, Answer>,
    /// Claims that the person keeps back from the others.
    #[serde(default, skip_serializing_if = "none")]
    pub held_back: BTreeMap<SeatId, Vec<ClaimId>>,
    /// Given up before it opened.
    #[serde(default, skip_serializing_if = "none")]
    pub dropped: bool,
    pub at: Seq,
    #[serde(default, skip_serializing_if = "none")]
    pub time: Millis,
}

impl Envelope {
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    /// If it still waits for answers.
    pub fn is_closed(&self) -> bool {
        !self.is_open() && !self.dropped
    }

    /// If everyone who has to answer did.
    pub fn is_full(&self) -> bool {
        let given = |seat: &SeatId| self.sealed.contains_key(seat);
        match self.opens {
            Opens::AllIn => self.from.iter().all(given),
            Opens::OneIn => self.from.iter().any(given),
            Opens::Person => false,
        }
    }

    pub fn proposals(&self) -> impl Iterator<Item = (SeatId, &Proposal)> {
        self.answers.iter().filter_map(|(seat, answer)| match answer {
            Answer::Proposal(p) => Some((*seat, p)),
            _ => None,
        })
    }
}
