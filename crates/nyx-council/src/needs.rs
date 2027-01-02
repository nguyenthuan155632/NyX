//! What only the person can do now. For the card on the phone and the mark in
//! the window; it is worked out from the state, and nothing is marked as seen.

use serde::Serialize;

use crate::council::Council;
use crate::envelope::{Answer, Asked};
use crate::event::{Body, Event};
use crate::ids::{
    BranchId, DecisionId, EnvelopeId, ExperimentId, Hash, NoteId, PartId, SeatId, TaskId, WaitId,
};
use crate::joinable::may_join;
use crate::limits::{Policy, TALK_RESTS};
use crate::moves::{deadlock, offers_challenge};
use crate::plan::Standing;
use crate::seat::SeatState;
use crate::state::{Mode, Phase, State};
use crate::task::TaskState;
use crate::word::Word;
use crate::work::overlaps;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    /// "Is this from Codex?"
    Vouch {
        id: WaitId,
        seat: SeatId,
    },
    /// A question of an agent, for nobody else.
    Question(NoteId),
    Lost(SeatId),
    /// The talk about it has ended, and they do not agree.
    Decide(DecisionId),
    /// It was decided by the person, and something under it changed.
    Confirm(DecisionId),
    Shaken(DecisionId),
    /// Someone would not decide it again.
    Reopen(DecisionId),
    /// The plan, or what changed of it.
    Approve {
        plan: Hash,
        changed: Vec<PartId>,
    },
    Reveal(EnvelopeId),
    Judge,
    /// Neither would change its mind by the result.
    NotWorthIt(ExperimentId),
    Owner(TaskId),
    SameFiles(TaskId, TaskId),
    /// A commit of what a seat did, which the person makes or allows.
    Commit(TaskId),
    Join,
    JoinFailed,
    Land,
    /// A branch gave another wording for a point.
    Rival(DecisionId),
    Suggestion(DecisionId),
    /// The open talk rests.
    TalkRests,
    /// Waking is at its limit, and someone has news.
    Wakes,
    /// Not needed: only offered.
    Challenge,
}

impl Need {
    /// If nothing goes on without it, so that the phone may ring.
    pub fn is_urgent(&self) -> bool {
        matches!(
            self,
            Self::Vouch { .. }
                | Self::Question(_)
                | Self::Lost(_)
                | Self::Decide(_)
                | Self::Confirm(_)
                | Self::Shaken(_)
                | Self::Approve { .. }
                | Self::Reveal(_)
                | Self::Judge
                | Self::JoinFailed
        )
    }

    /// The point it is about.
    pub fn decision(&self) -> Option<&DecisionId> {
        match self {
            Self::Decide(d)
            | Self::Confirm(d)
            | Self::Shaken(d)
            | Self::Reopen(d)
            | Self::Rival(d)
            | Self::Suggestion(d) => Some(d),
            _ => None,
        }
    }

