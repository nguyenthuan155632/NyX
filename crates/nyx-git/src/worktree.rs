//! Worktrees for seats: each works in a folder and on a branch of its own, and
//! what they made is joined in another one.
//!
//! The rule here: the folder, the index and the branch that the person works in
//! are never touched, but by [`Repo::land`], which refuses rather than
//! overwrite. Git is never told to `--force`, to `reset --hard` or to `clean`,
//! nothing is deleted that is nowhere else, and no hook is started, since one
//! that lies in a worktree may have been written by whoever works there.

mod again;
mod join;
mod land;
mod look;
mod moved;
mod remove;
mod replant;

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::discard::no;
use crate::discard::place::{There, look};
use crate::error::Result;
use crate::repo::Repo;
use crate::run::{Git, broke_off, bytes_to_path, line, records};

pub use join::{Clash, FoundJoin, FoundJoins, Joined, JoinedAll, MAX_JOIN};
pub use land::{How, Landed, Landing, NotLanded};
pub use look::{Content, Differences, SeenFile, Snapshot};
pub use moved::{CommitFiles, Moved};
pub use remove::{Losses, Removed};
pub use replant::Replanted;

/// The most bytes read of a list of worktrees or of names.
const MAX_LIST: usize = 32 << 20;

/// What git locks a worktree with while it makes it. One that says so and that
/// nobody makes now was broken off.
const INITIALIZING: &str = "initializing";

/// A working tree of a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    /// Its top folder.
    pub path: PathBuf,
    /// The commit it is at; `None` when its branch has none, or is gone.
    pub head: Option<String>,
    /// The branch it is on, such as `council/queue/codex`; `None` when it is
    /// on none.
    pub branch: Option<String>,
    /// The one that the repository was made with. It is never removed.
    pub main: bool,
    /// Why it is locked, perhaps in no words. Git removes no such one.
    pub locked: Option<String>,
    /// Git still knows it, but its folder is gone: why git thinks so.
    pub gone: Option<String>,
}

/// Parses `git worktree list --porcelain -z`: attributes that each end with a
/// NUL, and an empty one after each worktree. An error when it broke off.
fn parse_worktrees(bytes: &[u8]) -> Result<Vec<Worktree>> {
    let mut all: Vec<Worktree> = Vec::new();
    let mut open = false;
    for record in records(bytes)? {
        if record.is_empty() {
            open = false;
            continue;
        }
        let space = record.iter().position(|&b| b == b' ');
        let (key, value) = space.map_or((record, None), |at| (&record[..at], Some(&record[at + 1..])));
        let text = || String::from_utf8_lossy(value.unwrap_or_default()).into_owned();
        if key == b"worktree" {
            let path = bytes_to_path(value.filter(|path| !path.is_empty() && !open).ok_or_else(broke_off)?);
            all.push(Worktree { path, head: None, branch: None, main: all.is_empty(), locked: None, gone: None });
            open = true;
            continue;
        }
        let now = all.last_mut().filter(|_| open).ok_or_else(broke_off)?;
        match key {
            b"HEAD" => now.head = Some(text()).filter(|sha| sha.bytes().any(|b| b != b'0')),
            b"branch" => now.branch = Some(text()).map(|name| name.strip_prefix("refs/heads/").map(String::from).unwrap_or(name)),
            b"locked" => now.locked = Some(text()),
            b"prunable" => now.gone = Some(text()),
            _ => {}
        }
    }
    if open || all.is_empty() { Err(broke_off()) } else { Ok(all) }
}

/// `path` without links, as far as it is there.
fn real(path: &Path) -> PathBuf {
    for folder in path.ancestors() {
        if let (Ok(real), Ok(rest)) = (folder.canonicalize(), path.strip_prefix(folder)) {
            return if rest.as_os_str().is_empty() { real } else { real.join(rest) };
        }
    }
    path.into()
}

impl Repo {
    /// The git directory that all worktrees of the repository share.
    pub fn common_dir(&self) -> Result<PathBuf> {
        Ok(bytes_to_path(line(&self.read().args(["rev-parse", "--path-format=absolute", "--git-common-dir"]).run()?)))
    }

