//! What has to be done outside after events were written. An effect that is
//! lost does no harm: what it told of is in the state.

use crate::council::Council;
use crate::envelope::Asked;
use crate::event::{Body, Event};
use crate::ids::{BranchId, EnvelopeId, ItemId, Millis, SeatId, TaskId};
use crate::inbox::{Item, What};
use crate::limits::{Policy, RingWhy};
use crate::needs::Need;
use crate::notice::Notice;
use crate::state::{Phase, State};
use crate::task::{How, TaskState};
use crate::visible::Reader;
use crate::work::reviewers;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Want {
    pub branch: BranchId,
    pub what: Effect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// A bell, and no more: what it is about the agent fetches. At work it
    /// hears it after its next tool. At rest it is woken only for a reason
    /// (`wake`), and only after a [`Do::Ring`](crate::Do::Ring) was written.
    Tell {
        seat: SeatId,
        notice: Notice,
        wake: Option<RingWhy>,
    },
    /// An envelope opened: show it.
    Open(EnvelopeId),
    /// A task has to wait. Its owner hears it with the bell.
    Hold(TaskId),
    AskPerson(Need),
    /// A review of this task by another seat, in the joined tree.
    StartReview {
        task: TaskId,
        by: SeatId,
    },
    /// Everything is done and approved, and the policy lets NyX join it.
    Join,
    /// What waits to wake someone ends at once.
    StopWaking,
    /// Move the branch, as the person approved: only from the tip it names.
    Land {
        how: How,
    },
}

/// Something that is due for too long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overdue {
    pub branch: BranchId,
    pub seat: SeatId,
    pub item: ItemId,
    pub minutes: u64,
    /// Not only late: it counts as no answer, and the person sees it.
    pub given_up: bool,
}

impl Council {
    /// What `events` want done, once they are on the disk and applied.
    pub fn wants(&self, events: &[Event]) -> Vec<Want> {
        let mut out = Vec::new();
        let mut branches: Vec<&BranchId> = events.iter().map(|e| &e.branch).collect();
        // Who sits in several branches may have items in all of them.
        let stops = events.iter().any(|e| matches!(e.body, Body::Paused { .. }));
        if stops || events.iter().any(|e| touches_all(&e.body)) {
            branches = self.branches.iter().map(|b| &b.id).collect();
        }
        branches.sort();
        branches.dedup();
        for branch in branches {
            let Some(state) = self.state(branch) else {
                continue;
            };
            let here: Vec<&Event> =
                events.iter().filter(|e| e.branch == *branch || touches_all(&e.body)).collect();
            let mut add = |what: Effect| out.push(Want { branch: branch.clone(), what });
            for event in here.iter().filter(|e| e.branch == *branch) {
                self.effects(state, event, &mut add);
            }
            let rests = self.branch(branch).is_none_or(|b| !b.is_open());
            if stops && !rests {
                for seat in state.seats.iter().filter(|s| s.is_present()) {
                    add(Effect::Tell { seat: seat.id, notice: Notice::paused(), wake: None });
                }
            }
            if !self.paused && !self.closed && !rests {
                self.bells(branch, state, &here, &mut add);
            }
            for need in self.needs(branch) {
                if here.iter().any(|e| need.is_raised_by(e)) {
                    add(Effect::AskPerson(need));
                }
            }
        }
        out
    }

    fn effects(&self, state: &State, event: &Event, add: &mut impl FnMut(Effect)) {
        match &event.body {
            Body::Paused { .. } | Body::Closed {} => add(Effect::StopWaking),
            Body::WakesSet { .. } if !self.wakes.allowed || self.wakes.left() == 0 => {
                add(Effect::StopWaking);
            }
            Body::Invited { seat, code, .. } => {
                if let Some(notice) = Notice::invited(code) {
                    add(Effect::Tell { seat: *seat, notice, wake: Some(RingWhy::Invitation) });
                }
            }
            Body::OpenedUp { envelope, dropped: false, .. } => add(Effect::Open(envelope.clone())),
            Body::PhaseBegan { to: Phase::Review } if state.reviews.is_empty() => {
                for (task, by) in reviewers(state) {
                    add(Effect::StartReview { task, by });
                }
            }
            Body::LandBegan { landing } => add(Effect::Land { how: landing.how }),
            Body::TaskChanged { state: TaskState::Done, .. }
            | Body::CommitSeen { .. }
            | Body::CommitEnded { .. }
                if state.policy.is_free()
                    && !self.paused
                    && state.joining.is_none()
                    && state.join_failed < 2
                    && crate::joinable::may_join(self, state).is_ok() =>
            {
                add(Effect::Join);
            }
            _ => {}
        }
        for task in state.tasks.iter().filter(|t| t.held == Some(event.seq)) {
            add(Effect::Hold(task.id.clone()));
        }
    }

