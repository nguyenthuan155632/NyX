//! Whether a branch moved since it was last looked at, how, and what came.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::log::Commit;
use crate::repo::Repo;
use crate::run::check_rev;
use crate::status::FileChange;

/// What became of a ref since it was at a known commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    /// It is where it was.
    Still,
    /// It went on from there.
    Ahead {
        /// Where it is.
        now: String,
        /// The files that differ. A renamed one is both its names.
        files: Vec<PathBuf>,
    },
    /// The commit it was at is not in it any more.
    Rewritten {
        now: String,
        /// As above; `None` when the old commit is not there any more to
        /// compare with.
        files: Option<Vec<PathBuf>>,
    },
    /// There is no such ref: it was deleted or renamed.
    Gone,
}

/// A commit with its files.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitFiles {
    /// The commit, without the refs that point at it.
    pub commit: Commit,
    /// What it changed against its first parent.
    pub files: Vec<FileChange>,
}

impl Repo {
    /// What became of the ref with the full name `name`, such as
    /// `refs/heads/main`, since it was at commit `known`. No server is asked.
    pub fn moved_since(&self, name: &str, known: &str) -> Result<Moved> {
        self.check_full(name)?;
        check_rev(known)?;
        let Some(now) = self.tip(name)? else { return Ok(Moved::Gone) };
        if now == known {
            return Ok(Moved::Still);
        }
        if self.tip(known)?.is_none() {
            return Ok(Moved::Rewritten { now, files: None });
        }
        let files = self.files_between(known, &now)?;
        Ok(if self.contains(&now, known)? { Moved::Ahead { now, files } } else { Moved::Rewritten { now, files: Some(files) } })
    }

    /// Whether `commit` is `rev` or in its history. One that is not in this
    /// repository is in no history.
    pub fn contains(&self, rev: &str, commit: &str) -> Result<bool> {
        check_rev(commit)?;
        let rev = self.resolve(rev)?;
        let Some(commit) = self.tip(commit)? else { return Ok(false) };
        Ok(self.read().args(["merge-base", "--is-ancestor", &commit, &rev]).output()?.if_any()?.is_some())
    }

    /// The files that differ between two commits, by path. A renamed one is both
    /// its names.
    pub fn files_between(&self, from: &str, to: &str) -> Result<Vec<PathBuf>> {
        let files: BTreeSet<PathBuf> = self.tree_changes(from, to)?.into_iter().map(|change| change.path).collect();
        Ok(files.into_iter().collect())
    }

    /// The commits of `tip` that are not in `base`, with their files, the newest
    /// first and at most `limit`.
    pub fn commits_since(&self, base: &str, tip: &str, limit: usize) -> Result<Vec<CommitFiles>> {
        let (base, tip) = (self.resolve(base)?, self.resolve(tip)?);
        let with_files = |commit: Commit| Ok(CommitFiles { files: self.commit_files(&commit.sha)?, commit });
        self.commits_between(&tip, &base, limit)?.into_iter().map(with_files).collect()
    }

    /// An error unless `name` is the whole name of a ref: `main` alone could be a
    /// tag as well, `HEAD` is whatever is checked out, and `refs/heads/main~1` is
    /// another commit.
    pub(super) fn check_full(&self, name: &str) -> Result<()> {
        check_rev(name)?;
        let is_name = name.starts_with("refs/") && self.read().args(["check-ref-format", name]).output()?.status.success();
        if is_name { Ok(()) } else { Err(Error::InvalidName(format!("{name} is not the whole name of a branch"))) }
    }
}
