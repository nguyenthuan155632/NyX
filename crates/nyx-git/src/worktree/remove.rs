//! Removing a worktree, only when nothing is lost by it.

use std::path::{Path, PathBuf};

use crate::discard::no;
use crate::discard::place::{There, look};
use crate::error::Result;
use crate::log::{Commit, parse_log};
use crate::repo::Repo;
use crate::run::{bytes_to_path, records};
use crate::scratch::Scratch;
use crate::status::{Operation, operation};
use crate::tree::parse_changes;
use crate::turns;

use super::{MAX_LIST, Worktree};

/// The most commits told of a branch that is in no other.
const MAX_COMMITS: usize = 1000;

/// What is in a worktree and nowhere else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Losses {
    /// Files with changes that are not committed, staged or not, and also those
    /// that git was told to overlook (`update-index --assume-unchanged`).
    pub changed: Vec<PathBuf>,
    /// Files that git does not track.
    pub untracked: Vec<PathBuf>,
    /// The last commits of it that are in no other branch, here or on a remote,
    /// the newest first and at most a thousand.
    pub commits: Vec<Commit>,
    /// A merge or the like that is under way in it.
    pub operation: Option<Operation>,
    /// Files and folders that git ignores, such as what was built. They go with
    /// the worktree, and keep nobody from removing it.
    pub ignored: Vec<PathBuf>,
}

impl Losses {
    /// Nothing is lost when the worktree is removed.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.untracked.is_empty() && self.commits.is_empty() && self.operation.is_none()
    }
}

/// What came of removing a worktree.
#[derive(Clone, Debug, PartialEq)]
pub enum Removed {
    /// It is gone. Its branch stays.
    Done,
    /// It is there as it was, since this would be lost.
    Kept(Losses),
}

impl Repo {
    /// What would be lost with the worktree in the folder `at`.
    pub fn worktree_losses(&self, at: &Path) -> Result<Losses> {
        let tree = self.removable(at)?;
        self.losses(at, &tree)
    }

    /// Removes the worktree in the folder `at` when it is clean and its commits
    /// are in another branch. Else it stays, and the answer is what would be
    /// lost. Its branch stays in any case. Never the main one, nor one that is
    /// locked.
    pub fn remove_worktree(&self, at: &Path) -> Result<Removed> {
        let tree = self.removable(at)?;
        // Not under a commit that is being made there.
        let _turn = self.admin_dir(at)?.map(|dir| turns::files(&dir)).transpose()?;
        let losses = self.losses(at, &tree)?;
        if !losses.is_empty() {
            return Ok(Removed::Kept(losses));
        }
        // Git looks once more, and refuses when a file changed meanwhile.
        self.trees().args(["remove", "--"]).arg(&tree.path).run()?;
        Ok(Removed::Done)
    }

    fn removable(&self, at: &Path) -> Result<Worktree> {
        let shown = at.display();
        let tree = self.find_worktree(at)?.ok_or_else(|| no(format!("{shown} is not a worktree of this repository")))?;
        if tree.main {
            return Err(no(format!("{shown} is the folder of the repository itself, and is not removed")));
        }
        if let Some(why) = &tree.locked {
            return Err(no(format!("The worktree in {shown} is locked. {why}").trim_end()));
        }
        if tree.head.is_none() {
            // What it was at is known only from its own log, which would go too.
            return Err(no(format!("The branch of the worktree in {shown} is gone: make it again first")));
        }
        Ok(tree)
    }

    fn losses(&self, at: &Path, tree: &Worktree) -> Result<Losses> {
        let commits = self.only_in(tree)?;
        if tree.gone.is_some() {
            // Of the files only what was staged can still be had.
            let admin = self.admin_dir(at)?.ok_or_else(|| no(format!("{} is not a worktree of this repository", at.display())))?;
            let staged = self.read_at_most(MAX_LIST).arg("--git-dir").arg(&admin).args(["diff", "--cached", "--raw", "-z", "--no-abbrev", "--no-renames", "--no-ext-diff", "--"]).run()?;
            let changed = parse_changes(&staged)?.into_iter().map(|change| change.path).collect();
            return Ok(Losses { changed, commits, operation: operation(&admin), ..Losses::default() });
        }
        let tree = self.open_worktree(at)?;
        let now = tree.porcelain()?;
        let mut changed: Vec<PathBuf> = now.staged.iter().chain(&now.unstaged).flat_map(|file| file.paths()).map(PathBuf::from).collect();
        changed.extend(tree.overlooked()?);
        changed.sort();
        changed.dedup();
        let ignored = tree.read_at_most(MAX_LIST).args(["ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"]).run()?;
        Ok(Losses {
            changed,
            untracked: now.untracked.into_iter().map(|file| file.path).collect(),
            commits,
            operation: operation(tree.git_dir()),
            ignored: records(&ignored)?.map(bytes_to_path).collect(),
        })
    }

    /// The changed files that no status has, nor git when it removes the folder,
    /// since somebody told it not to look at them. One that is not there, as in a
    /// sparse checkout, is not among them.
    fn overlooked(&self) -> Result<Vec<PathBuf>> {
        let out = self.read_at_most(MAX_LIST).args(["ls-files", "-v", "-z"]).run()?;
        // A letter, a space, the path. A small one is assumed to be unchanged.
        let is_marked = |entry: &&[u8]| entry.first().is_some_and(|&mark| mark == b'S' || mark.is_ascii_lowercase());
        let is_there = |path: &&[u8]| !matches!(look(&self.root().join(bytes_to_path(path))), Ok(There::Nothing));
        let marked: Vec<&[u8]> = records(&out)?.filter(is_marked).filter_map(|entry| entry.get(2..)).filter(is_there).collect();
        if marked.is_empty() {
            return Ok(Vec::new());
        }
        // Git looks at them in an index in which they have no mark.
        let scratch = Scratch::new(self)?;
        scratch.copy_index(self)?;
        let names = marked.iter().flat_map(|path| path.iter().copied().chain([0])).collect::<Vec<u8>>();
        for mark in ["--no-assume-unchanged", "--no-skip-worktree"] {
            self.quiet().env("GIT_INDEX_FILE", scratch.index()).args(["update-index", mark, "-z", "--stdin"]).stdin(names.clone()).run()?;
        }
        self.unstaged_in(&scratch)
    }

    /// The commits of a worktree that are in no branch but its own.
    fn only_in(&self, tree: &Worktree) -> Result<Vec<Commit>> {
        let Some(head) = &tree.head else { return Ok(Vec::new()) };
        // It applies to the next `--branches` only. A name of a branch has none
        // of the characters of a pattern.
        let own = tree.branch.as_ref().map(|name| format!("--exclude={name}"));
        let out = self.log_format().arg(format!("--max-count={MAX_COMMITS}")).args([head, "--not"]).args(own).args(["--branches", "--remotes", "--"]).run()?;
        parse_log(&out)
    }
}
