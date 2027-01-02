//! An event in a few words, for the line of the past.

use nyx_council::{Asked, Body, DecisionId, EndWhy, EnvelopeId, Event, Phase, SeatId, TaskId, TaskState};

use super::{Source, rows::actor};

pub fn told(src: &Source, e: &Event) -> String {
    let who = actor(src, &e.by);
    let of = |id: &DecisionId| format!("“{}”", src.title(id));
    let name = |s: &SeatId| src.name(*s);
    let task = |id: &TaskId| src.state.task(id).map_or_else(|| id.to_string(), |t| format!("“{}”", src.text(&t.title)));
    let proposal = |id: &EnvelopeId| src.state.envelope(id).is_some_and(|e| e.asks == Asked::Proposal);
    match &e.body {
        Body::Created { .. } => "The Council began".into(),
        Body::ObjectiveChanged { .. } => "The objective changed".into(),
        Body::ModeChanged { .. } => "The mode changed".into(),
        Body::PolicyChanged { .. } => "What they may do and how much changed".into(),
        Body::PhaseBegan { to } => phase(*to).into(),
        Body::Paused { .. } => "Paused".into(),
        Body::Resumed { .. } => "It went on".into(),
        Body::Closed { .. } => "The Council was closed".into(),
        Body::WakesSet { .. } => "You changed how NyX may wake them".into(),
        Body::Rung { seat, .. } => format!("NyX woke {}", name(seat)),
        Body::TargetMoved { .. } => "The branch to land on moved".into(),
        Body::TargetNamed { name, .. } => format!("It lands on {name} now"),
        Body::Invited { seat, .. } => format!("{} was asked to join", name(seat)),
        Body::JoinedIn { seat, .. } => format!("{} joined", name(seat)),
        Body::SureChanged { seat, .. } => format!("How sure NyX is of {} changed", name(seat)),
        Body::Unsure { seat, .. } => format!("Something came that may be from {}", name(seat)),
        Body::Vouched { yes, .. } => if *yes { "You said who sent it" } else { "You said that it is not from there" }.into(),
        Body::Lost { seat, .. } => format!("{} ended", name(seat)),
        Body::Returned { seat, .. } => format!("{} came back", name(seat)),
        Body::Replaced { seat, .. } => format!("A new session took the seat of {}", name(seat)),
        Body::Left { seat } => format!("{} left", name(seat)),
        Body::AskedFor { asks: Asked::Proposal, .. } => "Each was asked to propose alone".into(),
        Body::AskedFor { .. } => "A sealed question was asked".into(),
        Body::SealedUp { seat: Some(seat), .. } => format!("{} sealed an answer", name(seat)),
        Body::SealedUp { .. } => "An answer was sealed".into(),
        Body::OpenedUp { dropped: true, .. } => "A sealed question was dropped".into(),
        Body::OpenedUp { envelope, .. } if proposal(envelope) => "The proposals were opened".into(),
        Body::OpenedUp { .. } => "Sealed answers were opened".into(),
        Body::HeldBack { seat, .. } => format!("{} held something back", name(seat)),
        Body::DecisionAdded { id, .. } => format!("{} became a point", of(id)),
        Body::Reworded { decision, .. } => format!("{who} gave {} another wording", of(decision)),
        Body::Split { decision, .. } => format!("{} was taken apart", of(decision)),
        Body::Linked { decision, .. } => format!("What {} rests on was changed", of(decision)),
        Body::Stood { decision, say, .. } => {
            let did = if say.is_yes() {
                "agreed"
            } else if say.is_no() {
                "objected"
            } else {
                "took no side"
            };
            format!("{who} {did} on {}", of(decision))
        }
        Body::Ruled { decision, later: true, .. } => format!("You put off {}", of(decision)),
        Body::Ruled { decision, yes, .. } => format!("You {} {}", if *yes { "decided" } else { "rejected" }, of(decision)),
        Body::Reopened { decision, .. } => format!("{who} reopened {}", of(decision)),
        Body::ReplacedBy { decision, by } => format!("{} took the place of {}", of(by), of(decision)),
        Body::Confirmed { decision, .. } => format!("{who} confirmed {}", of(decision)),
        Body::ChecksSet { .. } => "The commands that check it changed".into(),
        Body::Said { .. } => format!("{who} said something"),
        Body::Marked { idea, .. } => if *idea { "You marked an idea" } else { "You took back a mark" }.into(),
        Body::Noted { asks: true, seat, .. } => format!("{} asked only you", name(seat)),
        Body::Noted { seat, .. } => format!("You wrote to {} only", name(seat)),
        Body::Published { .. } => "A private word was published".into(),
        Body::Frozen { on, .. } => if *on { "The talk was frozen" } else { "The talk went on" }.into(),
        Body::TopicEnded { decision, why } => format!("The talk on {} ended: {}", of(decision), ended(*why)),
        Body::Attached { evidence } => format!("{who} brought evidence: {}", src.text(&evidence.title)),
        Body::ExperimentDrafted { .. } => format!("{who} drafted an experiment"),
        Body::ExperimentSigned { seat, .. } => format!("{} said what the result would change", name(seat)),
        Body::ExperimentBegan { .. } => "An experiment began".into(),
        Body::ExperimentEnded { .. } => "An experiment ended".into(),
        Body::Tripped { decision, .. } => format!("What {} rests on has failed", of(decision)),
        Body::TaskAdded { task } => format!("The task “{}” was added", src.text(&task.title)),
        Body::TaskChanged { task: id, state, .. } => format!("{} {}", task(id), task_state(*state)),
        Body::AreaChanged { task: id, .. } => format!("Who does {} or where was changed", task(id)),
        Body::Strayed { task: id, .. } => format!("{} changed files outside its part", task(id)),
        Body::TreeMade { seat, .. } => format!("{} got a folder of its own", name(seat)),
        Body::TreeRemoved { seat, .. } => format!("The folder of {} was removed", name(seat)),
        Body::JoinBegan { .. } => "Joining their changes began".into(),
        Body::JoinEnded { conflicts, commit, .. } => match (commit.is_some(), conflicts.is_empty()) {
            (true, _) => "Their changes were joined",
            (false, false) => "Their changes did not go together",
            (false, true) => "Joining their changes ended",
        }
        .into(),
        Body::CommitApproved { .. } => "You approved a commit".into(),
        Body::CommitBegan { task: id, .. } => format!("A commit for {} began", task(id)),
        Body::CommitEnded { task: id, made, .. } => format!("A commit for {} {}", task(id), if made.is_some() { "was made" } else { "was not made" }),
        Body::CommitSeen { task: id, .. } => format!("NyX saw a commit for {}", task(id)),
        Body::ReviewBegan { task: id, by, .. } => format!("{} began to review {}", name(by), task(id)),
        Body::ReviewEnded { open, .. } => format!("A review ended, {open} open"),
        Body::LandBegan { .. } => "Landing began".into(),
        Body::LandFailed { .. } => "Landing did not go".into(),
        Body::Landed { .. } => "It was landed".into(),
        Body::Forked { fork } => format!("The branch {} began", fork.name),
        Body::BranchRested { rests, .. } => if *rests { "A branch was put to rest" } else { "A branch went on" }.into(),
        Body::BranchArchived { .. } => "A branch was set aside".into(),
        Body::TakenOver { into, .. } => format!("{} was taken over from a branch", of(into)),
        Body::Approved { n, .. } => format!("You approved plan {n}"),
        Body::Renewed { n, .. } => format!("Plan {n} stays approved by your rule"),
        Body::Recalled { .. } => "Something from the memory was brought in".into(),
        Body::Kept { .. } => "What was decided went into the memory".into(),
        Body::Delivered { seat, .. } => format!("{} got its messages", name(seat)),
        Body::Acknowledged { seat, .. } => format!("{} read its messages", name(seat)),
        Body::Cancelled { seat, .. } => format!("Messages for {} were taken back", name(seat)),
    }
}

fn phase(to: Phase) -> &'static str {
    match to {
        Phase::Forming => "They are asked to join",
        Phase::Alone => "Each works alone",
        Phase::Revealed => "What they wrote is open",
        Phase::Talking => "They talk",
        Phase::Approval => "The plan waits for you",
        Phase::Building => "They build",
        Phase::Joining => "Their changes are put together",
        Phase::Review => "They review each other",
        Phase::Judging => "You judge the results",
        Phase::Result => "There is a result",
        Phase::Closed => "It is over",
    }
}

fn task_state(state: TaskState) -> &'static str {
    match state {
        TaskState::Open => "has nobody",
        TaskState::Ready => "can begin",
        TaskState::Running => "began",
        TaskState::Done => "is done",
        TaskState::Joined => "was joined",
        TaskState::Dropped => "was dropped",
    }
}

fn ended(why: EndWhy) -> &'static str {
    match why {
        EndWhy::NothingNew => "nothing new came",
        EndWhy::SameText => "the same was said again",
        EndWhy::Turns => "all turns were used",
        EndWhy::Rounds => "all rounds were used",
        EndWhy::Final => "one objects for good",
        EndWhy::Time => "the time was up",
    }
}
