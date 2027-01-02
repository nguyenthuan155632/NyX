//! A commit for a seat whose sandbox does not let it commit.
//!
//! The rule here: the commit has the contents that the person approved and
//! nothing else, on the commit they approved it for. It is put together in an
//! index of its own. What else is changed or staged stays as it is, in the same
//! file too, and no file of the folder is written by it. `git add`, `commit -a`,
//! `stash`, `reset` and `checkout` are never used.
//!
//! The branch moves in one step, so a commit was made or it was not, whenever
//! NyX is ended. [`Repo::find_commit_for`] tells which, and
//! [`Repo::finish_commit_for`] does what comes after.

mod contents;
mod index;
mod trust;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::commit::words;
use crate::discard::no;
use crate::discard::place::is_inside;
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{Output, broke_off, bytes_to_path, check_rev, records, text};
use crate::scratch::Scratch;
use crate::status::{Operation, operation};
use crate::tree::Entry;
use crate::turns;

pub use contents::LineChange;
pub use trust::Untrusted;

/// The most bytes read of the names of a tree.
const MAX_NAMES: usize = 128 << 20;

/// What kind of file a blob is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    File,
    /// It can be run.
    Executable,
    /// A link; the blob is where it leads.
    Link,
    /// A submodule; in place of a blob it is the commit that it is at.
    Submodule,
}

impl Mode {
    fn of(mode: &str) -> Option<Mode> {
        Some(match mode {
            "100644" => Mode::File,
            "100755" => Mode::Executable,
            "120000" => Mode::Link,
            "160000" => Mode::Submodule,
            _ => return None,
        })
    }

    fn git(self) -> &'static str {
        match self {
            Mode::File => "100644",
            Mode::Executable => "100755",
            Mode::Link => "120000",
            Mode::Submodule => "160000",
        }
    }
}

/// The content of a file as git keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Blob {
    pub mode: Mode,
    /// Its whole id.
    pub id: String,
}

impl Blob {
    fn entry(&self) -> Entry {
        (self.mode.git().into(), self.id.clone())
    }
}

/// A commit for a seat, as it was approved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFor {
    /// The branch of the seat, such as `council/queue/codex`.
    pub branch: String,
    /// The commit that its work began at, which the person knows: hooks and
    /// filters that the folder has are run only if they are as in this one.
    pub base: String,
    /// The commit that the branch was at when it was approved.
    pub parent: String,
    /// The approved contents, from [`Repo::keep_contents`]. `None`: the file is
    /// removed. A rename is both.
    pub files: BTreeMap<PathBuf, Option<Blob>>,
    pub message: String,
}

impl CommitFor {
    /// An error unless it names files of the repository, and contents by whole
    /// ids.
    fn check(&self) -> Result<()> {
        let CommitFor { parent, files, .. } = self;
        if let Some(path) = files.keys().find(|path| !is_inside(path)) {
            return Err(no(format!("{} is not a file of this repository", path.display())));
        }
        let is_id = |id: &str| id.len() == parent.len() && id.bytes().all(|b| b.is_ascii_hexdigit());
        if !matches!(parent.len(), 40 | 64) || !is_id(parent) || !files.values().flatten().all(|blob| is_id(&blob.id)) {
            return Err(Error::InvalidName("A commit for a seat is told with whole ids".into()));
        }
        Ok(())
    }
}

/// What came of a commit for a seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommittedFor {
    Done {
        sha: String,
        /// The message it has. Hooks may have changed the approved one, as one
        /// does that adds the number of a ticket.
        message: String,
        /// The files of the commit of which something else is staged, which
        /// stays so. An error when the index could not be written: the commit is
        /// made, and [`Repo::finish_commit_for`] is to be tried again.
        still_staged: Result<Vec<PathBuf>>,
    },
    /// Nothing was committed, and the branch is where it was.
    Refused(NotCommittedFor),
}

/// Why there is no commit for a seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotCommittedFor {
    /// The branch is not at the approved commit any more but at this one, or it
    /// is gone or not checked out here (`None`).
    ParentMoved(Option<String>),
    /// The approved contents are those of the parent.
    NothingChanged,
    /// A merge or the like is under way in this worktree.
    UnderWay(Operation),
    /// What would run outside of the sandbox is not what the person knows.
    Untrusted(Untrusted),
    /// A hook ended with an error: what it printed.
    Hook(String),
    /// A hook changed the contents. These are the files as it would have them,
    /// which the person may approve instead.
    HookChanged(BTreeMap<PathBuf, Option<Blob>>),
    /// Git does not know whose commit it is.
    NoIdentity(String),
    /// The commit could not be signed: what was printed.
    NotSigned(String),
    /// Git refused for another reason.
    Git(String),
}

/// What there is of a commit for a seat that was begun and of which nobody knows
/// the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundCommit {
    /// The branch is at the approved parent: it never was made.
    NeverMade,
    /// It was made, and is this one.
    Made(String),
    /// The branch went elsewhere (`None`: it is gone), without such a commit.
    Elsewhere(Option<String>),
}

