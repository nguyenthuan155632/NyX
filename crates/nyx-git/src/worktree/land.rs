//! Landing: the branch of the person moves to what was joined, and the folder
//! that has it checked out follows. It is the only thing here that writes in a
//! folder of the person, and then nothing that differs from the commit.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::commit::words;
use crate::discard::no;
use crate::discard::place::{There, look};
use crate::error::Result;
use crate::repo::Repo;
use crate::run::{line, text};
use crate::status::{Operation, operation};
use crate::turns;

use super::{MAX_LIST, Worktree};

/// What is landed, as it was approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landing<'a> {
    /// The whole name of the branch to move, such as `refs/heads/main`.
    pub target: &'a str,
    /// The commit it was at when the work was joined for it.
    pub tip: &'a str,
    /// What was joined, with `tip` in it.
    pub joined: &'a str,
    pub how: How<'a>,
}

/// How a branch takes what was joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How<'a> {
    /// It is at the joined commit itself. For commits put on top of it (a
    /// rebase) too, which [`Repo::replant`] makes before.
    FastForward,
    /// It gets a merge of the joined commit, with this message.
    Merge(&'a str),
}

/// What came of a landing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Landed {
    /// The commit that the branch is at now.
    Done(String),
    /// Nothing moved and, but for [`NotLanded::HalfWritten`], nothing was written.
    Refused(NotLanded),
}

/// Why nothing was landed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotLanded {
    /// The branch is not where it was when the work was joined, but at this
    /// commit, or gone: to be joined and checked again.
    Moved(Option<String>),
    /// What was joined does not have the tip of the branch in it.
    NotOnTip,
    /// The branch has all of it.
    NothingNew,
    /// These files have changes in the folder that has the branch checked out,
    /// or are there without git knowing them, and would be written.
    WouldOverwrite(Vec<PathBuf>),
    /// This is under way in a folder with the branch.
    UnderWay(Operation),
    /// Git broke off while it wrote the files, as on a full disk, with what it
    /// printed. The branch is where it was, but these files in its folder are not
    /// as in its commit any more. They were so before.
    HalfWritten { files: Vec<PathBuf>, said: String },
    /// Git refused, with what it printed.
    Git(String),
}

impl Repo {
    /// Moves the branch `target` to what was joined for it, only if it is at the
    /// very commit it was joined on. Where a folder has it checked out, its files
    /// follow, and a file with changes of the person is never written: then
    /// nothing is landed. Whether an earlier landing was done is told by
    /// [`Repo::contains`].
    pub fn land(&self, landing: Landing) -> Result<Landed> {
        let Landing { target, how, .. } = landing;
        self.check_full(target)?;
        let Some(branch) = target.strip_prefix("refs/heads/") else { return Err(no(format!("{target} is not a branch"))) };
        let refused = |why| Ok(Landed::Refused(why));
        let (tip, joined) = (self.resolve(landing.tip)?, self.resolve(landing.joined)?);
        let now = if self.is_branch(target)? { self.tip(target)? } else { None };
        if now.as_ref() != Some(&tip) {
            return refused(NotLanded::Moved(now));
        }
        if self.contains(&tip, &joined)? {
            return refused(NotLanded::NothingNew);
        }
        if !self.contains(&joined, &tip)? {
            return refused(NotLanded::NotOnTip);
        }
        if self.is_rebased(target)? {
            return refused(NotLanded::UnderWay(Operation::Rebase));
        }
        let mut holders = self.worktrees()?.into_iter().filter(|tree| tree.branch.as_deref() == Some(branch));
        let (holder, other) = (holders.next(), holders.next());
        if let (Some(one), Some(other)) = (&holder, other) {
            // Only one of them would follow.
            return Err(no(format!("The branch is checked out in two folders, {} and {}", one.path.display(), other.path.display())));
        }
        let folder = holder.map(|tree| self.opened(&tree)).transpose()?;
        let _turn = folder.as_ref().map(|folder| turns::files(folder.git_dir())).transpose()?;
        if let Some(folder) = &folder {
            folder.is_idle()?;
            if let Some(what) = operation(folder.git_dir()) {
                return refused(NotLanded::UnderWay(what));
            }
            let over = folder.in_the_way(&tip, &joined)?;
            if !over.is_empty() {
                return refused(NotLanded::WouldOverwrite(over));
            }
        }
        let new = match how {
            How::FastForward => joined,
            How::Merge(message) => {
                let message = self.tidy(message)?;
                if message.is_empty() {
                    return Err(no("The message of the merge is empty"));
                }
                // It has the tip in it, so the merge has the files it has.
                let out = self.commit_tree(&self.tree_of(&joined)?, &[&tip, &joined], &message)?;
                if !out.status.success() {
                    return refused(NotLanded::Git(words(&out)));
                }
                text(&out.stdout)
            }
        };
        let out = match &folder {
            // Git looks again at all of it before it writes the first file.
            Some(folder) => {
                let now = self.tip(target)?;
                if now.as_ref() != Some(&tip) || folder.head_branch()?.as_deref() != Some(branch) {
                    return refused(NotLanded::Moved(now));
                }
                folder.quiet().args(["merge", "--ff-only", "--no-squash", "--no-autostash", "--no-overwrite-ignore", "--no-stat", "--quiet", &new]).output()?
            }
            None => self.quiet().args(["update-ref", "-m", "council: land", target, &new, &tip]).output()?,
        };
        let now = self.tip(target)?;
        if now.as_ref() == Some(&new) {
            Ok(Landed::Done(new))
        } else if now.as_ref() != Some(&tip) {
            refused(NotLanded::Moved(now))
        } else {
            refused(match &folder {
                Some(folder) => folder.why_not(&tip, &new, words(&out))?,
                None => NotLanded::Git(words(&out)),
            })
        }
    }