    /// All worktrees, the main one first, or an error: a list that was cut off
    /// is none.
    pub fn worktrees(&self) -> Result<Vec<Worktree>> {
        let mut all = parse_worktrees(&self.read_at_most(MAX_LIST).args(["worktree", "list", "--porcelain", "-z"]).run()?)?;
        // Of a submodule, and where the git directory is elsewhere, git names
        // that directory and not the folder of the main one.
        if let Some(main) = all.first_mut().filter(|main| fs::symlink_metadata(main.path.join(".git")).is_err()) {
            let common = self.common_dir()?;
            let here = if real(self.git_dir()) == real(&common) { Some(self.clone()) } else { Repo::open(&common).ok() };
            if let Some(here) = here.filter(|here| real(here.git_dir()) == real(&common)) {
                main.path = here.root().into();
            }
        }
        Ok(all)
    }

    /// A `git worktree` that changes something. It takes the path of a folder as
    /// it is written: git would else write its accents in another way, and the
    /// folder is not found by that once it is gone.
    fn trees(&self) -> Git {
        self.quiet().args(["-c", "core.precomposeUnicode=false", "-c", "submodule.recurse=false", "worktree"])
    }

    /// Makes the branch with the full name `name` at commit `at`, only if there is
    /// none still.
    fn make_branch(&self, name: &str, at: &str) -> Result<()> {
        // Zeros: nothing was there.
        self.quiet().args(["update-ref", "-m", "branch: Created", name, at, &"0".repeat(at.len())]).run().map(drop)
    }

    /// The worktree with this folder, if there is one.
    fn find_worktree(&self, at: &Path) -> Result<Option<Worktree>> {
        let at = real(at);
        Ok(self.worktrees()?.into_iter().find(|tree| real(&tree.path) == at))
    }

    /// Makes a worktree in the folder `at`, on the new branch `branch` at commit
    /// `from`. The folder is outside of every worktree and has nothing in it
    /// yet. When it fails there is neither the folder nor the branch.
    pub fn add_worktree(&self, at: &Path, branch: &str, from: &str) -> Result<Worktree> {
        self.check_branch_name(branch)?;
        let from = self.resolve(from)?;
        let name = format!("refs/heads/{branch}");
        if self.tip(&name)?.is_some() {
            return Err(no(format!("There is a branch {branch} already")));
        }
        self.check_place(at)?;
        // Not by `worktree add -b`: of a branch that is there after that failed
        // nobody could tell who made it.
        self.make_branch(&name, &from)?;
        if let Err(why) = self.trees().args(["add", "--quiet", "--"]).arg(at).arg(branch).run() {
            if !self.worktrees()?.iter().any(|tree| tree.branch.as_deref() == Some(branch)) {
                // Only from where it was made.
                self.quiet().args(["update-ref", "-d", &name, &from]).output()?;
            }
            return Err(why);
        }
        self.find_worktree(at)?.ok_or_else(|| no(format!("Git made no worktree in {}", at.display())))
    }

    /// An error unless a worktree can be made in the folder `at`.
    fn check_place(&self, at: &Path) -> Result<()> {
        let shown = at.display();
        if !at.is_absolute() {
            return Err(no(format!("{shown} is not the whole path of a folder")));
        }
        let unread = |e: std::io::Error| no(format!("{shown} could not be read: {e}"));
        let free = match look(at).map_err(unread)? {
            There::Nothing => true,
            There::Folder => fs::read_dir(at).map_err(unread)?.next().is_none(),
            _ => false,
        };
        if !free {
            return Err(no(format!("There is something in {shown} already")));
        }
        let at = real(at);
        let taken = self.worktrees()?.into_iter().map(|tree| tree.path).chain([self.common_dir()?]).find(|folder| at.starts_with(real(folder)));
        match taken {
            Some(folder) if real(&folder) == at => Err(no(format!("Git has a worktree in {shown}, whose folder is gone: make that one again"))),
            Some(folder) => Err(no(format!("{shown} is inside of {}: a worktree has a place of its own", folder.display()))),
            None => Ok(()),
        }
    }

