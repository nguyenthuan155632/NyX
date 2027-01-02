//! Entries written to an index by mode and id, without a look at the folder.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use crate::error::Result;
use crate::repo::Repo;
use crate::scratch::Scratch;
use crate::tree::{Change, Entry};

/// How often, and how long apart, the index is tried while another git has it.
const TRIES: u32 = 20;
const APART: Duration = Duration::from_millis(100);

impl Repo {
    /// Sets entries of the index, or of that of `scratch`. `None` removes one.
    /// `len` is how long an id is.
    pub(crate) fn put<'a>(&self, scratch: Option<&Scratch>, entries: impl Iterator<Item = (&'a Path, Option<Entry>)>, len: usize) -> Result<()> {
        // Removed ones first: a folder may take the place of a file.
        let mut lines: [Vec<u8>; 2] = Default::default();
        for (path, entry) in entries {
            let to = &mut lines[usize::from(entry.is_some())];
            let (mode, id) = entry.unwrap_or_else(|| ("0".into(), "0".repeat(len)));
            to.extend_from_slice(format!("{mode} {id}\t").as_bytes());
            to.extend_from_slice(path.as_os_str().as_bytes());
            to.push(0);
        }
        let lines = lines.concat();
        if lines.is_empty() {
            return Ok(());
        }
        let mut git = self.quiet();
        if let Some(scratch) = scratch {
            git = git.env("GIT_INDEX_FILE", scratch.index());
        }
        git.args(["update-index", "-z", "--index-info"]).stdin(lines).run().map(drop)
    }

    /// Brings the index from `parent` to its child `sha`, for the files of that
    /// commit, where it has them as in `parent`. The others are the answer:
    /// those that have something else staged.
    pub(super) fn follow(&self, parent: &str, sha: &str) -> Result<Vec<PathBuf>> {
        let commit = self.tree_changes(parent, sha)?;
        let mut tries = 0;
        loop {
            let (free, taken) = sort(&commit, &self.index_changes(Some(parent))?);
            match self.put(None, free.into_iter().map(|change| (change.path.as_path(), change.new.clone())), sha.len()) {
                Ok(()) => {
                    // So that not every file of them is read by the next status.
                    // It fails when one of them has changes, which is no matter.
                    let _ = self.quiet().args(["update-index", "-q", "--refresh"]).output();
                    return Ok(taken);
                }
                Err(_) if self.index_lock().is_some() && tries < TRIES => {
                    tries += 1;
                    sleep(APART);
                }
                Err(why) => return Err(why),
            }
        }
    }
}

/// The files of a commit whose entries in the index may be brought up to date,
/// and those that have something else staged. `staged` is how the index differs
/// from the parent of the commit.
fn sort<'a>(commit: &'a [Change], staged: &[Change]) -> (Vec<&'a Change>, Vec<PathBuf>) {
    let staged: BTreeMap<&Path, &Change> = staged.iter().map(|change| (change.path.as_path(), change)).collect();
    let as_it_was = |change: &Change| staged.get(change.path.as_path()).is_none_or(|is| !is.unmerged && is.new == change.new);
    // Not all of the commit: of one that it removes another content may be staged.
    let follow: BTreeSet<&Path> = commit.iter().filter(|change| as_it_was(change)).map(|change| change.path.as_path()).collect();
    let is_free = |change: &Change| {
        // A file where the index has others in a folder of that name, or the
        // other way round: git would take those out.
        let room = || staged.iter().all(|(path, is)| (is.new.is_none() && !is.unmerged) || follow.contains(path) || !(path.starts_with(&change.path) || change.path.starts_with(path)));
        as_it_was(change) && (change.new.is_none() || room())
    };
    let (free, taken): (Vec<_>, Vec<_>) = commit.iter().partition(|change| is_free(change));
    (free, taken.into_iter().map(|change| change.path.clone()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(path: &str, old: Option<&str>, new: Option<&str>) -> Change {
        let entry = |id: &str| ("100644".to_string(), id.to_string());
        Change { path: path.into(), old: old.map(entry), new: new.map(entry), unmerged: false }
    }

    #[test]
    fn only_what_has_nothing_else_staged_follows() {
        let commit = [
            change("as before", Some("1"), Some("2")),
            change("as approved", Some("1"), Some("2")),
            change("other", Some("1"), Some("2")),
            change("gone", Some("1"), None),
            change("gone, staged", Some("1"), None),
            change("folder", None, Some("2")),
            change("conflict", Some("1"), Some("2")),
            change("place", None, Some("2")),
            change("place/theirs", Some("1"), None),
            change("place/removed", Some("1"), None),
        ];
        let staged = [
            change("as approved", Some("1"), Some("2")),
            change("other", Some("1"), Some("3")),
            change("gone, staged", Some("1"), Some("3")),
            change("folder/mine", None, Some("4")),
            change("elsewhere", None, Some("4")),
            change("place/theirs", Some("1"), Some("3")),
            Change { unmerged: true, ..change("conflict", Some("1"), None) },
        ];
        let (free, taken) = sort(&commit, &staged);
        assert_eq!(free.iter().map(|change| change.path.to_str().unwrap()).collect::<Vec<_>>(), ["as before", "as approved", "gone", "place/removed"]);
        assert_eq!(taken, ["other", "gone, staged", "folder", "conflict", "place", "place/theirs"].map(PathBuf::from));
    }
}
