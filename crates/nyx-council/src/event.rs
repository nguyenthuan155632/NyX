//! Everything that happens, one after another. The state is what comes out
//! when these are applied.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::act::{Act, Start};
use crate::actor::Actor;
use crate::branch::Branch;
use crate::claim::Claim;
use crate::decision::{Idea, Joined, Wording};
use crate::envelope::{Answer, Asked, Knew, Opens};
use crate::evidence::{Evidence, Experiment, Ran, Watch, Would};
use crate::ids::{
    BranchId, ClaimId, Commit, CouncilId, DecisionId, EnvelopeId, ExperimentId, Hash, ItemId,
    MemId, Millis, NoteId, OpId, PageId, PartId, SeatId, Seq, TaskId, TurnId, WaitId, none,
};
use crate::inbox::CancelWhy;
use crate::limits::{Budget, Policy, RingWhy};
use crate::refs::Ref;
use crate::seat::{AgentKind, Occupant, Sure};
use crate::stance::{Because, Becomes, Confidence, Say};
use crate::state::{Mode, Phase};
use crate::task::{Check, CommitApproval, Joining, Landing, Made, Task, TaskState};
use crate::turn::{EndWhy, Turn};

/// The version of the log that this reads and writes.
pub const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub v: u32,
    pub seq: Seq,
    pub at: Millis,
    pub by: Actor,
    pub op: OpId,
    /// Left out for the main talk.
    #[serde(default = "BranchId::main", skip_serializing_if = "BranchId::is_main")]
    pub branch: BranchId,
    #[serde(flatten)]
    pub body: Body,
}

