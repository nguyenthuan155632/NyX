//! Branches of a discussion: another way from some moment, beside the talk it
//! came from. It has no files and is no branch of Git.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::ids::{BranchId, DecisionId, EvidenceId, SeatId, Seq, none};
use crate::refs::Ref;
use crate::state::State;

/// Who talks in it. An agent cannot forget, so this is the real question.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    /// With a brief of what was known then.
    #[default]
    NewSessions,
    /// The talk it came from rests meanwhile.
    SameSessions,
    /// This one goes on, the others are new.
    OneSeat(SeatId),
}

impl Who {
    /// If `seat` has the same session as in the parent.
    pub fn shares(self, seat: SeatId) -> bool {
        match self {
            Self::NewSessions => false,
            Self::SameSessions => true,
            Self::OneSeat(one) => one == seat,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchState {
    #[default]
    Open,
    Resting,
    /// Set aside. It is kept as long as the Council.
    Archived(String),
    /// What differs was taken over.
    Merged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub id: BranchId,
    /// A question, mostly.
    pub name: String,
    pub parent: BranchId,
    /// The last event it shares with its parent.
    pub at: Seq,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Ref>,
    #[serde(default)]
    pub who: Who,
    #[serde(default, skip_serializing_if = "none")]
    pub state: BranchState,
}

impl Branch {
    /// The one that every Council begins with.
    pub fn main() -> Self {
        Self {
            id: BranchId::main(),
            name: String::new(),
            parent: BranchId::main(),
            at: 0,
            from: None,
            who: Who::SameSessions,
            state: BranchState::Open,
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, BranchState::Open)
    }

    pub fn is_over(&self) -> bool {
        matches!(self.state, BranchState::Archived(_) | BranchState::Merged)
    }
}

/// What differs between two branches, or two moments. Only ids and hashes are
/// compared: no judgement.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Comparison {
    /// Points that are in both with the same wording.
    pub same: usize,
    pub differ: Vec<Differs>,
    pub only_first: Vec<DecisionId>,
    pub only_second: Vec<DecisionId>,
    /// Evidence that only one of them has.
    pub evidence_first: Vec<EvidenceId>,
    pub evidence_second: Vec<EvidenceId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Differs {
    pub decision: DecisionId,
    pub first: String,
    pub second: String,
    /// The wording is the same, and how it stands is not.
    pub only_standing: bool,
}

/// `=`: two states side by side.
pub fn compare(first: &State, second: &State) -> Comparison {
    let mut out = Comparison::default();
    for one in &first.decisions {
        let Some(other) = second.decision(&one.id) else {
            out.only_first.push(one.id.clone());
            continue;
        };
        let words = one.now().map(|r| &r.hash) == other.now().map(|r| &r.hash);
        let stands = first.word(one).sign() == second.word(other).sign();
        if words && stands {
            out.same += 1;
        } else {
            out.differ.push(Differs {
                decision: one.id.clone(),
                first: one.text().to_owned(),
                second: other.text().to_owned(),
                only_standing: words,
            });
        }
    }
    let known: BTreeSet<_> = first.decisions.iter().map(|d| &d.id).collect();
    out.only_second =
        second.decisions.iter().map(|d| &d.id).filter(|d| !known.contains(d)).cloned().collect();
    let evidence = |of: &State, not: &State| {
        let other: BTreeSet<_> = not.evidence.iter().map(|e| &e.id).collect();
        of.evidence
            .iter()
            .filter(|e| !e.private && !other.contains(&e.id))
            .map(|e| e.id.clone())
            .collect()
    };
    out.evidence_first = evidence(first, second);
    out.evidence_second = evidence(second, first);
    out
}
