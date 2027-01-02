//! Pieces of work, the paths they may change, and who made what of them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{Commit, DecisionId, Hash, OpId, SeatId, Seq, TaskId, none};
use crate::nfc::nfc;
use crate::stance::Person;

/// A command, word for word, with its folder and its limits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub command: Vec<String>,
    /// Inside the repository; empty: its root.
    #[serde(default, skip_serializing_if = "none")]
    pub folder: String,
    #[serde(default, skip_serializing_if = "none")]
    pub minutes: u32,
    #[serde(default, skip_serializing_if = "none")]
    pub threads: u32,
}

impl Check {
    pub fn of(command: &str) -> Self {
        Self {
            command: command.split_whitespace().map(Into::into).collect(),
            folder: String::new(),
            minutes: 0,
            threads: 0,
        }
    }
}

/// Held is worked out, and not stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// Nobody has it.
    #[default]
    Open,
    Ready,
    Running,
    Done,
    Joined,
    Dropped,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<SeatId>,
    #[serde(default, skip_serializing_if = "none")]
    pub carries_out: Vec<DecisionId>,
    #[serde(default, skip_serializing_if = "none")]
    pub needs: Vec<TaskId>,
    /// Paths it may change.
    #[serde(default, skip_serializing_if = "none")]
    pub area: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub contracts: Vec<DecisionId>,
    /// What shows that it is done.
    #[serde(default, skip_serializing_if = "none")]
    pub done_when: Vec<String>,
    #[serde(default)]
    pub state: TaskState,
    /// What its owner said of it last.
    #[serde(default, skip_serializing_if = "none")]
    pub now: String,
    /// Its hash in the plan when it was done: of another one it has to be
    /// looked at again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_for: Option<Hash>,
    #[serde(default, skip_serializing_if = "none")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub commits: Vec<Made>,
    /// Files outside its area, as last seen.
    #[serde(default, skip_serializing_if = "none")]
    pub strayed: Vec<String>,
    /// Since when it waits though it was running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Seq>,
}

impl Task {
    /// Every decision it stands on by itself.
    pub fn grounds(&self) -> impl Iterator<Item = &DecisionId> {
        self.carries_out.iter().chain(&self.contracts)
    }

    pub fn is_over(&self) -> bool {
        matches!(self.state, TaskState::Done | TaskState::Joined)
    }

    /// If everything it changed is in a commit.
    pub fn is_committed(&self) -> bool {
        self.files.is_empty() || !self.commits.is_empty()
    }
}

/// A commit, known again after a rebase by its patch id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub commit: Commit,
    #[serde(default, skip_serializing_if = "none")]
    pub patch: String,
}

/// If one of two paths is the other, or a folder above it.
pub fn touches(one: &str, other: &str) -> bool {
    let (one, other) = (nfc(one.trim_end_matches('/')), nfc(other.trim_end_matches('/')));
    let inside = |a: &str, b: &str| {
        b.strip_prefix(a).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    inside(&one, &other) || inside(&other, &one)
}

/// If a changed `file` is inside `area`.
pub fn covers(area: &[String], file: &str) -> bool {
    let file = nfc(file);
    area.iter().any(|a| {
        file.strip_prefix(nfc(a.trim_end_matches('/')).as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// What a file is in Git: its mode and its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub mode: String,
    pub blob: String,
}

/// What the person allows NyX to commit for a seat: these very contents, on
/// this very parent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitApproval {
    pub task: TaskId,
    pub parent: Commit,
    /// None: removed. A renamed file is both.
    pub files: BTreeMap<String, Option<Blob>>,
    pub message: String,
    pub by: Person,
    pub op: OpId,
}

/// Three readings of a folder: the last commit, the index and the files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree<B> {
    pub parent: Commit,
    pub head: BTreeMap<String, B>,
    pub index: BTreeMap<String, B>,
}

/// The branch is not at the commit that was approved as the parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParentMoved;

/// What is committed, and what the index is afterwards, when `files` are
/// approved on `parent`. Only the approved contents are in the commit. In the
/// index only those paths move that were as in the last commit, or as approved:
/// what else is staged stays staged. No file of the folder is ever written.
pub fn commit_only<B: Clone + PartialEq>(
    tree: &Tree<B>,
    parent: &Commit,
    files: &BTreeMap<String, Option<B>>,
) -> Result<Tree<B>, ParentMoved> {
    if tree.parent != *parent {
        return Err(ParentMoved);
    }
    let mut after = tree.clone();
    for (path, content) in files {
        let staged = tree.index.get(path);
        let free = staged == tree.head.get(path) || staged == content.as_ref();
        put(&mut after.head, path, content);
        if free {
            put(&mut after.index, path, content);
        }
    }
    Ok(after)
}

fn put<B: Clone>(into: &mut BTreeMap<String, B>, path: &str, content: &Option<B>) {
    match content {
        Some(content) => drop(into.insert(path.to_owned(), content.clone())),
        None => drop(into.remove(path)),
    }
}

/// A join that was carried out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinedTree {
    pub commit: Commit,
    pub target: String,
    /// Where the target stood.
    pub tip: Commit,
    /// The plan it was joined for.
    pub plan: Hash,
    /// What the checks of the plan said. None: not run yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<bool>,
    pub at: Seq,
}

/// A join that is under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joining {
    /// In the order in which they are merged.
    pub branches: Vec<(SeatId, Commit)>,
    pub target: String,
    pub tip: Commit,
    /// The plan as it was then: of another one it is joined again.
    pub plan: Hash,
    pub tasks: Vec<TaskId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Merge,
    Rebase,
    /// The branch stays as it is.
    Leave,
}

/// The four things that an approval to land names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landing {
    pub commit: Commit,
    pub target: String,
    /// The target is moved only if it still stands here.
    pub tip: Commit,
    pub how: How,
}

/// The review of one task by another seat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReview {
    /// The id it has in `nyx review`.
    pub review: String,
    pub task: TaskId,
    pub by: SeatId,
    /// Findings that are still open. None: it is under way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<u32>,
}
