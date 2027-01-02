//! One operation for one intent: what comes again under the same name changes
//! nothing, and is answered as the first time.

use std::collections::{BTreeMap, VecDeque};

use serde_json::Value;

use crate::act::{Act, Do};
use crate::actor::Actor;
use crate::canon::hash;
use crate::council::Council;
use crate::event::{Body, Event, Wants};
use crate::ids::{Hash, OpId, Seq};
use crate::refusal::{Code, Refusal};

/// Answers that are kept whole.
pub const KEPT: usize = 500;

/// The last answers, as they were given. Of an older operation the log says
/// that it was done, and where.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    order: VecDeque<OpId>,
    by_op: BTreeMap<OpId, (Hash, Value)>,
}

impl Answers {
    /// What was asked, to tell if it is the same again.
    pub fn digest(who: &Actor, request: &Value) -> Hash {
        hash(&(who, request))
    }

    pub fn keep(&mut self, op: &OpId, asked: Hash, answer: Value) {
        if self.by_op.insert(op.clone(), (asked, answer)).is_none() {
            self.order.push_back(op.clone());
        }
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.by_op.remove(&old);
            }
        }
    }

    /// The answer of then, or that this is something else. A refusal stays one:
    /// a new intent needs a new name.
    pub fn get(&self, op: &OpId, asked: &Hash) -> Option<Result<Value, Refusal>> {
        let (before, answer) = self.by_op.get(op)?;
        if before != asked {
            return Some(Err(conflict()));
        }
        let mut answer = answer.clone();
        if let Value::Object(map) = &mut answer {
            map.insert("again".into(), true.into());
        }
        Some(Ok(answer))
    }
}

pub(crate) fn conflict() -> Refusal {
    Refusal::new(
        Code::OpConflict,
        "This `op` was used for something else. Use a new one for each intent.",
    )
}

impl Council {
    /// Where an operation stands in the log. Known as long as the Council is.
    pub fn done(&self, op: &OpId) -> Option<Seq> {
        self.ops.get(op).copied()
    }

    /// If `act` is what was done under its name before. Worked out from the
    /// event of then, so it holds after a restart as well.
    pub(crate) fn is_again(&self, seq: Seq, who: &Actor, act: &Act) -> bool {
        // What is before a snapshot and not read yet can only be believed.
        let Some(event) = self.log.get(seq) else {
            return true;
        };
        let by = match &act.what {
            Do::Vouch { .. } => event.by.is_person() && who.is_person(),
            _ => event.by.as_seat() == who.as_seat() && event.by.is_person() == who.is_person(),
        };
        by && event.branch == act.branch && fits(&act.what, event)
    }
}

