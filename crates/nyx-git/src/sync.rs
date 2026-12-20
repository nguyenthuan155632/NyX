//! Talking to remotes: fetch, pull, push and force push. Each runs with the
//! repository's network time limit.

use crate::error::{Error, Result};
use crate::log::Commit;
use crate::repo::Repo;
use crate::run::check_rev;

/// How a push treats a remote branch that has commits the local one lacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PushMode {
    /// A normal push; refused unless it fast-forwards the remote.
    #[default]
    Normal,
    /// Overwrite the remote branch, but only if it is still where it was at
    /// the last fetch (`--force-with-lease`).
    ForceWithLease,
    /// Overwrite the remote branch whatever it holds (`--force`).
    Force,
}

/// The most commits [`Repo::remote_only_commits`] lists.
const REMOTE_ONLY_LIMIT: usize = 50;

impl Repo {
    /// Fetches every remote, pruning remote branches that were deleted.
    pub fn fetch(&self) -> Result<()> {
        self.network().args(["fetch", "--quiet", "--prune", "--all"]).run().map(drop)
    }

    /// Pushes the current branch; see [`Repo::push_branch`].
    pub fn push(&self, mode: PushMode) -> Result<()> {
        let branch = self.current_branch()?.ok_or_else(|| Error::Other("HEAD is not on a branch".into()))?;
        self.push_branch(&branch, mode)
    }

    /// Pushes a local branch to where [`Repo::push_target`] says: its
    /// upstream when that is a branch on a remote. A branch with no upstream
    /// is pushed to a branch of the same name on `origin` (or the only
    /// remote), which becomes its upstream. A branch whose upstream is
    /// another local branch is pushed the same way, but keeps that upstream:
    /// pushing never moves a local branch.
    ///
    /// [`PushMode::ForceWithLease`] expects the remote branch where
    /// [`PushTarget::tracking`](crate::PushTarget::tracking) last saw it, or
    /// absent when there is none, so it removes exactly the commits
    /// [`Repo::remote_only_commits`] lists.
    pub fn push_branch(&self, branch: &str, mode: PushMode) -> Result<()> {
        let target = self.push_target(branch)?;
        let dst = format!("refs/heads/{}", target.branch);
        let mut git = self.network().args(["push", "--quiet"]);
        git = match mode {
            PushMode::Normal => git,
            PushMode::ForceWithLease => git.arg(format!("--force-with-lease={dst}:{}", target.tracking_sha.as_deref().unwrap_or(""))),
            PushMode::Force => git.arg("--force"),
        };
        if target.sets_upstream {
            git = git.arg("--set-upstream");
        }
        git.args([target.remote, format!("refs/heads/{branch}:{dst}")]).run().map(drop)
    }

    /// Pulls the current branch from its upstream, fast-forward only.
    /// [`Error::Diverged`] when both sides have new commits.
    pub fn pull(&self) -> Result<()> {
        let branch = self.current_branch()?.ok_or_else(|| Error::Other("HEAD is not on a branch".into()))?;
        self.pull_branch(&branch)
    }

    /// Brings a local branch up to its upstream, fast-forward only. The
    /// current branch is pulled (its files change); any other branch is
    /// moved without checking it out.
    pub fn pull_branch(&self, branch: &str) -> Result<()> {
        check_rev(branch)?;
        let up = self.upstream_of(branch)?.ok_or_else(|| Error::Other(format!("“{branch}” has no upstream branch to pull from")))?;
        if self.current_branch()?.as_deref() == Some(branch) {
            self.network().args(["pull", "--quiet", "--ff-only", "--no-rebase", "--no-edit", &up.remote, &up.remote_ref]).run().map(drop)
        } else {
            // Fetching into the local branch only ever fast-forwards it.
            self.network().args(["fetch", "--quiet", &up.remote, &format!("{}:refs/heads/{branch}", up.remote_ref)]).run().map(drop)
        }
    }

    /// The commits on the remote branch a push of `branch` writes to (see
    /// [`Repo::push_target`]) that the local branch does not have, as of the
    /// last fetch: what a force push would remove from the remote. Newest
    /// first, at most 50. Empty when that remote branch was never fetched.
    pub fn remote_only_commits(&self, branch: &str) -> Result<Vec<Commit>> {
        let target = self.push_target(branch)?;
        let Some(sha) = target.tracking_sha else { return Ok(Vec::new()) };
        self.commits_between(&sha, &format!("refs/heads/{branch}"), REMOTE_ONLY_LIMIT)
    }
}
