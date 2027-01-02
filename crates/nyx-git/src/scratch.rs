//! A folder of our own in the git directory, with an index that is not the one
//! of the person.

use std::fs::{self, DirBuilder, File};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::time::Duration;

use crate::discard::no;
use crate::error::Result;
use crate::repo::Repo;

const PREFIX: &str = "nyx-scratch-";
/// A folder that is older was left behind by a NyX that was ended.
const LEFT_BEHIND: Duration = Duration::from_secs(24 * 60 * 60);

/// Goes away with all that is in it when it is dropped.
pub(crate) struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Scratch {
    /// A new one for the working tree `repo`.
    pub fn new(repo: &Repo) -> Result<Scratch> {
        for old in fs::read_dir(repo.git_dir()).into_iter().flatten().flatten() {
            let is_old = || old.metadata().ok()?.modified().ok()?.elapsed().ok().map(|age| age > LEFT_BEHIND);
            if old.file_name().to_string_lossy().starts_with(PREFIX) && is_old() == Some(true) {
                let _ = fs::remove_dir_all(old.path());
            }
        }
        let dir = repo.git_dir().join(format!("{PREFIX}{}-{:016x}", std::process::id(), RandomState::new().build_hasher().finish()));
        DirBuilder::new().mode(0o700).create(&dir).map_err(|e| no(format!("There is no place to prepare the commit: {e}")))?;
        Ok(Scratch(dir))
    }

    /// The index, for `GIT_INDEX_FILE`.
    pub fn index(&self) -> PathBuf {
        self.0.join("index")
    }

    /// Where a hook finds the message.
    pub fn message(&self) -> PathBuf {
        self.0.join("COMMIT_EDITMSG")
    }

    /// Begins with a copy of the index of `repo`, which knows the files that did
    /// not change, so that git need not read them all. One that is not there is
    /// an empty one.
    pub fn copy_index(&self, repo: &Repo) -> Result<()> {
        let index = repo.git_dir().join("index");
        let copy = || -> io::Result<()> {
            // Git reads a file again that changed in the moment in which the index
            // was written. So the copy keeps the time, which not every disk does.
            let written = fs::metadata(&index)?.modified()?;
            fs::copy(&index, self.index())?;
            File::options().write(true).open(self.index())?.set_modified(written)
        };
        match copy() {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(no(format!("The index could not be read: {e}"))),
            _ => Ok(()),
        }
    }
}
