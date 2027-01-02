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
    let now = council.head.seq <= fork.at + 1;
    let mut state = match council.head.state(&parent) {
        Some(state) if now => state.clone(),
        _ => Past::at(council.log(), parent, fork.at).state().clone(),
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
    state.notes.retain(|n| !new.contains(&n.seat));
    state.evidence.retain(|e| !e.private || e.by.is_some_and(|s| !new.contains(&s)));
    state.unsure.retain(|u| !new.contains(&u.seat));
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
