//! How it was at some moment. It can be looked at, and nothing else: there is
//! no way to act on it, and so nothing can happen by looking.

use crate::branch::{Comparison, compare};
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
        loop {
            let began = log.events().find_map(|e| match &e.body {
                Body::Forked { fork } if fork.id == branch => Some((e.seq, fork)),
                _ => None,
            });
            match began {
                Some((at, fork)) if seq < at => {
                    seq = seq.min(fork.at);
                    branch = fork.parent.clone();
                }
                _ => break,
            }
        }
        let mut council = if from.seq <= seq { from.clone() } else { Council::new() };
        for event in log.events().take_while(|e| e.seq <= seq) {
            council.apply(event);
        }
        if council.state(&branch).is_none() {
            branch = BranchId::main();
        }
        Self { council, branch }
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
