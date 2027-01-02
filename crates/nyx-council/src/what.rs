//! Everything that can be wanted, in the order of who may want it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::act::{Links, Point, Rev, Signature, Start, Words};
use crate::branch::Who;
use crate::decision::{Idea, Wording};
use crate::envelope::{Answer, Asked, Opens};
use crate::evidence::{Evidence, Experiment, Ran, Watch, Would};
use crate::ids::{
    BranchId, ClaimId, Commit, DecisionId, EnvelopeId, ExperimentId, Hash, MemId, PageId, PartId,
    SeatId, TaskId, TurnId, WaitId,
};
use crate::limits::{Budget, Policy, RingWhy};
use crate::refs::Ref;
use crate::seat::{AgentKind, Occupant, Sure};
use crate::state::Mode;
use crate::task::{Blob, Check, Landing, Made, Task};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum Do {
    // The person.
    Create(Start),
    /// A seat that is not there yet is added, and needs a program.
    Invite {
        seat: SeatId,
        agent: Option<AgentKind>,
    },
    Vouch {
        id: WaitId,
        yes: bool,
    },
    Replace {
        seat: SeatId,
        agent: AgentKind,
    },
    Detach {
        seat: SeatId,
    },
    Objective {
        text: String,
    },
    Mode {
        mode: Mode,
    },
    Policy {
        policy: Option<Policy>,
        budget: Option<Budget>,
    },
    Wakes {
        allowed: Option<bool>,
        limit: Option<u32>,
        seats: Option<Vec<SeatId>>,
    },
    Pause,
    Resume,
    Freeze {
        decision: Option<DecisionId>,
        on: bool,
    },
    /// `anyway`: though branches are open.
    Close {
        anyway: bool,
    },
    Reveal {
        envelope: EnvelopeId,
        hold_back: BTreeMap<SeatId, Vec<ClaimId>>,
    },
    /// Nobody waits for it any more.
    GiveUp {
        envelope: EnvelopeId,
    },
    AskSealed {
        asks: Asked,
        about: Option<DecisionId>,
        question: String,
        from: Vec<SeatId>,
        opens: Opens,
    },
    Rule {
        decision: DecisionId,
        revision: Rev,
        yes: bool,
        why: Option<String>,
    },
    Later {
        decision: DecisionId,
    },
    Confirm {
        decision: DecisionId,
        revision: Rev,
    },
    Approve {
        plan: Hash,
        without: BTreeSet<PartId>,
    },
    Whisper {
        to: SeatId,
        text: String,
        about: Option<DecisionId>,
    },
    Publish {
        id: String,
        text: Option<String>,
    },
    SwitchSides {
        decision: DecisionId,
    },
    ThirdIdea {
        decision: DecisionId,
    },
    WantEvidence {
        decision: DecisionId,
    },
    Challenge,
    Judge {
        winner: String,
        why: String,
    },
    Fork {
        name: String,
        parent: BranchId,
        at: Option<u64>,
        from: Option<Ref>,
        who: Who,
    },
    Rest {
        branch: BranchId,
        rests: bool,
    },
    Archive {
        branch: BranchId,
        why: String,
        merged: bool,
    },
    TakeOver {
        from: BranchId,
        decision: DecisionId,
        with: Vec<DecisionId>,
    },
    Mark {
        turn: TurnId,
        idea: bool,
    },
    NameTarget {
        name: String,
        tip: Commit,
        contains_base: bool,
        files: Vec<String>,
    },
    ApproveCommit {
        task: TaskId,
        parent: Commit,
        files: BTreeMap<String, Option<Blob>>,
        message: String,
    },
    Land(Landing),
    Landed {
        landing: Landing,
        found: bool,
    },
    Drop {
        task: TaskId,
    },
    /// A decision of the memory is kept: it is settled here as well.
    Recollect {
        record: MemId,
        title: String,
        wording: Wording,
        keep: bool,
    },

    // The person or a seat.
    Say(Words),
    Reword {
        decision: DecisionId,
        revision: Rev,
        wording: Wording,
        title: Option<String>,
        parents: Vec<String>,
        idea: Option<Idea>,
    },
    Add(Point),
    Split {
        decision: DecisionId,
        into: Vec<Point>,
    },
    ReplaceBy {
        decision: DecisionId,
        by: DecisionId,
    },
    Link {
        decision: DecisionId,
        links: Links,
    },
    Reopen {
        decision: DecisionId,
        why: String,
        refs: Vec<Ref>,
    },
    Attach(Evidence),
    AddTask(Task),
    Area {
        task: TaskId,
        area: Option<Vec<String>>,
        owner: Option<SeatId>,
    },
    SetChecks {
        checks: Vec<Check>,
    },
    Draft(Experiment),

    // A seat.
    Join {
        code: String,
        occupant: Occupant,
    },
    Leave,
    /// `answer` is none to confirm what was sealed for the objective before.
    Seal {
        envelope: EnvelopeId,
        answer: Option<Answer>,
    },
    Stand {
        decision: DecisionId,
        revision: Rev,
        signature: Signature,
    },
    ChangeContract {
        decision: DecisionId,
        wording: Wording,
        why: String,
    },
    Ask {
        text: String,
        about: Option<DecisionId>,
    },
    SignExperiment {
        id: ExperimentId,
        would: Would,
    },
    BeginExperiment {
        id: ExperimentId,
    },
    EndExperiment {
        id: ExperimentId,
        ran: Ran,
    },
    Take {
        task: TaskId,
    },
    Progress {
        task: TaskId,
        text: String,
    },
    Done {
        task: TaskId,
        files: Vec<String>,
    },
    Inbox {
        ack: Option<PageId>,
    },
    /// Only that a page was read: it may come with any other act.
    Ack {
        page: PageId,
    },
    Recall {
        records: Vec<MemId>,
    },

    // NyX: what it saw, and what it does by rule.
    Ring {
        seats: Vec<SeatId>,
        why: RingWhy,
        cents: Option<u32>,
        used_up: bool,
    },
    Lost {
        seat: SeatId,
        why: String,
    },
    Returned {
        seat: SeatId,
        session: String,
        sure: Sure,
    },
    /// `/clear`, or a new conversation in the same program.
    Anew {
        seat: SeatId,
        occupant: Occupant,
        sure: Sure,
    },
    Known {
        seat: SeatId,
        sure: Sure,
    },
    /// The person typed in the terminal of an agent: only that it did. A prompt
    /// is not always typed: what NyX sent to wake it, and a note of the program
    /// itself, look the same to a hook ([`is_typed`](crate::is_typed)).
    Typed {
        seat: SeatId,
    },
    Interrupt,
    TargetMoved {
        tip: Commit,
        files: Vec<String>,
        rewritten: bool,
        base: Option<Commit>,
    },
    Stray {
        task: TaskId,
        files: Vec<String>,
    },
    Trip {
        decision: DecisionId,
        watch: Watch,
        why: String,
    },
    TreeMade {
        seat: SeatId,
        path: String,
        branch: String,
        from: Commit,
    },
    TreeRemoved {
        seat: SeatId,
        path: String,
    },
    JoinBegin {
        branches: BTreeMap<SeatId, Commit>,
    },
    JoinEnd {
        commit: Option<Commit>,
        conflicts: Vec<String>,
        repairs: Option<SeatId>,
        found: bool,
    },
    CommitBegin {
        task: TaskId,
        parent: Commit,
        files: BTreeMap<String, Option<Blob>>,
        tree: String,
    },
    CommitEnd {
        task: TaskId,
        made: Option<Made>,
        why: String,
        found: bool,
    },
    CommitSeen {
        task: TaskId,
        made: Made,
    },
    ReviewBegin {
        review: String,
        task: TaskId,
        by: SeatId,
    },
    ReviewEnd {
        review: String,
        open: u32,
    },
    LandFailed {
        why: String,
    },
    Kept {
        records: Vec<(DecisionId, MemId)>,
    },
}
