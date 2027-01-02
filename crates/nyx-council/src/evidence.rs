//! Evidence and experiments, and the wires that guard a decision.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{Commit, DecisionId, EvidenceId, ExperimentId, Hash, SeatId, Seq, none};

/// Something that lies in a file of its own, named by its content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyRef {
    pub hash: Hash,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Command,
    Browser,
    File,
    Person,
    Review,
}

/// If NyX saw it happen, or was only told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seen {
    ByNyx,
    #[default]
    OnlyTold,
}

/// What the checks of the plan said of a joined commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRun {
    pub commit: Commit,
    pub passed: bool,
    /// Where it failed: files, or tests by their file.
    #[serde(default, skip_serializing_if = "none")]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: EvidenceId,
    pub title: String,
    /// In the words of who attached it.
    #[serde(default, skip_serializing_if = "none")]
    pub shows: String,
    #[serde(default, skip_serializing_if = "none")]
    pub about: Vec<DecisionId>,
    pub from: Source,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The first lines of it.
    #[serde(default, skip_serializing_if = "none")]
    pub head: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<BodyRef>,
    #[serde(default, skip_serializing_if = "none")]
    pub seen: Seen,
    /// What it repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeats: Option<EvidenceId>,
    #[serde(default, skip_serializing_if = "none")]
    pub partial: bool,
    /// Kept by who attached it until it is published.
    #[serde(default, skip_serializing_if = "none")]
    pub private: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<CheckRun>,
    /// None: the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<SeatId>,
    /// Who said it was known by its own word only.
    #[serde(default, skip_serializing_if = "none")]
    pub own_word: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub at: Seq,
}

/// What a seat says before the result is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Would {
    pub if_supported: Move,
    pub if_refuted: Move,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub text: String,
    /// If it would change its mind then.
    pub moves: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Supports,
    Refutes,
    Neither,
}

/// What came out, by the one who ran it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceId>,
    #[serde(default, skip_serializing_if = "none")]
    pub partial: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default)]
    pub minutes: u32,
    #[serde(default)]
    pub threads: u32,
    #[serde(default)]
    pub network: bool,
}

/// A small contract that all sign before the result is known.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Experiment {
    pub id: ExperimentId,
    pub about: DecisionId,
    pub hypothesis: String,
    #[serde(default, skip_serializing_if = "none")]
    pub setup: String,
    pub command: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub collect: Vec<String>,
    pub supports_if: String,
    pub refutes_if: String,
    #[serde(default, skip_serializing_if = "none")]
    pub limits: Limits,
    #[serde(default, skip_serializing_if = "none")]
    pub signed: BTreeMap<SeatId, Would>,
    /// Who runs it now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<SeatId>,
    #[serde(default, skip_serializing_if = "none")]
    pub results: BTreeMap<SeatId, Ran>,
}

impl Experiment {
    /// If someone would change its mind by one of the results. Else it is not
    /// worth running, and the person is told before it starts.
    pub fn is_worth_it(&self) -> bool {
        self.signed.values().any(|w| w.if_supported.moves || w.if_refuted.moves)
    }

    /// What it settles: nothing while it was stopped half way, or while two who
    /// ran it do not say the same.
    pub fn outcome(&self) -> Option<Outcome> {
        let mut whole = self.results.values().filter(|r| !r.partial).map(|r| r.outcome);
        let first = whole.next()?;
        whole.all(|o| o == first).then_some(first)
    }

    pub fn is_over(&self) -> bool {
        self.running.is_none() && self.results.values().any(|r| !r.partial)
    }
}

/// What has to go wrong for a decision to be shaken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Watch {
    Command { contains: String },
    Finding(String),
    Files(Vec<String>),
}
