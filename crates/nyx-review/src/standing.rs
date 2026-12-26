//! What became of a finding, apart from what it says: its status, and whether
//! anybody checked. They are two facts. *Resolved* is what somebody says who
//! changed the code; *verified* is what somebody saw who looked again. Each
//! keeps who said so, and neither follows from the other.
//!
//! The person at the screen may say all of it, of any finding. A reviewer
//! may say of its own findings, and the one who started the review of all,
//! that somebody has it, that it is resolved, or neither again, and what a
//! check came to. Whether a finding is one at all is the person's to say, so
//! only they acknowledge or dismiss it, and what they dismissed or resolved
//! stays so. What they acknowledged or assigned a reviewer may go on with, but
//! not undo: opened again, it is what the person said ([`Item::person`]).
//!
//! [`Item::person`]: crate::Item::person

use serde::{Deserialize, Serialize};

use crate::attempt::AttemptId;
use crate::limits::{self, MAX_AGENT, MAX_NOTE};
use crate::reviewer::By;

/// Where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Nobody said anything yet.
    #[default]
    Open,
    /// The person takes it for an issue.
    Acknowledged,
    /// Somebody is at it.
    Assigned,
    /// The person wants nothing done about it.
    Dismissed,
    /// Somebody says that it is gone.
    Resolved,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::Open, Status::Acknowledged, Status::Assigned, Status::Dismissed, Status::Resolved];

    /// As a command and a filter know it: `open`.
    pub fn name(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Acknowledged => "acknowledged",
            Status::Assigned => "assigned",
            Status::Dismissed => "dismissed",
            Status::Resolved => "resolved",
        }
    }

    pub fn parse(word: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|s| s.name() == word)
    }

    /// Only the person says so.
    pub fn is_the_persons(self) -> bool {
        matches!(self, Status::Acknowledged | Status::Dismissed)
    }

    /// Nothing is left to do about it.
    pub fn is_settled(self) -> bool {
        matches!(self, Status::Dismissed | Status::Resolved)
    }
}

/// A status, and what was said with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Standing {
    pub status: Status,
    /// Who has it, when it is assigned: any name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Who said so; nobody, as long as it is as it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Standing {
    pub fn is_default(&self) -> bool {
        *self == Standing::default()
    }

    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        match (&self.to, self.status) {
            (None, Status::Assigned) => return Err("whom it is assigned to is not said".into()),
            (Some(to), Status::Assigned) => limits::line("whom it is assigned to", to, MAX_AGENT)?,
            (Some(_), other) => return Err(format!("{} is not said of anybody; only assigned is", other.name())),
            (None, _) => {}
        }
        check_note(self.note.as_deref())
    }
}

/// What came of looking again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Verification {
    /// It does not happen any more; else it still does.
    pub passed: bool,
    pub by: By,
    /// How it was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The attempt of the review that shows it; `None` when it is only said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<AttemptId>,
    /// When the person looked for themselves, in ms since 1970. Only of what a
    /// run found, whose attempts have a time too: what ran before that says
    /// nothing against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

impl Verification {
    /// `verified` or `failed`.
    pub fn name(&self) -> &'static str {
        if self.passed { "verified" } else { "failed" }
    }
}

/// As `Verification::name`, also of what nobody checked: `unverified`.
pub fn verified(v: Option<&Verification>) -> &'static str {
    v.map_or("unverified", Verification::name)
}

/// Whether `note` is one line, and not too long.
pub fn check_note(note: Option<&str>) -> Result<(), String> {
    note.map_or(Ok(()), |n| limits::line("note", n, MAX_NOTE))
}

/// Whether what was checked still holds once a finding is `status`: that it is
/// resolved takes back a check that failed, which was of the code before, and
/// that it is open again one that passed.
pub(crate) fn holds(v: &Verification, status: Status) -> bool {
    !matches!((status, v.passed), (Status::Resolved, false) | (Status::Open, true))
}
