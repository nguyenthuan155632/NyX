//! The two sides a review compares, and what is on each: a commit, what is
//! staged, or the files as they are. Every comparison is one pair of these, so
//! whatever reads a diff or a file of a review does it in one way. Git is only
//! ever read here, and GitHub not at all: for a pull request the caller says
//! which commits it compares ([`pull`] asks), and both have to be in the
//! repository already.

use std::path::Path;

use nyx_git::github::{GitHub, PrEnds};
use nyx_git::{Diff, DiffLimits, Repo};

use crate::anchor::fingerprint;
use crate::finding::Side;
use crate::limits::MAX_FILE;
use crate::review::{Comparison, Snapshot, short};

/// What a review that begins is to compare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Everything that differs from HEAD, untracked files too.
    Working,
    /// What is staged, against HEAD.
    Staged,
    /// HEAD against where it left this revision.
    Base(String),
    /// This revision against its parent.
    Commit(String),
    /// A pull request, and the commits it compares.
    Pull(u32, PrEnds),
}

/// What one side is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    /// Before the first commit.
    Nothing,
    Commit(String),
    Staged,
    Files,
}

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sides {
    old: At,
    new: At,
}

pub(crate) fn text(e: nyx_git::Error) -> String {
    e.to_string()
}

/// The commits pull request `number` compares, as GitHub says now. The one
/// thing a review asks it, and it changes nothing there.
pub fn pull(repo: &Repo, number: u32) -> Result<PrEnds, String> {
    GitHub::for_repo(repo).and_then(|gh| gh.pull_request_ends(number)).map_err(|e| format!("cannot look up #{number}: {e}"))
}

/// What to compare, and how it is right now.
pub fn begin(repo: &Repo, what: &What) -> Result<(Comparison, Snapshot), String> {
    let head = repo.head_commit().map_err(text)?;
    let at = Snapshot { branch: repo.head_branch().map_err(text)?, head: head.clone(), ..Snapshot::default() };
    Ok(match what {
        What::Working | What::Staged => {
            let comparison = if *what == What::Staged { Comparison::Staged } else { Comparison::Working };
            let diff = Sides::now(repo, &comparison, &at, None)?.diff(repo)?;
            (comparison, Snapshot { fingerprint: Some(fingerprint(&diff)), ..at })
        }
        What::Base(name) => {
            let head = head.ok_or("there is no commit yet, so there is nothing to compare with a base")?;
            let base = repo.resolve(name).map_err(|e| format!("there is no revision {name:?} to compare with: {e}"))?;
            let merge_base = repo.merge_base(&base, &head).map_err(text)?.ok_or_else(|| format!("HEAD and {name} have no commit in common"))?;
            (Comparison::Branch { base: name.clone() }, Snapshot { base: Some(base), merge_base: Some(merge_base), ..at })
        }
        What::Commit(name) => {
            let commit = repo.resolve(name).map_err(|e| format!("there is no commit {name:?}: {e}"))?;
            let parent = repo.parent(&commit).map_err(text)?;
            (Comparison::Commit { commit }, Snapshot { merge_base: parent, ..at })
        }
        What::Pull(number, ends) => {
            let merge_base = pull_base(repo, *number, ends)?;
            let at = Snapshot { branch: Some(ends.head.clone()), head: Some(ends.head_sha.clone()), base: Some(ends.base_sha.clone()), merge_base: Some(merge_base), fingerprint: None };
            (Comparison::PullRequest { number: u64::from(*number) }, at)
        }
    })
}

/// The commit the diff of pull request `number` starts from. Nothing is
/// fetched for it: a commit that is not here is named, and how to get it.
fn pull_base(repo: &Repo, number: u32, ends: &PrEnds) -> Result<String, String> {
    for (sha, from) in [(&ends.head_sha, format!("pull/{number}/head")), (&ends.base_sha, ends.base.clone())] {
        if repo.resolve(sha).is_err() {
            return Err(format!("commit {} of #{number} is not in this repository; get it first, as with git fetch origin {from}", short(sha)));
        }
    }
    let base = repo.merge_base(&ends.base_sha, &ends.head_sha).map_err(text)?;
    base.ok_or_else(|| format!("#{number} and {} have no commit in common", ends.base))
}