    /// The linked worktree in the folder `at`. Its `.git` is a file that whoever
    /// works there could change, and the configuration it leads to names
    /// programs that git runs: unless it leads to this repository it is not
    /// opened.
    pub fn open_worktree(&self, at: &Path) -> Result<Repo> {
        let shown = at.display();
        let admin = self.admin_dir(at)?.ok_or_else(|| no(format!("{shown} is not a worktree of this repository")))?;
        let root = at.canonicalize().map_err(|e| no(format!("The folder {shown} is gone: {e}")))?;
        let says = match look(&root.join(".git")) {
            Ok(There::File(_)) => fs::read(root.join(".git")).ok(),
            _ => None,
        };
        let leads = says.as_deref().and_then(|says| says.strip_prefix(b"gitdir: ")).and_then(|to| root.join(bytes_to_path(line(to))).canonicalize().ok());
        if leads.as_ref() != Some(&admin) {
            return Err(no(format!("The .git of {shown} does not lead to this repository any more")));
        }
        Ok(self.with_folders(root, admin))
    }

    /// The folder in which git keeps the state of the linked worktree `at`.
    fn admin_dir(&self, at: &Path) -> Result<Option<PathBuf>> {
        let at = real(at);
        let Ok(all) = fs::read_dir(self.common_dir()?.join("worktrees")) else { return Ok(None) };
        let leads = |dir: &Path| {
            // The path of its `.git`, which may be relative to this folder.
            let to = dir.join(bytes_to_path(line(&fs::read(dir.join("gitdir")).ok()?)));
            (to.file_name() == Some(OsStr::from_bytes(b".git")) && real(to.parent()?) == at).then_some(())
        };
        Ok(all.flatten().map(|entry| entry.path()).find(|dir| leads(dir).is_some()).and_then(|dir| dir.canonicalize().ok()))
    }

    /// An error unless this is a linked worktree: never the folder that the
    /// repository was made in.
    fn check_linked(&self) -> Result<()> {
        if real(self.git_dir()) == real(&self.common_dir()?) {
            return Err(no(format!("{} is the folder of the repository itself: this is done in a worktree only", self.root().display())));
        }
        Ok(())
    }

    /// An error while a file in this working tree differs from its commit.
    fn check_clean(&self) -> Result<()> {
        let now = self.porcelain()?;
        match now.staged.iter().chain(&now.unstaged).chain(&now.untracked).next() {
            Some(file) => Err(no(format!("{} has changes that are not committed, such as {}", self.root().display(), file.display_path()))),
            None => Ok(()),
        }
    }

    /// Since when git's lock lies on the index of this working tree: a git is at
    /// work, or one was killed. It is only told, and never deleted.
    pub fn index_lock(&self) -> Option<SystemTime> {
        fs::symlink_metadata(self.git_dir().join("index.lock")).ok()?.modified().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_worktrees_is_whole_or_an_error() {
        let out = b"worktree /a b\0HEAD 11\0branch refs/heads/main\0\0worktree /n\nl\0HEAD 22\0detached\0locked\0\0worktree /c\0HEAD 00\0branch refs/heads/council/x\0locked on a disk\0prunable gone away\0\0";
        let all = parse_worktrees(out).unwrap();
        assert_eq!(all.iter().map(|tree| tree.main).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!((all[0].branch.as_deref(), all[0].head.as_deref()), (Some("main"), Some("11")));
        assert_eq!((all[1].path.as_path(), all[1].branch.as_deref(), all[1].locked.as_deref()), (Path::new("/n\nl"), None, Some("")));
        assert_eq!((all[2].head.as_deref(), all[2].locked.as_deref(), all[2].gone.as_deref()), (None, Some("on a disk"), Some("gone away")));
        for cut in [&out[..out.len() - 1], &out[..20], b"", b"HEAD 11\0\0", b"worktree\0\0", b"worktree /a\0worktree /b\0\0"] {
            assert!(parse_worktrees(cut).is_err(), "{}", String::from_utf8_lossy(cut));
        }
    }
}
