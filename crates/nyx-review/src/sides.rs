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
    /// The branch that is compared, also that of a pull request, when another
    /// one is checked out, or the commit when it was on no branch: then the
    /// files as they are are not those of the review.
    pub away: Option<String>,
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
            (Comparison::Branch { base: followed(repo, name, &base, at.branch.as_deref())? }, Snapshot { base: Some(base), merge_base: Some(merge_base), ..at })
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

/// What a review against `name`, which is `commit` now, is compared with from
/// now on. A branch or a tag is followed by its name, as a branch goes on and
/// so may the base. Anything else, as `HEAD~1`, would be another commit after
/// the next one, and so would the reviewed branch itself: for those it is the
/// commit that it is now.
fn followed(repo: &Repo, name: &str, commit: &str, branch: Option<&str>) -> Result<String, String> {
    let full = repo.ref_name(name).map_err(text)?.filter(|full| *full != "HEAD" && branch.is_none_or(|own| *full != format!("refs/heads/{own}")));
    let Some(full) = full else { return Ok(commit.into()) };
    // `@{upstream}` stands for another branch once another is checked out.
    let known = ["refs/heads/", "refs/remotes/", "refs/tags/"].iter().find_map(|start| full.strip_prefix(start)).unwrap_or(&full);
    let same = known == name || repo.resolve(known).is_ok_and(|now| now == commit);
    Ok(if same { known.into() } else { full })
}

/// Whether the commit that is checked out is `commit`, or comes after it.
pub(crate) fn has(repo: &Repo, commit: &str) -> bool {
    let Ok((Some(head), commit)) = repo.head_commit().and_then(|head| Ok((head, repo.resolve(commit)?))) else { return false };
    head == commit || repo.merge_base(&head, &commit).is_ok_and(|base| base == Some(commit))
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
    fn of(old: At, new: At) -> Sides {
        Sides { old, new, away: None }
    }

    /// As they were when the review began. What is staged and the files have
    /// no past, so for those it is how they are now.
    pub fn then(comparison: &Comparison, at: &Snapshot) -> Result<Sides, String> {
        let commit = |sha: &Option<String>| sha.clone().map_or(At::Nothing, At::Commit);
        Ok(match comparison {
            Comparison::Working => Sides::of(commit(&at.head), At::Files),
            Comparison::Staged => Sides::of(commit(&at.head), At::Staged),
            Comparison::Commit { commit: sha } => Sides::of(commit(&at.merge_base), At::Commit(sha.clone())),
            Comparison::Branch { .. } | Comparison::PullRequest { .. } => match (&at.merge_base, &at.head) {
                (Some(from), Some(to)) => Sides::of(At::Commit(from.clone()), At::Commit(to.clone())),
                _ => return Err(format!("the review of {} does not say which commits it compares", comparison.label(at))),
            },
        })
    }

    /// As they are now. A branch is the one the review began on, whatever is
    /// checked out; when it is gone, it is what it was when the review began,
    /// and so is a base whose name is gone. A HEAD that was on no branch is the
    /// commit that it was, as nothing says what goes on from it. A pull request is what `pull` says
    /// it is by now, or without it what it was. It is checked out when its
    /// branch is, or its last commit, whatever the branch is called here.
    pub fn now(repo: &Repo, comparison: &Comparison, at: &Snapshot, pull: Option<&PrEnds>) -> Result<Sides, String> {
        let head = || repo.head_commit().map_err(text);
        match comparison {
            Comparison::Working | Comparison::Staged => Sides::then(comparison, &Snapshot { head: head()?, ..Snapshot::default() }),
            Comparison::Commit { .. } => Sides::then(comparison, at),
            Comparison::Branch { base } => {
                let (head, away) = match &at.branch {
                    Some(own) if repo.head_branch().map_err(text)?.as_ref() == Some(own) => (head()?, None),
                    Some(own) => (repo.resolve(&format!("refs/heads/{own}")).ok().or_else(|| at.head.clone()), Some(own.clone())),
                    None => (at.head.clone(), at.head.as_ref().filter(|sha| !has(repo, sha)).map(|sha| short(sha).to_string())),
                };
                let head = head.ok_or("there is no commit yet")?;
                let from = repo.resolve(base).ok().and_then(|base| repo.merge_base(&base, &head).ok().flatten()).or_else(|| at.merge_base.clone());
                let from = from.ok_or_else(|| format!("there is no {base} any more"))?;
                Ok(Sides { away, ..Sides::of(At::Commit(from), At::Commit(head)) })
            }
            Comparison::PullRequest { number } => {
                let (sides, branch, commit) = match pull {
                    Some(ends) if at.head.as_ref() != Some(&ends.head_sha) || at.base.as_ref() != Some(&ends.base_sha) => {
                        let from = pull_base(repo, u32::try_from(*number).unwrap_or(0), ends)?;
                        (Sides::of(At::Commit(from), At::Commit(ends.head_sha.clone())), Some(&ends.head), Some(&ends.head_sha))
                    }
                    _ => (Sides::then(comparison, at)?, at.branch.as_ref(), at.head.as_ref()),
                };
                let here = (branch.is_some() && repo.head_branch().map_err(text)?.as_ref() == branch) || commit.is_some_and(|sha| has(repo, sha));
                let away = (!here).then(|| branch.cloned().unwrap_or_else(|| format!("#{number}")));
                Ok(Sides { away, ..sides })
            }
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
