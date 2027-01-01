//! The repositories of the open tabs, for the phones: what changed in them,
//! and a commit. All of it runs git, so none of it is for the thread of the
//! windows but [`Repos::id_of`].
//!
//! A phone names a repository by an id made of its top folder. It is looked for
//! among those that are open right then, so an id gives a phone no other one.

use std::collections::HashMap;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use nyx_git::{CommitRefusal, Committed, DiffLimits, FileChange, Group, NotCommitted, Repo, Status};
use nyx_remote::{CommitAnswer, CommitDone, FileDiff, GitDiscarded, GitRefusal, GitStatus};

use super::asking::{self, Taker};
use super::changes;
use crate::discards;

const CLOSED: &str = "this repository is not open in a tab any more";
/// As much of a diff as is sent, and a little for what a line has around it.
const LIMITS: DiffLimits = DiffLimits { max_lines: nyx_remote::limits::MAX_DIFF_LINES + 1, max_bytes: 2 << 20 };

/// The repositories that were opened, by their top folder as a tab spells it.
#[derive(Default)]
pub struct Repos(Mutex<HashMap<PathBuf, (String, Repo)>>);

/// What a phone calls the repository at `root`.
pub fn id(root: &Path) -> String {
    hashed(root.as_os_str().as_bytes())
}

/// A short word for `bytes`. FNV-1a: the same in every NyX.
pub(super) fn hashed(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

impl Repos {
    fn known(&self) -> MutexGuard<'_, HashMap<PathBuf, (String, Repo)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The id of the repository that `dir` is in, if a phone was told of it.
    /// Runs no git.
    pub fn id_of(&self, dir: &Path) -> Option<String> {
        let root = crate::gitpanel::root_of(dir)?;
        self.known().get(&root).map(|(id, _)| id.clone())
    }

    /// Those that `dirs` are in, each once, in their order.
    fn open(&self, dirs: &[PathBuf]) -> Vec<(String, Repo)> {
        let mut open: Vec<(String, Repo)> = Vec::new();
        for root in dirs.iter().filter_map(|dir| crate::gitpanel::root_of(dir)) {
            let known = self.known().get(&root).cloned();
            let Some((id, repo)) = known.or_else(|| {
                // Git runs with nothing locked.
                let repo = Repo::open(&root).ok()?;
                let new = (id(repo.root()), repo);
                self.known().insert(root, new.clone());
                Some(new)
            }) else {
                continue;
            };
            if open.iter().all(|(other, _)| *other != id) {
                open.push((id, repo));
            }
        }
        open
    }

    pub fn ids(&self, dirs: &[PathBuf]) -> Vec<String> {
        self.open(dirs).into_iter().map(|(id, _)| id).collect()
    }

    /// The one called `id` among those of `dirs`.
    pub fn find(&self, dirs: &[PathBuf], id: &str) -> Result<Repo, String> {
        self.open(dirs).into_iter().find(|(known, _)| known == id).map(|(_, repo)| repo).ok_or_else(|| CLOSED.into())
    }

    /// The agents of `takers` that are in the repository called `id`.
    pub fn takers<'a>(&self, id: &str, takers: &'a [Taker]) -> Vec<&'a Taker> {
        takers.iter().filter(|taker| taker.folder.as_deref().and_then(|dir| self.id_of(dir)).is_some_and(|of| of == id)).collect()
    }

    /// What a phone lists. Of `takers` a repository names the one that would be
    /// asked for something there.
    pub fn list(&self, dirs: &[PathBuf], takers: &[Taker]) -> Vec<nyx_remote::Repo> {
        let told = |(id, repo): (String, Repo)| nyx_remote::Repo {
            agent: asking::choose(self.takers(&id, takers)).ok().map(|taker| taker.name.clone()),
            id,
            name: repo.name(),
            folder: crate::app::tilde(repo.root()),
            branch: repo.head_branch().ok().flatten(),
        };
        self.open(dirs).into_iter().map(told).collect()
    }
}

/// The groups of `status`, in the order in which a phone gets them.
fn groups(status: &Status) -> [(Group, &[FileChange]); 3] {
    [(Group::Staged, &status.staged), (Group::Unstaged, &status.unstaged), (Group::Untracked, &status.untracked)]
}