    /// A worktree of the list, opened.
    fn opened(&self, tree: &Worktree) -> Result<Repo> {
        if let Some(why) = &tree.gone {
            return Err(no(format!("The branch is checked out in {}, whose folder is gone: {why}", tree.path.display())));
        }
        if tree.main { Repo::open(&tree.path) } else { self.open_worktree(&tree.path) }
    }

    /// Whether a worktree is about to put the commits of this branch elsewhere.
    /// It is not checked out while that lasts.
    fn is_rebased(&self, target: &str) -> Result<bool> {
        let common = self.common_dir()?;
        let linked = fs::read_dir(common.join("worktrees")).into_iter().flatten().flatten().map(|entry| entry.path());
        let is_it = |dir: &Path| ["rebase-merge/head-name", "rebase-apply/head-name"].iter().any(|name| fs::read(dir.join(name)).is_ok_and(|name| line(&name) == target.as_bytes()));
        Ok(linked.chain([common.clone()]).any(|dir| is_it(&dir)))
    }

    /// Whether there is a branch with exactly this full name. On a disk that does
    /// not tell `Main` from `main`, git finds the one by the other; and a name can
    /// lead to another branch. By neither would the folder follow that has it
    /// checked out.
    fn is_branch(&self, target: &str) -> Result<bool> {
        let out = self.read_at_most(MAX_LIST).args(["for-each-ref", "--format=%(refname) %(symref)", "refs/heads/"]).run()?;
        let all = String::from_utf8_lossy(&out);
        match all.lines().filter_map(|line| line.split_once(' ')).find(|(name, _)| *name == target) {
            Some((_, "")) => Ok(true),
            Some((_, leads)) => Err(no(format!("{target} is another name of {leads}: land on that one"))),
            None => Ok(false),
        }
    }

    /// Why nothing was landed, when git ended without moving the branch from `tip`.
    fn why_not(&self, tip: &str, new: &str, said: String) -> Result<NotLanded> {
        let over = self.in_the_way(tip, new).map_err(|e| no(format!("{said}. And the folder could not be looked at: {e}")))?;
        Ok(if over.is_empty() {
            NotLanded::Git(said)
        } else if said.contains("Aborting") {
            // It saw a change that came just now, before it wrote anything.
            NotLanded::WouldOverwrite(over)
        } else {
            NotLanded::HalfWritten { files: over, said }
        })
    }

    /// The files of this folder that a move from `tip` to `new` would write, and
    /// that are not as in `tip`.
    fn in_the_way(&self, tip: &str, new: &str) -> Result<Vec<PathBuf>> {
        let changes = self.tree_changes(tip, new)?;
        let written: BTreeSet<&Path> = changes.iter().map(|change| change.path.as_path()).collect();
        let now = self.porcelain()?;
        let dirty: BTreeSet<&Path> = now.staged.iter().chain(&now.unstaged).chain(&now.untracked).flat_map(|file| file.paths()).collect();
        let within = |path: &Path, all: &BTreeSet<&Path>| path.ancestors().any(|folder| all.contains(folder));
        let mut over: BTreeSet<PathBuf> = dirty.iter().filter(|path| within(path, &written)).map(PathBuf::from).collect();
        over.extend(dirty.iter().filter(|path| written.iter().any(|new| new.starts_with(path))).map(PathBuf::from));
        // Those that git ignores are in no list, and it would write over them.
        let removed: BTreeSet<&Path> = changes.iter().filter(|change| change.new.is_none()).map(|change| change.path.as_path()).collect();
        for change in changes.iter().filter(|change| change.old.is_none()) {
            over.extend(self.in_place_of(&change.path, &removed).map_err(|e| no(format!("{} could not be read: {e}", change.path.display())))?);
        }
        Ok(over.into_iter().collect())
    }

    /// What is where the new file `path` is to be, or a folder on the way to it,
    /// but for what goes with the same move. No link is followed.
    fn in_place_of(&self, path: &Path, removed: &BTreeSet<&Path>) -> io::Result<Option<PathBuf>> {
        let mut way: Vec<&Path> = path.ancestors().filter(|part| !part.as_os_str().is_empty()).collect();
        way.reverse();
        for part in way {
            let at = self.root().join(part);
            match look(&at)? {
                There::Nothing => return Ok(None),
                There::Folder => continue,
                _ if removed.contains(part) => return Ok(None),
                _ => {}
            }
            // The same file by another name: one that is renamed from `a` to `A`
            // on a disk that does not tell them apart.
            let is = fs::symlink_metadata(&at)?;
            let is_same = |old: &&Path| fs::symlink_metadata(self.root().join(old)).is_ok_and(|old| (old.dev(), old.ino()) == (is.dev(), is.ino()));
            return Ok(if removed.iter().any(is_same) { None } else { Some(part.into()) });
        }
        Ok(None)
    }
}
