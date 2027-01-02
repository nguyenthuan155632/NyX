//! What a project decided, when the talk is long gone: what is kept of a
//! Council, who may read it, and how it is found again.

mod find;
mod keep;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::council::Council;
use crate::evidence::Watch;
use crate::ids::{BranchId, Commit, CouncilId, DecisionId, Hash, MemId, Millis, SeatId, none};
use crate::refusal::{Code, Refusal, no};
use crate::seat::{Company, Occupant, Sure};
use crate::stance::{Person, Ruling, Say};

pub use find::{Found, LEAST, MAX_FOUND, Query};
pub use keep::MAX_WORDS;

/// One decision that lasts as long as its project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remembered {
    pub id: MemId,
    pub title: String,
    pub wording: String,
    #[serde(default, skip_serializing_if = "none")]
    pub why: String,
    /// What else was thought of, and why it was not taken.
    #[serde(default, skip_serializing_if = "none")]
    pub rejected: Vec<(String, String)>,
    /// A program, where it stood, and its concern or objection.
    #[serde(default, skip_serializing_if = "none")]
    pub stances: Vec<(String, Say, Option<String>)>,
    /// None: they agreed, and the person approved it with the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling: Option<Ruling>,
    #[serde(default, skip_serializing_if = "none")]
    pub evidence: Vec<Short>,
    #[serde(default, skip_serializing_if = "none")]
    pub files: Vec<String>,
    /// By the agents, with other words for the same; seen by the person.
    #[serde(default, skip_serializing_if = "none")]
    pub words: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub reopen_if: Vec<Watch>,
    #[serde(default)]
    pub state: MemState,
    pub from: (CouncilId, DecisionId, Hash),
    pub at: Millis,
}

/// Evidence in short. It stays when the output is long deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Short {
    pub what: String,
    #[serde(default, skip_serializing_if = "none")]
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<Commit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemState {
    #[default]
    Stands,
    /// It holds until an approval replaces it.
    Challenged(CouncilId),
    Replaced(MemId),
    Archived,
}

/// The memory of one project, as its file has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub records: Vec<Remembered>,
    /// Lines that could not be read. They are left as they are.
    pub unread: usize,
}

impl Memory {
    /// Reads the file. A later line with the same id takes the place of the
    /// earlier one.
    pub fn read(text: &str) -> Self {
        let mut memory = Self::default();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<Remembered>(line) {
                Ok(new) => match memory.records.iter_mut().find(|r| r.id == new.id) {
                    Some(old) => *old = new,
                    None => memory.records.push(new),
                },
                Err(_) => memory.unread += 1,
            }
        }
        memory
    }

    pub fn get(&self, id: &MemId) -> Option<&Remembered> {
        self.records.iter().find(|r| r.id == *id)
    }

    /// The name of the next record.
    pub fn next(&self) -> u32 {
        let numbers = self.records.iter().filter_map(|r| r.id.0.strip_prefix('m')?.parse().ok());
        numbers.max().unwrap_or(0u32).saturating_add(1)
    }
}

impl Remembered {
    /// Its line in the file, without the end of it.
    pub fn line(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// As an agent or a phone gets it.
    pub fn json(&self) -> Value {
        let stands: Vec<Value> = self
            .stances
            .iter()
            .map(|(who, say, concern)| json!({ "who": who, "say": say.word(), "concern": concern }))
            .collect();
        let rejected: Vec<Value> =
            self.rejected.iter().map(|(what, why)| json!({ "what": what, "why": why })).collect();
        json!({
            "id": self.id, "title": self.title, "text": self.wording, "why": self.why,
            "rejected": rejected, "stances": stands,
            "ruled": self.ruling.as_ref().map(|r| json!({ "yes": r.yes, "why": r.why })),
            "evidence": self.evidence, "files": self.files, "state": self.state, "at": self.at,
        })
    }
}

/// `file` without any line of the record `id`, to be written in place of it.
/// A line that cannot be read stays, unless it has the id in it.
pub fn forget(file: &str, id: &MemId) -> String {
    #[derive(Deserialize)]
    struct Named {
        id: MemId,
    }
    let quoted = format!("\"{id}\"");
    let stays = |line: &&str| match serde_json::from_str::<Named>(line) {
        Ok(named) => named.id != *id,
        Err(_) => !line.contains(&quoted),
    };
    file.lines().filter(stays).flat_map(|line| [line, "\n"]).collect()
}

/// A yes of the person, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    pub by: Person,
    pub at: Millis,
}

/// What the person allowed for one project: nothing at first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grants {
    /// May agents read what this project decided?
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<Given>,
    /// Each company by itself.
    #[serde(skip_serializing_if = "none")]
    pub companies: BTreeMap<Company, Given>,
}

impl Grants {
    /// Both, or it is a no. Of a model that is not known it is a no.
    pub fn may(&self, who: &Occupant, known: Sure, sealed: bool) -> bool {
        let company = who.company().is_some_and(|c| self.companies.contains_key(&c));
        may_recall(self.project.is_some(), company, known, sealed)
    }
}

/// The rule of the memory in one place.
pub fn may_recall(project: bool, provider: bool, known: Sure, sealed: bool) -> bool {
    project && provider && known.is_sure() && !sealed
}

impl Council {
    /// If a seat may be given anything of the memory. Asked before it is
    /// searched. The answer tells neither which consent is missing nor if there
    /// is a memory. What it got is written with [`Do::Recall`](crate::Do::Recall).
    pub fn may_recall(
        &self,
        branch: &BranchId,
        seat: SeatId,
        known: Sure,
        helper: bool,
        grants: &Grants,
    ) -> Result<(), Refusal> {
        let closed = || no(Code::NotAllowed, "The memory of this project is not open to you.");
        let Some(state) = self.state(branch) else { return closed() };
        let Some(sits) = state.seat(seat).filter(|s| s.is_present()) else { return closed() };
        let known = known.min(sits.sure);
        if helper || !known.is_sure() {
            return closed();
        }
        if state.is_sealed() {
            return no(Code::Sealed, "You think alone now. What was decided before comes later.");
        }
        match sits.occupant() {
            Some(who) if grants.may(who, known, false) => Ok(()),
            _ => closed(),
        }
    }
}