impl Sides {
    /// As they were when the review began. What is staged and the files have
    /// no past, so for those it is how they are now.
    pub fn then(comparison: &Comparison, at: &Snapshot) -> Result<Sides, String> {
        let commit = |sha: &Option<String>| sha.clone().map_or(At::Nothing, At::Commit);
        Ok(match comparison {
            Comparison::Working => Sides { old: commit(&at.head), new: At::Files },
            Comparison::Staged => Sides { old: commit(&at.head), new: At::Staged },
            Comparison::Commit { commit: sha } => Sides { old: commit(&at.merge_base), new: At::Commit(sha.clone()) },
            Comparison::Branch { .. } | Comparison::PullRequest { .. } => match (&at.merge_base, &at.head) {
                (Some(from), Some(to)) => Sides { old: At::Commit(from.clone()), new: At::Commit(to.clone()) },
                _ => return Err(format!("the review of {} does not say which commits it compares", comparison.label(at))),
            },
        })
    }

    /// As they are now. When a base's name is gone, it starts where it did
    /// when the review began. A pull request is what `pull` says it is by
    /// now, or without it what it was.
    pub fn now(repo: &Repo, comparison: &Comparison, at: &Snapshot, pull: Option<&PrEnds>) -> Result<Sides, String> {
        let head = || repo.head_commit().map_err(text);
        match comparison {
            Comparison::Working | Comparison::Staged => Sides::then(comparison, &Snapshot { head: head()?, ..Snapshot::default() }),
            Comparison::Commit { .. } => Sides::then(comparison, at),
            Comparison::Branch { base } => {
                let head = head()?.ok_or("there is no commit yet")?;
                let from = repo.resolve(base).ok().and_then(|base| repo.merge_base(&base, &head).ok().flatten()).or_else(|| at.merge_base.clone());
                let from = from.ok_or_else(|| format!("there is no {base} any more"))?;
                Ok(Sides { old: At::Commit(from), new: At::Commit(head) })
            }
            Comparison::PullRequest { number } => match pull {
                Some(ends) if at.head.as_ref() != Some(&ends.head_sha) || at.base.as_ref() != Some(&ends.base_sha) => {
                    let from = pull_base(repo, u32::try_from(*number).unwrap_or(0), ends)?;
                    Ok(Sides { old: At::Commit(from), new: At::Commit(ends.head_sha.clone()) })
                }
                _ => Sides::then(comparison, at),
            },
        }
    }

    pub fn diff(&self, repo: &Repo) -> Result<Diff, String> {
        let limits = DiffLimits::default();
        match (&self.old, &self.new) {
            (_, At::Files) => repo.working_diff(limits),
            (_, At::Staged) => repo.staged_diff(limits),
            (At::Commit(from), At::Commit(to)) => repo.range_diff(from, to, limits),
            (_, At::Commit(first)) => repo.commit_diff(first, limits),
            (_, At::Nothing) => Ok(Diff::default()),
        }
        .map_err(text)
    }

    /// The content of `path` on `side`; `None` when there is no such file.
    pub fn file(&self, repo: &Repo, side: Side, path: &str) -> Result<Option<Vec<u8>>, String> {
        let at = if side == Side::Old { &self.old } else { &self.new };
        let path = Path::new(path);
        match at {
            At::Nothing => Ok(None),
            At::Commit(sha) => repo.file_at(sha, path, MAX_FILE),
            At::Staged => repo.staged_file(path, MAX_FILE),
            At::Files => repo.working_file(path, MAX_FILE),
        }
        .map_err(text)
    }
}