impl Repo {
    /// The id of the tree that the approved commit has, to be written down with
    /// its parent before the commit is begun. It runs no hook and moves nothing.
    pub fn tree_for(&self, approved: &CommitFor) -> Result<String> {
        self.approved_tree(approved, &Scratch::new(self)?)
    }

    /// Commits what was approved, and only that, in the worktree of the seat.
    /// The hooks `pre-commit`, `prepare-commit-msg` and `commit-msg` run, and
    /// see only these files as staged. They may change the message, and refuse
    /// the commit, but not change a file. Identity and signing are as configured;
    /// what cannot be signed is not committed.
    pub fn commit_for(&self, approved: &CommitFor) -> Result<CommittedFor> {
        let CommitFor { branch, parent, .. } = approved;
        let refused = |why| Ok(CommittedFor::Refused(why));
        approved.check()?;
        let _turn = turns::commit(self.git_dir());
        let message = self.tidy(&approved.message)?;
        if message.is_empty() {
            return Err(no("The commit message is empty"));
        }
        if let Some(what) = operation(self.git_dir()) {
            return refused(NotCommittedFor::UnderWay(what));
        }
        let name = format!("refs/heads/{branch}");
        let moved = || -> Result<Option<Option<String>>> {
            let here = self.head_branch()?.as_deref() == Some(branch);
            let now = if here { self.tip(&name)? } else { None };
            Ok((now.as_ref() != Some(parent)).then_some(now))
        };
        if let Some(now) = moved()? {
            return refused(NotCommittedFor::ParentMoved(now));
        }
        if let Some(why) = self.untrusted(&approved.base, approved.files.keys())? {
            return refused(NotCommittedFor::Untrusted(why));
        }
        self.is_idle()?;
        let scratch = Scratch::new(self)?;
        let tree = self.approved_tree(approved, &scratch)?;
        if tree == self.tree_of(parent)? {
            return refused(NotCommittedFor::NothingChanged);
        }

        let out = self.run_hook("pre-commit", &scratch, &[])?;
        if !out.status.success() {
            return refused(NotCommittedFor::Hook(words(&out)));
        }
        let after = self.write_tree(&scratch)?;
        if after != tree {
            return refused(NotCommittedFor::HookChanged(self.blobs_between(parent, &after)?));
        }
        let file = scratch.message();
        fs::write(&file, &message).map_err(|e| no(format!("The commit message could not be written: {e}")))?;
        let file = file.as_os_str();
        for (hook, args) in [("prepare-commit-msg", &[file, "message".as_ref()][..]), ("commit-msg", &[file])] {
            let out = self.run_hook(hook, &scratch, args)?;
            if !out.status.success() {
                return refused(NotCommittedFor::Hook(words(&out)));
            }
        }
        let said = fs::read(file).map_err(|e| no(format!("The commit message could not be read: {e}")))?;
        let message = self.tidy(&String::from_utf8_lossy(&said))?;
        if message.is_empty() {
            return refused(NotCommittedFor::Hook("A hook left nothing of the commit message".into()));
        }

        let out = self.commit_tree(&tree, &[parent], &message)?;
        if !out.status.success() {
            return refused(why(&out));
        }
        let sha = text(&out.stdout);
        // With the old commit named, git moves the branch only from there.
        if let Some(now) = moved()? {
            return refused(NotCommittedFor::ParentMoved(now));
        }
        let subject = message.lines().next().unwrap_or_default();
        let out = self.write().args(["update-ref", "-m", &format!("commit: {subject}"), &name, &sha, parent]).output()?;
        match self.tip(&name)? {
            Some(now) if now == sha => {}
            now if now.as_ref() != Some(parent) => return refused(NotCommittedFor::ParentMoved(now)),
            _ => return refused(NotCommittedFor::Git(words(&out))),
        }
        Ok(CommittedFor::Done { still_staged: self.follow(parent, &sha), message, sha })
    }

    /// What there is of a commit for a seat on `branch`, by looking: with the
    /// approved parent and the tree that [`tree_for`](Repo::tree_for) told.
    pub fn find_commit_for(&self, branch: &str, parent: &str, tree: &str) -> Result<FoundCommit> {
        check_rev(parent)?;
        let Some(tip) = self.tip(&format!("refs/heads/{branch}"))? else { return Ok(FoundCommit::Elsewhere(None)) };
        if tip == parent {
            return Ok(FoundCommit::NeverMade);
        }
        if !self.contains(&tip, parent)? {
            return Ok(FoundCommit::Elsewhere(Some(tip)));
        }
        let out = self.read().args(["log", "--no-show-signature", "--no-color", "--format=tformat:%H %T %P", &tip, &format!("^{parent}"), "--"]).run()?;
        if out.last().is_some_and(|&b| b != b'\n') {
            return Err(broke_off());
        }
        let listed = String::from_utf8_lossy(&out);
        let made = listed.lines().find_map(|line| line.strip_suffix(&format!(" {tree} {parent}")));
        Ok(made.map_or(FoundCommit::Elsewhere(Some(tip)), |sha| FoundCommit::Made(sha.into())))
    }