    /// One bell for each seat, however much came.
    fn bells(
        &self,
        branch: &BranchId,
        state: &State,
        events: &[&Event],
        add: &mut impl FnMut(Effect),
    ) {
        let resumed = events.iter().any(|e| matches!(e.body, Body::Resumed {}));
        for seat in state.seats.iter().filter(|s| s.is_present()) {
            let Some(visible) = self.visible_to(branch, Reader::Seat(seat.id, seat.sure)) else {
                continue;
            };
            let typed = visible.is_typed();
            let items = state.inbox.get(&seat.id).map(|i| i.items.as_slice()).unwrap_or_default();
            let came = |i: &&Item| {
                let seq = i.id.0.trim_start_matches('i').split('.').next();
                let seq = seq.and_then(|n| n.parse().ok()).unwrap_or(0);
                resumed || events.iter().any(|e| e.seq == seq || e.seq == i.turned)
            };
            let fresh: Vec<&Item> = items
                .iter()
                .filter(|i| {
                    !i.state(typed).is_over() && i.state(typed) <= crate::ItemState::Delivered
                })
                .filter(came)
                .filter(|i| visible.may_get(i))
                .collect();
            let strayed = fresh.iter().find_map(|i| match &i.what {
                What::Strayed(t) => Notice::strayed(state.task(t)?.strayed.first()?),
                _ => None,
            });
            let due = fresh.iter().find(|i| i.asks().is_due());
            let notice = match (due, strayed) {
                (_, Some(notice)) => notice,
                (Some(item), None) => on(state, item).unwrap_or_else(Notice::news),
                (None, None) if !fresh.is_empty() => Notice::news(),
                _ => continue,
            };
            let wake = due.filter(|_| state.policy != Policy::Manual).map(|i| why(state, i));
            add(Effect::Tell { seat: seat.id, notice, wake });
        }
    }

    /// What is due for longer than the budget says. The item stays.
    pub fn overdue(&self, at: Millis) -> Vec<Overdue> {
        let mut out = Vec::new();
        if self.paused || self.closed {
            return out;
        }
        for branch in self.branches.iter().filter(|b| b.is_open()) {
            let Some(state) = self.state(&branch.id) else {
                continue;
            };
            let here = |seat: &SeatId| state.seat(*seat).is_some_and(|s| s.is_present());
            for (seat, inbox) in state.inbox.iter().filter(|(s, _)| here(s)) {
                for item in
                    inbox.items.iter().filter(|i| i.is_due() && i.need != crate::inbox::Need::Do)
                {
                    let minutes = at.saturating_sub(item.at) / 60_000;
                    if minutes >= u64::from(state.budget.remind) {
                        out.push(Overdue {
                            branch: branch.id.clone(),
                            seat: *seat,
                            item: item.id.clone(),
                            minutes,
                            given_up: minutes >= u64::from(state.budget.give_up),
                        });
                    }
                }
            }
        }
        out
    }
}

fn touches_all(body: &Body) -> bool {
    matches!(
        body,
        Body::Resumed {}
            | Body::Lost { .. }
            | Body::Returned { .. }
            | Body::JoinedIn { .. }
            | Body::Left { .. }
            | Body::Replaced { .. }
    )
}

/// The one thing that the sentence names, by its form only.
fn on(state: &State, item: &Item) -> Option<Notice> {
    let id = match &item.what {
        What::Turn(t) => state.turn(t)?.about.as_ref()?.as_str(),
        What::Asked(e) => e.as_str(),
        What::Task(t) | What::Conflict(t) => t.as_str(),
        What::Review { task, .. } | What::Repair { task, .. } => task.as_str(),
        other => other.decision()?.as_str(),
    };
    Notice::due(id)
}

fn why(state: &State, item: &Item) -> RingWhy {
    match &item.what {
        What::Turn(t) if state.turn(t).is_some_and(|t| t.by.is_person()) => RingWhy::Word,
        What::Note(_) => RingWhy::Word,
        What::Asked(e) => match state.envelope(e).map(|e| e.asks) {
            Some(Asked::Proposal | Asked::Map | Asked::Split | Asked::Review) => RingWhy::Phase,
            _ => RingWhy::Due,
        },
        What::Task(_) | What::Checks => RingWhy::Phase,
        _ => RingWhy::Due,
    }
}
