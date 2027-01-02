//! The state of one branch: the fold over the events of its parent up to the
//! point where it began, and then its own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::blind::Blind;
use crate::claim::Claim;
use crate::decision::Decision;
use crate::envelope::{Asked, Envelope};
use crate::event::Wants;
use crate::evidence::{Evidence, Experiment};
use crate::ids::{
    Commit, DecisionId, EnvelopeId, EvidenceId, ExperimentId, Hash, MemId, Millis, NoteId, OpId,
    PartId, SeatId, Seq, TaskId, TurnId, WaitId, none,
};
use crate::inbox::Inbox;
use crate::limits::{Budget, Policy};
use crate::refs::Ref;
use crate::seat::Seat;
use crate::task::{Check, CommitApproval, JoinedTree, Joining, Landing, Task, TaskReview};
use crate::turn::{Note, Talk, Topic, Turn};

/// A list of phases, and what holds in them. The data is the same in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Debate,
    Build,
    Explore,
    Blind,
}

impl Mode {
    /// If they think alone before anything is said, unless the person says
    /// otherwise.
    pub fn begins_alone(self) -> bool {
        self != Self::Explore
    }
}

/// What most of the work is. What may be done is looked at for each decision
/// and each task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Forming,
    Alone,
    Revealed,
    Talking,
    Approval,
    Building,
    Joining,
    Review,
    Judging,
    Result,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Objective {
    /// Counted up with each change, also with one back to the old words.
    pub n: u32,
    pub text: String,
    pub at: Seq,
}

/// Where Git stands. The commits are kept beside the plan and in no hash;
/// `line` and `touched` count up when Git moves in a way that matters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ground {
    pub base: Commit,
    /// The full name of the branch to land on, `refs/heads/main`.
    pub target: String,
    pub tip: Commit,
    #[serde(skip_serializing_if = "none")]
    pub line: u32,
    #[serde(skip_serializing_if = "none")]
    pub touched: BTreeMap<TaskId, u32>,
}

/// What may be carried out: one revision of the plan, by its parts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub plan: Hash,
    /// For people: plan 3.
    pub n: u32,
    pub parts: BTreeMap<PartId, Hash>,
    pub ground: Ground,
    pub by: Actor,
    /// Renewed by this rule, and not approved by the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub op: OpId,
    pub at: Seq,
    pub time: Millis,
}

/// An act that waits until the person says who it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsure {
    pub id: WaitId,
    pub seat: SeatId,
    pub wants: Wants,
    pub at: Seq,
}

/// A worktree of a seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub branch: String,
    pub from: Commit,
}

/// A commit for a seat that was begun and not ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committing {
    pub task: TaskId,
    pub parent: Commit,
    pub tree: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub mode: Mode,
    pub phase: Phase,
    /// All there were. The last one holds.
    pub objective: Vec<Objective>,
    pub policy: Policy,
    pub budget: Budget,
    pub commits_for_seats: bool,
    pub seats: Vec<Seat>,
    pub envelopes: Vec<Envelope>,
    pub decisions: Vec<Decision>,
    pub topics: BTreeMap<DecisionId, Topic>,
    pub talk: Talk,
    pub turns: Vec<Turn>,
    pub notes: Vec<Note>,
    pub evidence: Vec<Evidence>,
    pub experiments: Vec<Experiment>,
    pub tasks: Vec<Task>,
    pub checks: Vec<Check>,
    pub inbox: BTreeMap<SeatId, Inbox>,
    pub approvals: Vec<Approval>,
    pub ground: Ground,
    pub frozen: bool,
    #[serde(skip_serializing_if = "none")]
    pub unsure: Vec<Unsure>,
    #[serde(skip_serializing_if = "none")]
    pub trees: BTreeMap<SeatId, Place>,
    #[serde(skip_serializing_if = "none")]
    pub may_commit: BTreeMap<TaskId, CommitApproval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub committing: Option<Committing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joining: Option<Joining>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joined: Option<JoinedTree>,
    /// Joins in a row that did not go.
    #[serde(skip_serializing_if = "none")]
    pub join_failed: u32,
    #[serde(skip_serializing_if = "none")]
    pub reviews: Vec<TaskReview>,
    #[serde(skip_serializing_if = "none")]
    pub review_rounds: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landed: Option<Landing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blind: Option<Blind>,
    /// When someone was asked to break the plan. Once for each plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challenged: Option<Seq>,
    #[serde(skip_serializing_if = "none")]
    pub recalled: Vec<(SeatId, MemId)>,
    #[serde(skip_serializing_if = "none")]
    pub kept: Vec<(DecisionId, MemId)>,
}