    /// Brings the index up to date after the commit `sha` on `parent`, for the
    /// files of this commit only and where nothing else is staged of them. The
    /// files where something is are the answer. May be done again. Nothing
    /// happens when this worktree is at another commit by now.
    pub fn finish_commit_for(&self, parent: &str, sha: &str) -> Result<Vec<PathBuf>> {
        let _turn = turns::commit(self.git_dir());
        let (parent, sha) = (self.resolve(parent)?, self.resolve(sha)?);
        if self.head_commit()?.as_ref() != Some(&sha) {
            return Ok(Vec::new());
        }
        self.follow(&parent, &sha)
    }

    /// The approved contents in the index of `scratch`, as a tree.
    fn approved_tree(&self, approved: &CommitFor, scratch: &Scratch) -> Result<String> {
        let CommitFor { parent, files, .. } = approved;
        approved.check()?;
        scratch.copy_index(self)?;
        // Keeps what the index knows of files that are as in the parent, and
        // takes all else out of it. It writes no file of the folder.
        self.quiet().env("GIT_INDEX_FILE", scratch.index()).args(["read-tree", "--reset", parent]).run()?;
        let entries = files.iter().map(|(path, blob)| (path.as_path(), blob.as_ref().map(Blob::entry)));
        self.put(Some(scratch), entries, parent.len())?;
        let tree = self.write_tree(scratch)?;
        // A file that took the place of a folder would remove what is in it.
        let changes = self.tree_changes(parent, &tree)?;
        if let Some(other) = changes.iter().find(|change| !files.contains_key(&change.path)) {
            return Err(no(format!("The commit would change {} too, which was not approved", other.path.display())));
        }
        self.check_case(&tree, changes.iter().filter(|change| change.old.is_none()).map(|change| change.path.as_path()))?;
        Ok(tree)
    }

    /// An error when a new file of `tree` and another one have names that this
    /// disk does not tell apart, as after a rename from `a` to `A` of which only
    /// `A` was approved.
    fn check_case<'a>(&self, tree: &str, new: impl Iterator<Item = &'a Path>) -> Result<()> {
        let small = |path: &Path| path.to_string_lossy().to_lowercase();
        let new: BTreeMap<String, &Path> = new.map(|path| (small(path), path)).collect();
        if new.is_empty() || self.read().args(["config", "--type=bool", "--get", "core.ignoreCase"]).output()?.line_if_any()?.as_deref() != Some("true") {
            return Ok(());
        }
        let all = self.read_at_most(MAX_NAMES).args(["ls-tree", "-r", "-z", "--name-only", "--full-tree", tree]).run()?;
        for path in records(&all)?.map(bytes_to_path) {
            if let Some(new) = new.get(&small(&path)).filter(|new| **new != path) {
                return Err(no(format!("The commit would have both {} and {}, which are one file on this disk: was the first one renamed?", path.display(), new.display())));
            }
        }
        Ok(())
    }

    fn write_tree(&self, scratch: &Scratch) -> Result<String> {
        Ok(text(&self.quiet().env("GIT_INDEX_FILE", scratch.index()).arg("write-tree").run()?))
    }

    /// Runs a hook, if there is one, as `git commit` does: in the top folder and
    /// with the index of the commit.
    fn run_hook(&self, hook: &str, scratch: &Scratch, args: &[&std::ffi::OsStr]) -> Result<Output> {
        // Ours is for our own paths; a hook may well use patterns.
        let git = self.write().env_remove("GIT_LITERAL_PATHSPECS").env("GIT_INDEX_FILE", scratch.index()).env("GIT_EDITOR", ":");
        git.args(["hook", "run", "--ignore-missing", hook, "--"]).args(args).output()
    }

    /// The files of `tree` that differ from `parent`.
    fn blobs_between(&self, parent: &str, tree: &str) -> Result<BTreeMap<PathBuf, Option<Blob>>> {
        let blob = |(mode, id): Entry| Mode::of(&mode).map(|mode| Blob { mode, id }).ok_or_else(|| no("A hook staged what is no file"));
        self.tree_changes(parent, tree)?.into_iter().map(|change| Ok((change.path, change.new.map(blob).transpose()?))).collect()
    }
}

/// Why `commit-tree` failed.
fn why(out: &Output) -> NotCommittedFor {
    let said = words(out);
    let has = |needles: &[&str]| needles.iter().any(|needle| said.contains(needle));
    if has(&["Please tell me who you are", "unable to auto-detect email address", "empty ident name", "no email was given", "no name was given"]) {
        NotCommittedFor::NoIdentity(said)
    } else if has(&["sign", "gpg", "ssh-keygen", " key"]) {
        NotCommittedFor::NotSigned(said)
    } else {
        NotCommittedFor::Git(said)
    }
}
