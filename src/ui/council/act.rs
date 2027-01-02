//! What a person can do in the surface of a Council. The keys, the buttons and
//! the clicks all come to one of these; who carries them out is the app.

use nyx_council::{BranchId, DecisionId, EnvelopeId, EvidenceId, Hash, MemId, Mode, NoteId, SeatId, Seq, TaskId, TurnId, WaitId, Way};

/// The three ways to look at a Council.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Talk,
    #[default]
    Plan,
    Evidence,
}

/// Who gets what is written in the field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum To {
    #[default]
    All,
    /// A whisper.
    One(SeatId),
    /// A question to all; nobody sees the answer of another before all are in.
    Sealed,
}

/// The text fields of the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FieldId {
    /// Under the talk, and under a point.
    Say,
    /// The person's own wording of a point.
    Own,
    /// The name of a new branch.
    Fork,
    /// The objective, before the start and when it is changed.
    Objective,
    /// How often NyX may wake.
    Limit,
    /// The search in the memory.
    Find,
    /// Why something is rejected.
    Why,
}

/// What lies in the place of the three views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelId {
    Start,
    Objective,
    Approve,
    Compare,
    Memory,
    Recovered,
    Keys,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CouncilAct {
    // The forms of the seam.
    /// ⇧⌘U: rest, compact, open, and rest again. With no Council: the start.
    Cycle,
    /// From rest to compact, by a click; the keys stay where they are.
    Peek,
    /// Compact to open.
    Open,
    /// To the open form with this point, by a click on its mark.
    OpenAt(DecisionId),
    /// Esc: one form back, or out of a field, a panel or the past.
    Back,
    /// ⇧⌘↩: over the whole tab, and back.
    Bigger,
    /// To rest.
    Close,
    // What is in view.
    Show(View),
    Panel(PanelId),
    ClosePanel,
    /// The list of branches, open or closed.
    Branches,
    Branch(BranchId),
    /// The next row or turn, or the one before.
    Move(i32),
    /// The next point that is open.
    MoveOpen(i32),
    Select(DecisionId),
    /// Shows the rows that are folded into one.
    Unfold,
    SelectTurn(TurnId),
    /// A turn or a point that is somewhere else: goes to where it is shown.
    Follow(Follow),
    /// Lines of a file, a page, a finding, a place in a transcript.
    OpenRef(nyx_council::Ref),
    /// Into what is selected.
    Enter,
    /// Folds or unfolds what is selected.
    Fold,
    /// Only the turning points, or all turns.
    TurningPoints,
    /// Forty more turns from before those in view.
    Older,
    /// Both terminals to where it was said.
    Source,
    // Writing.
    /// The keys go to this field; the caret to this byte, if it was clicked.
    Write(FieldId, Option<usize>),
    /// ⇥: the next one who can get it.
    NextReceiver,
    /// This one gets it, and the field has the keys.
    Receiver(To),
    Send,
    /// A talk that rests goes on.
    GoOn,
    // On a turn.
    Idea(TurnId),
    MakePoint(TurnId),
    AskFork(TurnId),
    Fork(TurnId),
    /// An experiment on what a turn says.
    ProveTurn(TurnId),
    Share(NoteId),
    // On a point.
    /// `c`: the field for the person's own words.
    AskOwn(DecisionId),
    DecideOwn(DecisionId),
    Confirm(DecisionId),
    TakeUp(DecisionId),
    Later(DecisionId),
    Reopen(DecisionId),
    AskSealed(DecisionId),
    SwitchSides(DecisionId),
    AskEvidence(DecisionId),
    Prove(DecisionId),
    ThirdIdea(DecisionId),
    Freeze(DecisionId),
    /// One of the ways out of a deadlock.
    Way(DecisionId, Way),
    // What waits for the person.
    Reveal(EnvelopeId),
    /// This revision of the plan, and no other.
    Approve(Hash),
    /// ⌘⌫: opens the field for the reason.
    Reject,
    Challenge,
    Vouch(WaitId, bool),
    /// A seat whose agent is gone: the same session again, or a new one.
    Bring(SeatId, bool),
    Judge,
    Experiment(nyx_council::ExperimentId),
    Task(TaskId),
    Commit(TaskId),
    Join,
    Land,
    // News that may not wake anyone.
    Copy(String),
    Sent,
    MoreWakes,
    /// The person read the line, which goes away.
    Read,
    // Branches.
    TakeOver(BranchId, DecisionId),
    SetAside(BranchId),
    Combine,
    // The past.
    /// Looks back, from the last moment that mattered.
    Past,
    /// To the next moment that mattered, or the one before.
    Step(i32),
    /// One event.
    StepOne(i32),
    Moment(Seq),
    /// Keeps this moment, to compare another with it.
    MarkMoment,
    /// Two moments beside each other, or two branches.
    Compare,
    CompareWith(BranchId),
    Now,
    ForkPast(Seq),
    // The memory.
    Memory(MemId),
    KeepMemory(MemId),
    ChallengeMemory(MemId),
    ExportMemory(MemId),
    Grant(Grant),
    // The start.
    Mode(Mode),
    /// `m`: the next mode.
    NextMode,
    Seat(usize),
    Wake,
    Commits,
    Shared,
    Start,
    SetObjective,
    /// After a stop of NyX.
    GoOnAfterStop,
    /// Tries again to write to the disk.
    SaveAgain,
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    Point(DecisionId),
    Turn(TurnId),
    Evidence(EvidenceId),
}

/// Who may read the memory of a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grant {
    Project,
    Anthropic,
    OpenAi,
}

/// Carries out what the person did in the surface.
///
/// The app implements this for a window: acts that only change what is in view
/// change the [`SurfaceState`](crate::app::council_shown::SurfaceState), which
/// does that in `SurfaceState::take`; all
/// others become an act of `nyx_council` by `Actor::window()`. None of them may
/// be reached from the socket, a tool or a hook.
pub trait CouncilActs {
    fn council_act(&mut self, act: CouncilAct);
}
