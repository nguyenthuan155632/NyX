//! Who changes a working tree right now, of what NyX does by itself. Git has
//! `index.lock` for that, but a commit lets go of it while its hooks run, and
//! some of those put files aside for as long: nothing may be discarded under
//! them.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use crate::error::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Commit,
    /// Discarding, or putting back what was discarded.
    Files,
}

static UNDER_WAY: Mutex<Vec<(PathBuf, Doing)>> = Mutex::new(Vec::new());
static ENDED: Condvar = Condvar::new();

type UnderWay = MutexGuard<'static, Vec<(PathBuf, Doing)>>;

/// It goes on for as long as this is kept.
pub(crate) struct Turn(PathBuf, Doing);

impl Drop for Turn {
    fn drop(&mut self) {
        let mut under_way = lock();
        if let Some(i) = under_way.iter().position(|(dir, doing)| *dir == self.0 && *doing == self.1) {
            under_way.swap_remove(i);
        }
        ENDED.notify_all();
    }
}

fn lock() -> UnderWay {
    UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits until nobody changes the files of the repository with this git
/// directory.
fn alone(git_dir: &Path) -> UnderWay {
    let busy = |all: &mut Vec<(PathBuf, Doing)>| all.iter().any(|(dir, doing)| dir == git_dir && *doing == Doing::Files);
    ENDED.wait_while(lock(), busy).unwrap_or_else(PoisonError::into_inner)
}

fn begin(mut under_way: UnderWay, git_dir: &Path, doing: Doing) -> Turn {
    under_way.push((git_dir.into(), doing));
    Turn(git_dir.into(), doing)
}

/// A commit begins. Git says itself when there are two.
pub(crate) fn commit(git_dir: &Path) -> Turn {
    begin(alone(git_dir), git_dir, Doing::Commit)
}

/// Files of the working tree are about to change. An error while a commit is
/// being made, which can take as long as its hooks do.
pub(crate) fn files(git_dir: &Path) -> Result<Turn> {
    let under_way = alone(git_dir);
    if under_way.iter().any(|(dir, _)| dir == git_dir) {
        return Err(Error::Other("A commit is being made in this repository: try again when it is done".into()));
    }
    Ok(begin(under_way, git_dir, Doing::Files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_discarded_while_a_commit_is_made() {
        let (one, two) = (Path::new("/turns/one/.git"), Path::new("/turns/two/.git"));
        let commit_of_one = commit(one);
        assert!(files(one).is_err_and(|e| e.to_string().starts_with("A commit is being made")));
        drop(files(two).unwrap());
        drop(commit_of_one);
        // A commit waits until the files are as they will be, and so does the
        // next one who changes them.
        let turn = files(one).unwrap();
        std::thread::scope(|scope| {
            let waits = [scope.spawn(|| drop(commit(one))), scope.spawn(|| _ = files(one))];
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert!(waits.iter().all(|wait| !wait.is_finished()));
            drop(turn);
        });
        assert!(files(one).is_ok());
    }
}
