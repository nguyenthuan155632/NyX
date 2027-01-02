//! What a phone can watch besides the panes, each as a whole: it is sent all of
//! it when anything in it changed.

use crate::client::Event;
use crate::latest::Snapshot;
use crate::look::LookTarget;
use crate::wire::FromMac;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Topic {
    /// The repositories there are.
    GitRepos,
    /// What changed in the one with this id.
    GitStatus(String),
    /// The reviews, and who can take a request.
    Findings,
    /// The Councils there are, each in a line.
    Councils,
    /// One of them, as one branch of it has it. None is the first.
    Council { council: String, branch: Option<String> },
    /// What something looks like. When that is found out is for
    /// `server/gaze.rs`, not for `server/watches.rs` as with the others.
    Look(LookTarget),
}

/// What there is of a topic at one moment, as it is sent.
#[derive(Debug)]
pub(crate) struct Shot {
    /// Higher for one that was asked for later.
    pub revision: u64,
    pub message: FromMac,
}

impl Snapshot for Shot {
    fn revision(&self) -> u64 {
        self.revision
    }

    fn looks_like(&self, other: &Self) -> bool {
        match (&self.message, &other.message) {
            // When it was read makes no difference.
            (FromMac::GitStatus { repo, status }, FromMac::GitStatus { repo: other, status: before }) => repo == other && status.says(before),
            (FromMac::Findings { reviews, agents }, FromMac::Findings { reviews: before, agents: others }) => reviews.says(before) && agents == others,
            (FromMac::Councils { councils }, FromMac::Councils { councils: before }) => councils.says(before),
            (FromMac::Council { council, branch, view }, FromMac::Council { council: other, branch: another, view: before }) => {
                council == other && branch == another && view.says(before)
            }
            // When it was taken makes none either.
            (FromMac::Look { shot, .. }, FromMac::Look { shot: before, .. }) => shot.shows(before),
            (message, other) => message == other,
        }
    }
}

impl Topic {
    /// What `event` is about, when that is one of these.
    pub(crate) fn of(event: &Event) -> Option<Self> {
        match event {
            Event::GitRepos { .. } => Some(Topic::GitRepos),
            Event::GitStatus { repo, .. } => Some(Topic::GitStatus(repo.clone())),
            Event::Findings { .. } => Some(Topic::Findings),
            Event::Councils { .. } => Some(Topic::Councils),
            Event::Council { council, branch, .. } => Some(Topic::Council { council: council.clone(), branch: branch.clone() }),
            Event::Look { target, .. } | Event::LookFailed { target, .. } => Some(Topic::Look(*target)),
            Event::Workspace { .. } | Event::Term { .. } | Event::TermStatus { .. } | Event::Agent { .. }
            | Event::AgentSub { .. } | Event::Note { .. } | Event::Closed { .. } => None,
        }
    }

    /// The one that `git_watch` and `git_unwatch` name.
    pub(crate) fn git(repo: Option<String>) -> Self {
        repo.map_or(Topic::GitRepos, Topic::GitStatus)
    }

    /// The one that `council_watch` and `council_unwatch` name.
    pub(crate) fn council(council: Option<String>, branch: Option<String>) -> Self {
        council.map_or(Topic::Councils, |council| Topic::Council { council, branch: crate::council::branch(branch) })
    }
}
