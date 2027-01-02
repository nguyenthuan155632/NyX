//! What a branch begins with: everything that was known at its moment, but
//! for what belongs to sessions that do not talk in it.

use crate::branch::Branch;
use crate::council::Council;
use crate::past::Past;
use crate::seat::{SeatState, Sure};
use crate::state::State;
use crate::task::TaskState;

pub(super) fn state(council: &Council, fork: &Branch) -> State {
    let parent = council.head.branch(&fork.parent).map(|b| b.id.clone()).unwrap_or_default();
    // The moment is now if nothing was written since. Else the log has it.
    let now = council.head.seq <= fork.at.saturating_add(1);
    let mut state = match council.head.state(&parent) {
        Some(state) if now => state.clone(),
        _ => Past::state_of(council.log(), &parent, fork.at),
    };
    let new: Vec<_> = state.seats.iter().map(|s| s.id).filter(|s| !fork.who.shares(*s)).collect();
    for seat in state.seats.iter_mut().filter(|s| new.contains(&s.id)) {
        if seat.state != SeatState::Left {
            seat.state = SeatState::Invited;
        }
        seat.occupants.clear();
        seat.sure = Sure::Client;
        seat.invitation = None;
    }
    for seat in &new {
        state.inbox.remove(seat);
        for envelope in state.envelopes.iter_mut().filter(|e| e.is_closed()) {
            envelope.sealed.remove(seat);
            envelope.earlier.remove(seat);
        }
    }
    // Who is new did not sign: what is open needs a word of its own, and what
    // was settled stays.
    for seat in &new {
        state.take_back_open(*seat);
    }
    state.notes.retain(|n| !new.contains(&n.seat));
    state.evidence.retain(|e| !e.private || e.by.is_some_and(|s| !new.contains(&s)));
    // The person is asked about it where it was said.
    state.unsure.clear();
    // What runs ends in the branch in which it began.
    state.experiments.iter_mut().for_each(|x| x.running = None);
    for topic in state.topics.values_mut() {
        topic.next = None;
    }
    state.talk = Default::default();
    // Nothing is built in it before its own plan is approved.
    state.approvals.clear();
    for task in &mut state.tasks {
        if task.state == TaskState::Running {
            task.state = TaskState::Ready;
        }
        task.held = None;
    }
    state.trees.clear();
    state.may_commit.clear();
    (state.committing, state.joining, state.joined) = (None, None, None);
    (state.landing, state.landed) = (None, None);
    state.reviews.clear();
    state
}