fn fits(act: &Do, event: &Event) -> bool {
    match (act, &event.body) {
        (wanted, Body::Unsure { wants, .. }) => match &**wants {
            Wants::Act(act) => act.what == *wanted,
            Wants::Seal { envelope, hash } => match wanted {
                Do::Seal { envelope: e, answer } => {
                    e == envelope && answer.as_ref().is_none_or(|a| a.hash() == *hash)
                }
                _ => false,
            },
        },
        (Do::Say(w), Body::Said { turn }) => w.text == turn.text && w.about == turn.about,
        (Do::Say(w), Body::Linked { decision, .. }) => w.about.as_ref() == Some(decision),
        (Do::Stand { decision, signature, .. }, Body::Stood { decision: d, say, why, .. }) => {
            decision == d && signature.say == *say && signature.why == *why
        }
        (Do::Stand { decision, .. }, Body::Linked { decision: d, .. }) => decision == d,
        (Do::Seal { envelope, answer }, Body::SealedUp { envelope: e, hash, .. }) => {
            envelope == e && answer.as_ref().is_none_or(|a| a.hash() == *hash)
        }
        (Do::Reword { decision, wording, .. }, Body::Reworded { decision: d, wording: w, .. }) => {
            decision == d && wording.text == w.text
        }
        (Do::Reword { decision, .. }, Body::Linked { decision: d, .. }) => decision == d,
        (
            Do::Rule { decision, yes, why, .. },
            Body::Ruled { decision: d, yes: y, why: w, later, .. },
        ) => decision == d && yes == y && why == w && !later,
        (Do::Later { decision }, Body::Ruled { decision: d, later: true, .. })
        | (Do::Confirm { decision, .. }, Body::Ruled { decision: d, .. })
        | (Do::Confirm { decision, .. }, Body::Confirmed { decision: d, .. })
        | (Do::Reopen { decision, .. }, Body::Reopened { decision: d, .. })
        | (Do::ChangeContract { decision, .. }, Body::Reopened { decision: d, .. })
        | (Do::ReplaceBy { decision, .. }, Body::ReplacedBy { decision: d, .. })
        | (Do::WantEvidence { decision }, Body::Linked { decision: d, .. })
        | (Do::Link { decision, .. }, Body::Linked { decision: d, .. }) => decision == d,
        (Do::Approve { plan, .. }, Body::Approved { plan: p, .. }) => plan == p,
        (Do::Whisper { to, text, .. }, Body::Noted { seat, text: Some(t), asks: false, .. }) => {
            to == seat && text == t
        }
        (Do::Ask { text, .. }, Body::Noted { text: Some(t), asks: true, .. }) => text == t,
        (Do::Publish { id, .. }, Body::Published { id: i, .. }) => id == i,
        (Do::Objective { text }, Body::ObjectiveChanged { text: t }) => text == t,
        (Do::Add(p), Body::DecisionAdded { title, .. }) => p.title == *title,
        (Do::Recollect { title, .. }, Body::DecisionAdded { title: t, .. }) => title == t,
        (Do::Attach(e), Body::Attached { evidence }) => {
            e.title == evidence.title && e.body == evidence.body
        }
        (Do::AddTask(t), Body::TaskAdded { task }) => t.title == task.title,
        (
            Do::Take { task }
            | Do::Progress { task, .. }
            | Do::Done { task, .. }
            | Do::Drop { task },
            Body::TaskChanged { task: t, .. },
        )
        | (Do::Area { task, .. }, Body::AreaChanged { task: t, .. })
        | (
            Do::ApproveCommit { task, .. },
            Body::CommitApproved { approval: crate::task::CommitApproval { task: t, .. } },
        )
        | (Do::CommitBegin { task, .. }, Body::CommitBegan { task: t, .. })
        | (Do::CommitEnd { task, .. }, Body::CommitEnded { task: t, .. })
        | (Do::CommitSeen { task, .. }, Body::CommitSeen { task: t, .. }) => task == t,
        (Do::Land(l), Body::LandBegan { landing }) => l == landing,
        (Do::Landed { landing, .. }, Body::Landed { landing: l, .. }) => landing == l,
        (Do::Fork { name, .. }, Body::Forked { fork }) => *name == fork.name,
        (Do::TakeOver { from, decision, .. }, Body::DecisionAdded { origin, .. }) => {
            origin.as_ref().is_some_and(|o| o.starts_with(&format!("{from}/{decision}@")))
                || origin.as_ref().is_some_and(|o| o.starts_with(&format!("{from}/")))
        }
        (Do::TakeOver { from, decision, .. }, Body::TakenOver { from: f, decision: d, .. }) => {
            from == f && decision == d
        }
        (Do::Draft(x), Body::ExperimentDrafted { experiment }) => x.command == experiment.command,
        (Do::SignExperiment { id, .. }, Body::ExperimentSigned { id: i, .. })
        | (Do::BeginExperiment { id }, Body::ExperimentBegan { id: i, .. })
        | (Do::EndExperiment { id, .. }, Body::ExperimentEnded { id: i, .. }) => id == i,
        (Do::Inbox { .. } | Do::Ack { .. }, Body::Delivered { .. } | Body::Acknowledged { .. })
        | (Do::Create(_), Body::Created { .. })
        | (Do::Invite { .. }, Body::Invited { .. })
        | (Do::Vouch { .. }, Body::Vouched { .. })
        | (Do::Replace { .. }, Body::Replaced { .. })
        | (Do::Detach { .. } | Do::Leave, Body::Left { .. })
        | (Do::Mode { .. }, Body::ModeChanged { .. })
        | (Do::Policy { .. }, Body::PolicyChanged { .. })
        | (Do::Wakes { .. }, Body::WakesSet { .. })
        | (Do::Pause | Do::Interrupt, Body::Paused { .. })
        | (Do::Resume, Body::Resumed {})
        | (Do::Freeze { .. }, Body::Frozen { .. })
        | (Do::Close { .. }, Body::Closed {})
        | (Do::Reveal { .. } | Do::GiveUp { .. }, Body::OpenedUp { .. } | Body::HeldBack { .. })
        | (Do::AskSealed { .. }, Body::AskedFor { .. })
        | (Do::SwitchSides { .. } | Do::ThirdIdea { .. } | Do::Challenge, Body::AskedFor { .. })
        | (Do::Judge { .. }, Body::AskedFor { .. })
        | (Do::Rest { .. }, Body::BranchRested { .. })
        | (Do::Archive { .. }, Body::BranchArchived { .. } | Body::Cancelled { .. })
        | (Do::Mark { .. }, Body::Marked { .. })
        | (Do::NameTarget { .. }, Body::TargetNamed { .. })
        | (Do::Split { .. }, Body::DecisionAdded { .. })
        | (Do::SetChecks { .. }, Body::ChecksSet { .. })
        | (Do::Join { .. }, Body::JoinedIn { .. })
        | (Do::Recall { .. }, Body::Recalled { .. })
        | (Do::Ring { .. }, Body::Rung { .. })
        | (Do::Lost { .. }, Body::Lost { .. })
        | (Do::Returned { .. }, Body::Returned { .. })
        | (Do::Anew { .. }, Body::Replaced { .. })
        | (Do::Known { .. }, Body::SureChanged { .. })
        | (Do::Typed { .. }, Body::Noted { .. })
        | (Do::TargetMoved { .. }, Body::TargetMoved { .. })
        | (Do::Stray { .. }, Body::Strayed { .. })
        | (Do::Trip { .. }, Body::Tripped { .. })
        | (Do::TreeMade { .. }, Body::TreeMade { .. })
        | (Do::TreeRemoved { .. }, Body::TreeRemoved { .. })
        | (Do::JoinBegin { .. }, Body::JoinBegan { .. })
        | (Do::JoinEnd { .. }, Body::JoinEnded { .. })
        | (Do::ReviewBegin { .. }, Body::ReviewBegan { .. })
        | (Do::ReviewEnd { .. }, Body::ReviewEnded { .. })
        | (Do::LandFailed { .. }, Body::LandFailed { .. })
        | (Do::Kept { .. }, Body::Kept { .. }) => true,
        _ => false,
    }
}
