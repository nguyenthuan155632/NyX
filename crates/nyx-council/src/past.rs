//! How it was at some moment. It can be looked at, and nothing else: there is
//! no way to act on it, and so nothing can happen by looking.

use crate::branch::{Branch, Comparison, compare};
use crate::council::{Council, Head};
use crate::event::{Body, Event};
use crate::ids::{BranchId, Seq};
use crate::log::Log;
use crate::plan::Standing;
use crate::state::State;

/// A moment of one branch.
#[derive(Clone, Debug)]
pub struct Past {
    council: Council,
    branch: BranchId,
}

impl Past {
    pub(crate) fn at(log: &Log, branch: BranchId, seq: Seq) -> Self {
        Self::near(&Council::new(), log, branch, seq)
    }

    /// The same from a state that is nearer: one of a snapshot from before
    /// `seq`, so that not all has to be done again.
    pub fn near(from: &Council, log: &Log, branch: BranchId, seq: Seq) -> Self {
        // Before a branch began its past is that of its parent.
        let (mut branch, mut seq) = (branch, seq);
        for (at, fork) in way(log, &branch) {
            if seq >= at {
                break;
            }
            seq = seq.min(fork.at);
            branch = fork.parent.clone();
        }
        let mut council = if from.seq <= seq {
            from.clone()
        } else {
            Council { only: from.only.clone(), ..Council::new() }
        };
        for event in log.events().take_while(|e| e.seq <= seq) {
            council.apply(event);
        }
        if council.state(&branch).is_none() {
            branch = BranchId::main();
        }
        Self { council, branch }
    }

    /// Only the state of `branch`, for one that begins with it.
    pub(crate) fn state_of(log: &Log, branch: &BranchId, seq: Seq) -> State {
        let only = way(log, branch).into_iter().map(|(_, fork)| fork.id.clone()).collect();
        let from = Council { only: Some(only), ..Council::new() };
        Self::near(&from, log, branch.clone(), seq).state().clone()
    }

    pub fn state(&self) -> &State {
        self.council.state(&self.branch).unwrap_or_else(|| self.council.main())
    }

    /// Consent, limits and a pause as they were then.
    pub fn head(&self) -> &Head {
        &self.council
    }

    pub fn branch(&self) -> &BranchId {
        &self.branch
    }

    pub fn standing(&self) -> Standing {
        Standing::of(&self.council, self.state())
    }

    /// What differs between two moments.
    pub fn compare(&self, other: &Self) -> Comparison {
        compare(self.state(), other.state())
    }
}

/// How `branch` and those it came from began, the last one first. Each began
/// before the one that came from it, whatever the log says.
fn way<'a>(log: &'a Log, branch: &BranchId) -> Vec<(Seq, &'a Branch)> {
    let mut out: Vec<(Seq, &Branch)> = Vec::new();
    let mut wanted = branch;
    for event in log.events().rev() {
        if let Body::Forked { fork } = &event.body
            && fork.id == *wanted
        {
            out.push((event.seq, fork));
            wanted = &fork.parent;
        }
    }
    out
}

impl Event {
    /// If it is a moment that mattered: where the bar of Replay has a mark.
    /// A stance is one only if it is another than before, which
    /// [`turning_points`](crate::moves::turning_points) tells.
    pub fn matters(&self) -> bool {
        matches!(
            self.body,
            Body::OpenedUp { dropped: false, .. }
                | Body::Attached { .. }
                | Body::ExperimentEnded { .. }
                | Body::DecisionAdded { .. }
                | Body::Reworded { .. }
                | Body::Ruled { .. }
                | Body::Reopened { .. }
                | Body::ReplacedBy { .. }
                | Body::Tripped { .. }
                | Body::ObjectiveChanged { .. }
                | Body::Approved { .. }
                | Body::Forked { .. }
                | Body::TakenOver { .. }
                | Body::Lost { .. }
                | Body::Replaced { .. }
                | Body::Landed { .. }
                | Body::Closed { .. }
        )
    }
}
