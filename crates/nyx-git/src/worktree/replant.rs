//! The changes of the person as a commit to start from, and taking that commit
//! out again before anything is landed.

use crate::commit::words;
use crate::discard::no;
use crate::error::Result;
use crate::repo::Repo;
use crate::run::text;
use crate::scratch::Scratch;
use crate::status::{FileStatus, Operation, operation};
use crate::turns;

use super::Clash;
use super::join::check_name;

/// What came of putting commits elsewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replanted {
    /// The last of the new commits, which no branch has yet.
    Done(String),
    /// A commit does not go there. Nothing is under way any more.
    Conflicts(Vec<Clash>),
    /// Git gave up for another reason: what it printed.
    BrokenOff(String),
}

impl Repo {
    /// A commit of what this working tree has now: HEAD with the changes of the
    /// files that git tracks, staged or not. `None` when there are none. Files
    /// that git does not track are not in it. Neither the folder nor the index
    /// nor the list of stashes changes, and no branch has the commit.
    pub fn snapshot_commit(&self) -> Result<Option<String>> {
        if self.head_commit()?.is_none() {
            return Err(no("There is no commit yet that the changes could be told from"));
        }
        // Git brings the index up to date first: that is done to a copy.
        let scratch = Scratch::new(self)?;
        scratch.copy_index(self)?;
        // With a file that was only announced (`git add --intent-to-add`) git
        // would make none. It is a new one.
        let now = self.porcelain()?;
        let announced = now.unstaged.iter().filter(|file| file.status == FileStatus::Added).map(|file| (file.path.as_path(), None));
        self.put(Some(&scratch), announced, now.head.sha().map_or(0, str::len))?;
        let sha = text(&self.quiet().env("GIT_INDEX_FILE", scratch.index()).args(["stash", "create"]).run()?);
        Ok((!sha.is_empty()).then_some(sha))
    }

    /// Makes the commits after `from` up to `tip` again on top of `onto`. With
    /// `flat` in one line, without the merges among them; else merges are made
    /// again as well. The commits that were stay as they are, and so does every
    /// branch. Done in this worktree, which is a linked one on a `council/`
    /// branch with no change in it, and is on that branch again afterwards.
    pub fn replant(&self, onto: &str, from: &str, tip: &str, flat: bool) -> Result<Replanted> {
        let _turn = turns::files(self.git_dir())?;
        self.check_linked()?;
        let branch = self.head_branch()?.ok_or_else(|| no(format!("{} is on no branch", self.root().display())))?;
        check_name(&branch)?;
        let (onto, from, tip) = (self.resolve(onto)?, self.resolve(from)?, self.resolve(tip)?);
        if !self.contains(&tip, &from)? {
            return Err(no("The commits to put elsewhere do not come after the one they are to be taken from"));
        }
        self.forget_done()?;
        self.check_idle()?;
        self.check_clean()?;
        let merges = if flat { "--no-rebase-merges" } else { "--rebase-merges" };
        let out = self
            .quiet_merge()
            .args(["rebase", "--quiet", "--no-verify", "--no-autosquash", "--no-autostash", "--no-fork-point", "--no-stat", "--empty=drop", merges, "--onto", &onto, &from, &tip])
            .output()?;
        let came = if out.status.success() {
            Replanted::Done(self.resolve("HEAD")?)
        } else {
            let clashes = self.clashes()?;
            if clashes.is_empty() { Replanted::BrokenOff(words(&out)) } else { Replanted::Conflicts(clashes) }
        };
        self.back_to(&branch)?;
        Ok(came)
    }

    /// After a [`replant`](Repo::replant) that was broken off with the program:
    /// gives it up, and brings this worktree back to `branch`, a `council/` one.
    /// An error when somebody changed a file since: that would be lost.
    pub fn abort_replant(&self, branch: &str) -> Result<()> {
        let _turn = turns::files(self.git_dir())?;
        self.check_linked()?;
        check_name(branch)?;
        if operation(self.git_dir()) == Some(Operation::Rebase) {
            self.check_untouched()?;
        }
        self.back_to(branch)
    }

    fn back_to(&self, branch: &str) -> Result<()> {
        if operation(self.git_dir()) == Some(Operation::Rebase) {
            self.quiet_merge().args(["rebase", "--abort"]).run()?;
        }
        if self.head_branch()?.as_deref() == Some(branch) {
            return Ok(());
        }
        self.quiet_merge().args(["switch", "--quiet", "--no-guess", branch]).run().map(drop)
    }
}
