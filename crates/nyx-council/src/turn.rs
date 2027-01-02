//! What is said: turns, notes to one, and who has the turn.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::ids::{DecisionId, Millis, NoteId, SeatId, Seq, TurnId, none};
use crate::refs::Ref;

/// Chosen by who writes, and shown as a word before the text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnKind {
    /// Open talk needs no kind.
    #[default]
    Talk,
    Claim,
    Counter,
    Question,
    Answer,
    Evidence,
    Proposal,
    Concede,
    Narrow,
    /// The person lets an open talk that rests go on. It has no text.
    GoOn,
}

/// What is new in a turn. NyX checks the form, not the sense.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Brings {
    Evidence,
    Claim,
    Stance,
    Narrower,
    Answer,
    /// Always allowed, and honest.
    #[default]
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub id: TurnId,
    pub by: Actor,
    #[serde(default)]
    pub kind: TurnKind,
    /// None: open talk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<DecisionId>,
    /// Who is addressed. All may read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<SeatId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub re: Option<TurnId>,
    pub text: String,
    #[serde(default, skip_serializing_if = "none")]
    pub cites: Vec<Ref>,
    #[serde(default, skip_serializing_if = "none")]
    pub brings: Brings,
    #[serde(default, skip_serializing_if = "none")]
    pub idea: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub guided: bool,
    /// Switch sides: not its own opinion.
    #[serde(default, skip_serializing_if = "none")]
    pub assigned: bool,
    /// Set by the fold.
    #[serde(default, skip_serializing_if = "none")]
    pub at: Seq,
    #[serde(default, skip_serializing_if = "none")]
    pub time: Millis,
}

/// A word between the person and one agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: NoteId,
    pub seat: SeatId,
    /// From the agent to the person: a question for nobody else.
    #[serde(default, skip_serializing_if = "none")]
    pub asks: bool,
    /// None: typed in the terminal of the agent. NyX keeps only that it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<DecisionId>,
    /// What of it the person gave to all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub occupant: usize,
    #[serde(default, skip_serializing_if = "none")]
    pub at: Seq,
}

/// Why a topic was ended by rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndWhy {
    NothingNew,
    SameText,
    Turns,
    Rounds,
    /// An agent said that its objection is final.
    Final,
    Time,
}

/// The talk about one decision.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    /// Who writes next. None: whoever comes first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<SeatId>,
    /// Turns since the topic began, or went on by the word of the person.
    #[serde(default, skip_serializing_if = "none")]
    pub used: BTreeMap<SeatId, u32>,
    /// Turns in a row that brought nothing.
    #[serde(default, skip_serializing_if = "none")]
    pub nothing: u32,
    /// Envelopes about it since a stance changed.
    #[serde(default, skip_serializing_if = "none")]
    pub rounds: u32,
    #[serde(default, skip_serializing_if = "none")]
    pub frozen: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<EndWhy>,
    /// Who still has to defend the side of the other.
    #[serde(default, skip_serializing_if = "none")]
    pub sides: Vec<SeatId>,
    /// Switching sides is for once.
    #[serde(default, skip_serializing_if = "none")]
    pub switched: bool,
    /// They look for a third idea: what it costs has to be said.
    #[serde(default, skip_serializing_if = "none")]
    pub third: bool,
}

/// The open talk.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<SeatId>,
    /// Turns of agents after the last word of the person.
    #[serde(default, skip_serializing_if = "none")]
    pub since_person: u32,
}