pub fn status(repo: &Repo) -> Result<GitStatus, String> {
    let status = repo.status().map_err(|why| why.to_string())?;
    let mut lines = changes::Lines::default();
    let files = groups(&status).into_iter().flat_map(|(group, files)| files.iter().map(move |file| (group, file)));
    let told = |(group, file): (Group, &FileChange)| {
        let added = if group == Group::Untracked { lines.of(&repo.root().join(&file.path)) } else { None };
        changes::file(file, group, added)
    };
    // More than that are not sent.
    Ok(GitStatus { files: files.take(nyx_remote::limits::MAX_FILES).map(told).collect() })
}

/// The file at `path`, as it is staged or as it is not.
pub fn diff(repo: &Repo, path: &str, staged: bool) -> Result<FileDiff, String> {
    let status = repo.status().map_err(|why| why.to_string())?;
    let mut files = groups(&status).into_iter().filter(|(group, _)| (*group == Group::Staged) == staged).flat_map(|(group, files)| files.iter().map(move |file| (group, file)));
    let (group, file) = files.find(|(_, file)| file.path == Path::new(path)).ok_or_else(|| format!("{path} has no {} changes any more", if staged { "staged" } else { "unstaged" }))?;
    let diff = repo.file_diff(file, group, LIMITS).map_err(|why| why.to_string())?;
    Ok(changes::diff(path, diff))
}

/// Stages the files at `paths`, or takes them back: nothing of it when one of
/// them has no such change any more.
pub fn stage(repo: &Repo, paths: &[String], staged: bool) -> Result<(), String> {
    let status = repo.status().map_err(|why| why.to_string())?;
    let (from, how) = if staged { ([&status.unstaged[..], &status.untracked[..]], "to stage") } else { ([&status.staged[..], &[]], "staged") };
    let mut whole = Vec::new();
    for path in paths {
        let file = from.iter().flat_map(|files| files.iter()).find(|file| file.path == Path::new(path)).ok_or_else(|| format!("{path} has nothing {how} any more"))?;
        // A file that was renamed is two for git.
        whole.extend(file.paths());
    }
    let done = if staged { repo.stage(&whole) } else { repo.unstage(&whole) };
    done.map_err(|why| why.to_string())
}

/// Discards what is not staged of the files at `paths`: all of them or none.
pub fn discard(repo: &Repo, paths: &[String]) -> Result<GitDiscarded, String> {
    let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
    let done = discards::needed().and_then(|kept| repo.discard(&paths, &kept)).map_err(|why| why.to_string())?;
    let until = done.until.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    Ok(GitDiscarded { discarded: (done.restored + done.removed) as u32, undo: done.id, kept_until: until })
}

pub fn undo_discard(repo: &Repo, undo: &str) -> Result<(), String> {
    discards::needed().and_then(|kept| repo.undo_discard(undo, &kept)).map(drop).map_err(|why| why.to_string())
}

pub fn commit(repo: &Repo, message: &str) -> Result<CommitAnswer, String> {
    Ok(match repo.try_commit(message).map_err(|why| why.to_string())? {
        Committed::Done(sha) => {
            // It is done, whatever can be read of it.
            let files = repo.commit_files(&sha).map_or(0, |files| files.len());
            let summary = message.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default().to_string();
            CommitAnswer::Done(CommitDone { id: sha.chars().take(7).collect(), summary, files: files as u32 })
        }
        Committed::Refused(CommitRefusal { why, words }) => CommitAnswer::Refused(GitRefusal { what: what(why).into(), words }),
    })
}

fn what(why: NotCommitted) -> &'static str {
    match why {
        NotCommitted::NothingStaged => "Nothing is staged.",
        NotCommitted::NoIdentity => "Git does not know your name and email on this Mac.",
        NotCommitted::Conflicts => "Some files have conflicts that are not resolved.",
        NotCommitted::Hook => "A hook refused the commit.",
        NotCommitted::Other => "Git refused the commit.",
    }
}

#[cfg(test)]
mod tests;