macro_rules! bodies {
    ($($(#[$about:meta])* $name:ident = $word:literal { $($(#[$attr:meta])* $field:ident: $type:ty,)* })*) => {
        /// What happened.
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[allow(clippy::large_enum_variant)]
        pub enum Body {
            $($(#[$about])* #[serde(rename = $word)] $name { $($(#[$attr])* $field: $type,)* },)*
        }

        impl Body {
            /// As it stands in the log.
            pub fn kind(&self) -> &'static str {
                match self { $(Self::$name { .. } => $word,)* }
            }

            /// All kinds that this version knows.
            pub const KINDS: &'static [&'static str] = &[$($word),*];
        }
    };
}

bodies! {
    // Council
    Created = "created" {
        council: CouncilId,
        #[serde(flatten)]
        start: Box<Start>,
        /// `X` and `Y` of a blind comparison, drawn at random.
        #[serde(default, skip_serializing_if = "none")]
        letters: BTreeMap<SeatId, String>,
        #[serde(default, skip_serializing_if = "none")]
        order: Vec<SeatId>,
    }
    ObjectiveChanged = "objective_changed" { text: String, }
    ModeChanged = "mode_changed" {
        mode: Mode,
        #[serde(default, skip_serializing_if = "none")]
        letters: BTreeMap<SeatId, String>,
        #[serde(default, skip_serializing_if = "none")]
        order: Vec<SeatId>,
    }
    PolicyChanged = "policy_changed" { policy: Policy, budget: Budget, }
    PhaseBegan = "phase" { to: Phase, }
    Paused = "paused" {
        /// NyX came back after a stop, and nothing goes on by itself.
        #[serde(default, skip_serializing_if = "none")]
        interrupted: bool,
    }
    Resumed = "resumed" {}
    Closed = "closed" {}
    WakesSet = "wakes_set" {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allowed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seats: Option<Vec<SeatId>>,
    }
    Rung = "rung" { seat: SeatId, #[serde(default)] why: RingWhy, }

    // Ground
    TargetMoved = "target_moved" {
        tip: Commit,
        #[serde(default, skip_serializing_if = "none")]
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "none")]
        rewritten: bool,
        /// Where the worktrees start from now, if that changed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<Commit>,
    }
    TargetNamed = "target_named" {
        name: String,
        tip: Commit,
        contains_base: bool,
        #[serde(default, skip_serializing_if = "none")]
        files: Vec<String>,
    }

    // Members
    Invited = "invited" { seat: SeatId, agent: AgentKind, code: String, until: Millis, }
    JoinedIn = "joined" {
        seat: SeatId,
        #[serde(flatten)]
        occupant: Occupant,
        #[serde(default, skip_serializing_if = "none")]
        sure: Sure,
    }
    SureChanged = "sure_changed" { seat: SeatId, sure: Sure, }
    /// An act that binds, by someone known by its own word only. It counts for
    /// nothing until the person says who it was.
    Unsure = "unsure" { id: WaitId, seat: SeatId, wants: Box<Wants>, }
    Vouched = "vouched" { id: WaitId, yes: bool, }
    Lost = "lost" { seat: SeatId, #[serde(default)] why: String, }
    Returned = "returned" { seat: SeatId, #[serde(default, skip_serializing_if = "none")] sure: Sure, }
    /// The seat is free for someone new.
    Replaced = "replaced" { seat: SeatId, agent: AgentKind, #[serde(default)] why: String, }
    Left = "left" { seat: SeatId, }

    // Envelopes
    AskedFor = "asked" {
        id: EnvelopeId,
        asks: Asked,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<DecisionId>,
        from: Vec<SeatId>,
        #[serde(default)]
        opens: Opens,
        #[serde(default, skip_serializing_if = "none")]
        question: String,
        #[serde(default, skip_serializing_if = "none")]
        each: BTreeMap<SeatId, String>,
        #[serde(default, skip_serializing_if = "none")]
        round: u32,
    }
    SealedUp = "sealed" {
        envelope: EnvelopeId,
        /// None: the person, who judges.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<SeatId>,
        hash: Hash,
        #[serde(default, skip_serializing_if = "none")]
        knew: Knew,
        /// Only of the person: nobody else is asked, and it is opened at once.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<Box<Answer>>,
    }
    OpenedUp = "opened" {
        envelope: EnvelopeId,
        #[serde(default, skip_serializing_if = "none")]
        missing: Vec<SeatId>,
        answers: BTreeMap<SeatId, Answer>,
        /// One that came when the others were open.
        #[serde(default, skip_serializing_if = "none")]
        late: bool,
        /// Given up, without a word of what was in it.
        #[serde(default, skip_serializing_if = "none")]
        dropped: bool,
    }
    HeldBack = "held_back" { envelope: EnvelopeId, seat: SeatId, claims: Vec<ClaimId>, }

    // Plan
    DecisionAdded = "decision_added" {
        id: DecisionId,
        title: String,
        #[serde(default, flatten, skip_serializing_if = "Option::is_none")]
        wording: Option<Wording>,
        #[serde(default, skip_serializing_if = "none")]
        rests_on: Vec<DecisionId>,
        #[serde(default, skip_serializing_if = "none")]
        claims: BTreeMap<SeatId, Vec<ClaimId>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        joined: Option<Joined>,
        #[serde(default, skip_serializing_if = "none")]
        parents: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn: Option<TurnId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
        #[serde(default, skip_serializing_if = "none")]
        misses: Vec<String>,
        #[serde(default, skip_serializing_if = "none")]
        suggested: bool,
    }
    Reworded = "reworded" {
        decision: DecisionId,
        #[serde(flatten)]
        wording: Wording,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "none")]
        parents: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        idea: Option<Idea>,
    }
    Split = "split" { decision: DecisionId, into: Vec<DecisionId>, }
    /// What belongs to a decision beside its wording.
    Linked = "linked" {
        decision: DecisionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rests_on: Option<Vec<DecisionId>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        circle: Option<Vec<SeatId>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wires: Option<Vec<Watch>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suggested: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wants_evidence: Option<bool>,
        /// What the concern of a seat becomes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        concern: Option<(SeatId, Becomes)>,
    }
    Stood = "stood" {
        decision: DecisionId,
        revision: Hash,
        #[serde(flatten)]
        say: Say,
        #[serde(default, skip_serializing_if = "none")]
        why: String,
        #[serde(default, skip_serializing_if = "none")]
        because: Vec<Ref>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<Because>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confidence: Option<Confidence>,
        #[serde(default, skip_serializing_if = "none")]
        guided: bool,
    }
    Ruled = "ruled" {
        decision: DecisionId,
        revision: Hash,
        yes: bool,
        /// Put off: neither yes nor no.
        #[serde(default, skip_serializing_if = "none")]
        later: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    }
    Reopened = "reopened" {
        decision: DecisionId,
        why: String,
        #[serde(default, skip_serializing_if = "none")]
        refs: Vec<Ref>,
    }
    ReplacedBy = "replaced_by" { decision: DecisionId, by: DecisionId, }
    /// By the person: what was decided holds as it is.
    Confirmed = "confirmed" { decision: DecisionId, revision: Hash, }
    ChecksSet = "checks_set" { checks: Vec<Check>, }

    // Talk
    Said = "turn" {
        #[serde(flatten)]
        turn: Turn,
    }
    /// An idea, or not one any more.
    Marked = "marked" { turn: TurnId, idea: bool, }
    Noted = "noted" {
        id: NoteId,
        seat: SeatId,
        #[serde(default, skip_serializing_if = "none")]
        asks: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<DecisionId>,
    }
    Published = "published" {
        /// A note or a piece of evidence.
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    }
    Frozen = "frozen" {
        /// None: the whole Council.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<DecisionId>,
        on: bool,
    }
    TopicEnded = "topic_ended" { decision: DecisionId, why: EndWhy, }

    // Evidence
    Attached = "attached" {
        #[serde(flatten)]
        evidence: Evidence,
    }
    ExperimentDrafted = "experiment_drafted" {
        #[serde(flatten)]
        experiment: Experiment,
    }
    ExperimentSigned = "experiment_signed" {
        id: ExperimentId,
        seat: SeatId,
        #[serde(flatten)]
        would: Would,
    }
    ExperimentBegan = "experiment_began" { id: ExperimentId, seat: SeatId, }
    ExperimentEnded = "experiment_ended" {
        id: ExperimentId,
        seat: SeatId,
        #[serde(flatten)]
        ran: Ran,
    }
    Tripped = "tripped" { decision: DecisionId, watch: Watch, why: String, }

    // Build
    TaskAdded = "task_added" {
        #[serde(flatten)]
        task: Task,
    }
    TaskChanged = "task_state" {
        task: TaskId,
        state: TaskState,
        #[serde(default, skip_serializing_if = "none")]
        now: String,
        /// What it was done for: its hash in the plan of then.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        done_for: Option<Hash>,
        #[serde(default, skip_serializing_if = "none")]
        files: Vec<String>,
    }
    AreaChanged = "area_changed" {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        area: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        owner: Option<SeatId>,
    }
    Strayed = "strayed" { task: TaskId, files: Vec<String>, }
    TreeMade = "tree_made" { seat: SeatId, path: String, branch: String, from: Commit, }
    TreeRemoved = "tree_removed" { seat: SeatId, path: String, }
    JoinBegan = "join_began" {
        #[serde(flatten)]
        joining: Joining,
    }
    JoinEnded = "join_ended" {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit: Option<Commit>,
        /// Files that did not go together.
        #[serde(default, skip_serializing_if = "none")]
        conflicts: Vec<String>,
        /// Whose change came later, so who repairs it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repairs: Option<SeatId>,
        /// It was done before a crash, and is written only now.
        #[serde(default, skip_serializing_if = "none")]
        found: bool,
    }
    CommitApproved = "commit_approved" {
        #[serde(flatten)]
        approval: CommitApproval,
    }
    CommitBegan = "commit_began" { task: TaskId, parent: Commit, tree: String, }
    CommitEnded = "commit_ended" {
        task: TaskId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        made: Option<Made>,
        #[serde(default, skip_serializing_if = "none")]
        why: String,
        #[serde(default, skip_serializing_if = "none")]
        found: bool,
    }
    CommitSeen = "commit_seen" {
        task: TaskId,
        #[serde(flatten)]
        made: Made,
    }
    ReviewBegan = "review_began" { review: String, task: TaskId, by: SeatId, }
    ReviewEnded = "review_ended" { review: String, open: u32, }
    LandBegan = "land_began" {
        #[serde(flatten)]
        landing: Landing,
    }
    LandFailed = "land_failed" { why: String, }
    Landed = "landed" {
        #[serde(flatten)]
        landing: Landing,
        #[serde(default, skip_serializing_if = "none")]
        found: bool,
    }

    // Branches, approval
    Forked = "forked" {
        #[serde(flatten)]
        fork: Branch,
    }
    BranchRested = "branch_rested" { id: BranchId, rests: bool, }
    BranchArchived = "branch_archived" {
        id: BranchId,
        #[serde(default)]
        why: String,
        #[serde(default, skip_serializing_if = "none")]
        merged: bool,
    }
    TakenOver = "taken_over" {
        from: BranchId,
        decision: DecisionId,
        revision: Hash,
        /// What it is here.
        into: DecisionId,
        /// It is here already with another wording: that of the branch stands
        /// beside it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rival: Option<Wording>,
    }
    Approved = "approved" {
        plan: Hash,
        n: u32,
        parts: BTreeMap<PartId, Hash>,
    }
    Renewed = "renewed" {
        plan: Hash,
        n: u32,
        parts: BTreeMap<PartId, Hash>,
        /// The rule that allowed it. It is never an approval of the person.
        rule: String,
    }

    // Memory
    Recalled = "recalled" { records: Vec<MemId>, }
    Kept = "kept" { records: Vec<(DecisionId, MemId)>, }

    // Delivery
    Delivered = "delivered" {
        seat: SeatId,
        page: PageId,
        items: Vec<ItemId>,
        #[serde(default, skip_serializing_if = "none")]
        typed: bool,
    }
    Acknowledged = "acknowledged" {
        seat: SeatId,
        page: PageId,
        #[serde(default, skip_serializing_if = "none")]
        typed: bool,
    }
    Cancelled = "cancelled" { seat: SeatId, items: Vec<ItemId>, why: CancelWhy, }
}

/// What someone wanted to do that is not known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
// It is always in a box already.
#[allow(clippy::large_enum_variant)]
pub enum Wants {
    Act(Act),
    /// To seal something: its words are kept apart, as those of any envelope.
    Seal {
        envelope: EnvelopeId,
        hash: Hash,
    },
}

/// A claim with the name that the coordinator gives it.
pub(crate) fn name_claims(seat: SeatId, from: usize, claims: &mut [Claim]) {
    for (i, claim) in claims.iter_mut().enumerate() {
        claim.id = ClaimId(format!("{seat}.{}", from + i + 1));
    }
}
