//! The repository handle: where the working tree and its git directory are.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{Error, Result};
use crate::run::{Git, bytes_to_path, line};

/// How long fetch, pull and push may run before they are killed.
const NETWORK_TIMEOUT: Duration = Duration::from_secs(180);

/// How long one read of the repository may take. As long as that: a filter
/// that matches nothing walks the whole history, which is minutes for the
/// largest repositories on a slow disk.
const READ_TIMEOUT: Duration = Duration::from_secs(180);

/// A Git working tree. Cheap to clone; every method runs `git` in
/// [`root`](Repo::root) and blocks until it finishes.
#[derive(Clone, Debug, PartialEq)]
pub struct Repo {
    root: PathBuf,
    git_dir: PathBuf,
    network_timeout: Duration,
    pub(crate) read_timeout: Duration,
}

impl Repo {
    /// The repository that contains `dir` (any folder inside the working
    /// tree). [`Error::NotARepository`] when there is none, and also for a
    /// bare repository, which has no working tree to show.
    pub fn open(dir: impl AsRef<Path>) -> Result<Repo> {
        let dir = dir.as_ref();
        // Two calls rather than one: the paths are printed one per line and a
        // folder name may itself contain a newline.
        let top = Git::new(dir, true).args(["rev-parse", "--show-toplevel"]).run().map_err(|e| match e {
            // A bare repository, or a folder inside a `.git`.
            Error::Other(m) if m.contains("must be run in a work tree") => Error::NotARepository,
            e => e,
        })?;
        let root = bytes_to_path(line(&top));
        if root.as_os_str().is_empty() {
            return Err(Error::NotARepository);
        }
        let git_dir = Git::new(&root, true).args(["rev-parse", "--absolute-git-dir"]).run()?;
        Ok(Repo { git_dir: bytes_to_path(line(&git_dir)), root, network_timeout: NETWORK_TIMEOUT, read_timeout: READ_TIMEOUT })
    }

    /// Creates a repository in `dir` (`git init`) and opens it. The initial
    /// branch name comes from the user's `init.defaultBranch`.
    pub fn init(dir: impl AsRef<Path>) -> Result<Repo> {
        let dir = dir.as_ref();
        Git::new(dir, false).args(["init", "--quiet"]).run()?;
        Repo::open(dir)
    }

    /// The top folder of the working tree.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// This working tree's git directory (`.git`, or the per-worktree folder
    /// under the main repository's `.git/worktrees` for a linked worktree).
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    /// The name shown for the repository: the working tree's folder name.
    pub fn name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.root.to_string_lossy().into_owned())
    }

    /// Sets how long fetch, pull and push may run before they are killed and
    /// fail with [`Error::TimedOut`]. Three minutes by default.
    pub fn set_network_timeout(&mut self, timeout: Duration) {
        self.network_timeout = timeout;
    }

    /// Sets how long git may take for a [status](Repo::status) or a page of
    /// the [log](Repo::log) before it is killed and the call fails. Three
    /// minutes by default.
    pub fn set_read_timeout(&mut self, timeout: Duration) {
        self.read_timeout = timeout;
    }

    /// A read-only git command in the working tree.
    pub(crate) fn read(&self) -> Git {
        Git::new(&self.root, true)
    }

    /// A read-only git command that is killed when it takes too long, and
    /// stopped when it prints more than `max` bytes.
    pub(crate) fn read_at_most(&self, max: usize) -> Git {
        self.read().timeout(self.read_timeout).max_stdout(max)
    }

    /// A git command that changes the repository.
    pub(crate) fn write(&self) -> Git {
        Git::new(&self.root, false)
    }

    /// A git command that changes the repository and starts no hook. One that
    /// lies in a worktree may have been written by whoever works there.
    pub(crate) fn quiet(&self) -> Git {
        let git = self.write().args(["-c", "core.hooksPath=/dev/null"]);
        // A key with a passphrase is asked for in a window, if the person has a
        // program for that, and else fails: in the terminal that NyX may have
        // been started from nobody would answer.
        if std::env::var_os("SSH_ASKPASS_REQUIRE").is_some() { git } else { git.env("SSH_ASKPASS_REQUIRE", "force") }
    }

    /// Another working tree of this repository, whose folders are known.
    pub(crate) fn with_folders(&self, root: PathBuf, git_dir: PathBuf) -> Repo {
        Repo { root, git_dir, ..self.clone() }
    }

    /// A git command that talks to a remote, with the time limit.
    pub(crate) fn network(&self) -> Git {
        Git::new(&self.root, false).timeout(self.network_timeout)
    }

    /// Validates a new branch name the way `git branch` would.
    pub(crate) fn check_branch_name(&self, name: &str) -> Result<()> {
        let invalid = || Error::InvalidName(format!("“{name}” is not a valid branch name"));
        // `--branch` also expands `@{-1}`, and git branch refuses `HEAD`.
        if name.is_empty() || name.starts_with('-') || name.contains("@{") || name == "HEAD" || name.chars().any(char::is_control) {
            return Err(invalid());
        }
        let out = self.read().args(["check-ref-format", "--branch", name]).output()?;
        if out.status.success() { Ok(()) } else { Err(invalid()) }
    }

    /// Validates a new tag name.
    pub(crate) fn check_tag_name(&self, name: &str) -> Result<()> {
        let invalid = || Error::InvalidName(format!("“{name}” is not a valid tag name"));
        if name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control) {
            return Err(invalid());
        }
        let out = self.read().args(["check-ref-format", &format!("refs/tags/{name}")]).output()?;
        if out.status.success() { Ok(()) } else { Err(invalid()) }
    }
}