    /// If this event brought it up: then the person is told once.
    pub(crate) fn is_raised_by(&self, event: &Event) -> bool {
        match (self, &event.body) {
            (Self::Vouch { id, .. }, Body::Unsure { id: i, .. }) => id == i,
            (Self::Question(id), Body::Noted { id: i, .. }) => id == i,
            (Self::Lost(seat), Body::Lost { seat: s, .. }) => seat == s,
            (Self::Decide(d), Body::TopicEnded { decision, .. }) => d == decision,
            (Self::Decide(_), Body::OpenedUp { .. }) => true,
            (Self::Shaken(d), Body::Tripped { decision, .. }) => d == decision,
            (Self::Reopen(_) | Self::Judge, Body::OpenedUp { .. }) => true,
            (
                Self::Confirm(_),
                Body::ObjectiveChanged { .. }
                | Body::Reworded { .. }
                | Body::Split { .. }
                | Body::ReplacedBy { .. }
                | Body::Linked { .. }
                | Body::Left { .. },
            ) => true,
            (
                Self::Approve { .. },
                Body::PhaseBegan { to: Phase::Approval } | Body::OpenedUp { .. },
            ) => true,
            (Self::Approve { .. }, Body::TargetMoved { .. } | Body::TargetNamed { .. }) => true,
            (
                Self::Approve { .. },
                Body::WakesSet { .. } | Body::PolicyChanged { .. } | Body::AreaChanged { .. },
            ) => true,
            (Self::Reveal(e), Body::SealedUp { envelope, .. }) => e == envelope,
            (Self::NotWorthIt(x), Body::ExperimentSigned { id, .. }) => x == id,
            (Self::Owner(t), Body::TaskAdded { task }) => *t == task.id,
            (Self::SameFiles(_, t), Body::TaskAdded { task }) => *t == task.id,
            (Self::SameFiles(a, b), Body::AreaChanged { task, .. }) => a == task || b == task,
            (Self::Commit(t), Body::TaskChanged { task, state: TaskState::Done, .. }) => t == task,
            (
                Self::Join,
                Body::TaskChanged { .. } | Body::CommitSeen { .. } | Body::CommitEnded { .. },
            ) => true,
            (Self::JoinFailed, Body::JoinEnded { .. } | Body::Attached { .. }) => true,
            (Self::JoinFailed, Body::OpenedUp { .. }) => true,
            (Self::Land, Body::PhaseBegan { to: Phase::Result }) => true,
            (Self::Rival(d), Body::TakenOver { into, .. }) => d == into,
            (Self::Suggestion(d), Body::DecisionAdded { id, .. }) => d == id,
            (Self::TalkRests, Body::Said { turn }) => turn.about.is_none(),
            (Self::Wakes, Body::Rung { .. }) => true,
            (Self::Challenge, Body::PhaseBegan { to: Phase::Approval }) => true,
            _ => false,
        }
    }
}

impl Council {
    /// What needs the person in one branch, the most pressing first.
    pub fn needs(&self, branch: &BranchId) -> Vec<Need> {
        let Some(s) = self.state(branch) else {
            return Vec::new();
        };
        if self.closed || self.branch(branch).is_some_and(|b| b.is_over()) {
            return Vec::new();
        }
        let mut out: Vec<Need> = Vec::new();
        out.extend(s.unsure.iter().map(|u| Need::Vouch { id: u.id.clone(), seat: u.seat }));
        out.extend(questions(s));
        let gone = s.seats.iter().filter(|s| s.state == SeatState::Gone);
        out.extend(gone.map(|s| Need::Lost(s.id)));
        points(s, &mut out);
        envelopes(self, s, &mut out);
        self.approval(s, &mut out);
        building(self, s, &mut out);
        let extra = s.decisions.iter().filter(|d| !d.rivals.is_empty());
        out.extend(extra.map(|d| Need::Rival(d.id.clone())));
        let waits = s.decisions.iter().filter(|d| d.suggested && d.replaced_by.is_none());
        out.extend(waits.map(|d| Need::Suggestion(d.id.clone())));
        if s.talk.since_person >= TALK_RESTS {
            out.push(Need::TalkRests);
        }
        let news = s.inbox.values().any(|i| i.items.iter().any(|i| i.is_due()));
        if self.wakes.allowed && self.wakes.left() == 0 && news {
            out.push(Need::Wakes);
        }
        if s.phase == Phase::Approval && offers_challenge(s) {
            out.push(Need::Challenge);
        }
        out
    }

    fn approval(&self, s: &State, out: &mut Vec<Need>) {
        // While something is open there is nothing to approve yet; but what is
        // settled and is another than what was approved holds up work.
        let standing = Standing::of(self, s);
        if s.mode == Mode::Blind || standing.is_valid() || s.landed.is_some() {
            return;
        }
        // The work is being cut: a moment later it would be another plan.
        if s.waiting(Asked::Split).is_some() {
            return;
        }
        let known = standing.approval.as_ref();
        let held = known.is_some_and(|a| standing.changed.iter().any(|p| a.parts.contains_key(p)));
        if s.phase == Phase::Approval || (held && standing.waits.is_empty() && !s.is_sealed()) {
            let changed = standing.changed.clone();
            out.push(Need::Approve { plan: standing.id, changed });
        }
    }
}