impl State {
    pub fn seat(&self, id: SeatId) -> Option<&Seat> {
        self.seats.iter().find(|s| s.id == id)
    }

    pub fn objective(&self) -> Option<&Objective> {
        self.objective.last()
    }

    /// Its number, from 1.
    pub fn objective_n(&self) -> u32 {
        self.objective.last().map_or(0, |o| o.n)
    }

    pub fn decision(&self, id: &DecisionId) -> Option<&Decision> {
        self.decisions.iter().find(|d| d.id == *id)
    }

    pub fn task(&self, id: &TaskId) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == *id)
    }

    pub fn turn(&self, id: &TurnId) -> Option<&Turn> {
        self.turns.iter().find(|t| t.id == *id)
    }

    pub fn note(&self, id: &NoteId) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == *id)
    }

    pub fn evidence(&self, id: &EvidenceId) -> Option<&Evidence> {
        self.evidence.iter().find(|e| e.id == *id)
    }

    pub fn experiment(&self, id: &ExperimentId) -> Option<&Experiment> {
        self.experiments.iter().find(|x| x.id == *id)
    }

    pub fn envelope(&self, id: &EnvelopeId) -> Option<&Envelope> {
        self.envelopes.iter().find(|e| e.id == *id)
    }

    /// The envelope of this kind that still waits for answers.
    pub fn waiting(&self, asks: Asked) -> Option<&Envelope> {
        self.envelopes.iter().rev().find(|e| e.asks == asks && e.is_closed())
    }

    /// If they think alone: proposals are asked for, and not shown yet.
    pub fn is_sealed(&self) -> bool {
        self.waiting(Asked::Proposal).is_some()
    }

    /// If what was joined last passed the checks of the plan. Where the plan has
    /// none there is nothing to pass.
    pub fn is_checked(&self) -> bool {
        self.joined.as_ref().is_some_and(|j| {
            j.passed == Some(true) || (j.passed.is_none() && self.checks.is_empty())
        })
    }

    /// If its owner may go back to a task that is joined: a review found
    /// something, or the checks failed.
    pub fn is_to_repair(&self, task: &TaskId) -> bool {
        let review = self.reviews.iter().all(|r| r.open.is_some())
            && self.reviews.iter().any(|r| r.task == *task && r.open.unwrap_or(0) > 0);
        review || self.joined.as_ref().is_some_and(|j| j.passed == Some(false))
    }

    pub fn claim(&self, id: &str) -> Option<(SeatId, &Claim)> {
        self.envelopes
            .iter()
            .flat_map(|e| e.proposals())
            .find_map(|(seat, p)| p.claims.iter().find(|c| c.id.0 == id).map(|c| (seat, c)))
    }

    /// Whose claim it is, if the person kept it back from the others.
    pub fn held_back(&self, id: &crate::ids::ClaimId) -> Option<SeatId> {
        let all = self.envelopes.iter().flat_map(|e| &e.held_back);
        all.filter(|(_, claims)| claims.contains(id)).map(|(seat, _)| *seat).next()
    }

    /// Seats that are asked when nothing else is said.
    pub fn members(&self) -> Vec<SeatId> {
        self.seats.iter().filter(|s| s.is_member()).map(|s| s.id).collect()
    }

    /// The latest approval. What it says of each part is compared whenever it
    /// is asked ([`crate::plan`]).
    pub fn approval(&self) -> Option<&Approval> {
        self.approvals.last()
    }

    /// Notes of the person to whoever sits in `seat` now.
    pub fn advice(&self, seat: SeatId) -> impl Iterator<Item = &Note> {
        let who = self.seat(seat).map_or(0, |s| s.who());
        self.notes.iter().filter(move |n| n.seat == seat && !n.asks && n.occupant == who)
    }

    /// If `what` names something that is there, as far as all may know.
    pub fn has(&self, what: &Ref) -> bool {
        match what {
            Ref::Claim(id) => self.claim(id.as_str()).is_some(),
            Ref::Turn(id) => self.turn(id).is_some(),
            Ref::Evidence(id) => self.evidence(id).is_some(),
            Ref::Decision(id) => self.decision(id).is_some(),
            _ => true,
        }
    }

    /// The topic of a decision, or an empty one while nobody spoke of it.
    pub fn topic(&self, id: &DecisionId) -> Topic {
        self.topics.get(id).cloned().unwrap_or_default()
    }
}