/// Questions that came after the last word of the person to that seat, or to
/// all.
fn questions(s: &State) -> impl Iterator<Item = Need> {
    let said = s.turns.iter().rev().find(|t| t.by.is_person()).map_or(0, |t| t.at);
    s.notes.iter().filter(|n| n.asks).filter_map(move |n| {
        let told = s.notes.iter().rev().find(|o| o.seat == n.seat && !o.asks);
        (n.at > said && told.is_none_or(|t| t.at < n.at)).then(|| Need::Question(n.id.clone()))
    })
}

fn points(s: &State, out: &mut Vec<Need>) {
    for d in &s.decisions {
        let id = || d.id.clone();
        if deadlock(s, &d.id).is_some() {
            out.push(Need::Decide(id()));
        }
        match s.word(d) {
            Word::ToConfirm { person: true } => out.push(Need::Confirm(id())),
            Word::Shaken => out.push(Need::Shaken(id())),
            _ => {}
        }
        let again = s.envelopes.iter().rev().find(|e| {
            e.asks == Asked::Reconsider && e.about.as_ref() == Some(&d.id) && e.is_open()
        });
        let since = d.reopened.last().map_or(0, |r| r.at).max(d.now().map_or(0, |r| r.at));
        let since = since.max(d.ruling.as_ref().map_or(0, |r| r.at));
        let other = again.is_some_and(|e| {
            e.at > since
                && e.answers.values().any(|a| matches!(a, Answer::Reconsider { same: false, .. }))
        });
        if other && s.word(d).is_settled() {
            out.push(Need::Reopen(id()));
        }
    }
}

fn envelopes(council: &Council, s: &State, out: &mut Vec<Need>) {
    for e in s.envelopes.iter().filter(|e| e.is_closed()) {
        let all = !e.sealed.is_empty() && e.from.iter().all(|f| e.sealed.contains_key(f));
        let waits = e.opens == crate::envelope::Opens::Person
            || (e.asks == Asked::Proposal && s.policy == Policy::Manual);
        if all && (waits || council.is_lost(e)) {
            out.push(Need::Reveal(e.id.clone()));
        }
    }
    if s.phase == Phase::Judging {
        out.push(Need::Judge);
    }
    for x in &s.experiments {
        let signed = s
            .decision(&x.about)
            .is_some_and(|d| s.asked_of(d).iter().all(|a| x.signed.contains_key(a)));
        if signed && x.results.is_empty() && x.running.is_none() && !x.is_worth_it() {
            out.push(Need::NotWorthIt(x.id.clone()));
        }
    }
}

fn building(council: &Council, s: &State, out: &mut Vec<Need>) {
    let free = s.tasks.iter().filter(|t| t.state == TaskState::Open);
    out.extend(free.map(|t| Need::Owner(t.id.clone())));
    out.extend(overlaps(s).into_iter().map(|(a, b, _)| Need::SameFiles(a, b)));
    let loose = s.tasks.iter().filter(|t| t.state == TaskState::Done && !t.is_committed());
    out.extend(loose.map(|t| Need::Commit(t.id.clone())));
    let unclear = crate::work::fault(s) == Some(crate::work::Fault::Unclear);
    if (s.join_failed >= 2 || unclear) && s.joining.is_none() {
        out.push(Need::JoinFailed);
    }
    let new = s.joined.as_ref().is_none_or(|j| {
        j.tip != s.ground.tip
            || j.target != s.ground.target
            || s.approval().is_some_and(|a| a.plan != j.plan)
    });
    let done = s.tasks.iter().any(|t| t.state == TaskState::Done);
    let ready = s.joining.is_none() && s.landed.is_none() && may_join(council, s).is_ok();
    if ready && (new || done) {
        out.push(Need::Join);
    } else if ready && s.phase == Phase::Result && s.is_checked() {
        out.push(Need::Land);
    }
}
