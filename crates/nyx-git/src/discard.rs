//! Discarding a change that is not staged, so that it can be had back.
//!
//! What would be lost is copied first, byte for byte, into a folder that the
//! caller names. A patch would not do: it has the text as git stores it, which
//! is another one with `core.autocrlf` or a filter. Then the file goes, and git
//! writes the version of the index where nothing is any more. It is never told
//! to replace anything, so what is saved there meanwhile stays.

mod kept;
pub(crate) mod place;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{bytes_to_path, records};
use crate::status::{FileChange, FileStatus, Group};
use crate::turns;
use kept::{Item, Kept, List};
use place::{There, Was, look};

/// How long what was discarded is kept, unless newer needs its room.
pub const KEPT_FOR: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// Most bytes that are kept, of all repositories together. The oldest go first.
pub const MAX_KEPT: u64 = 200 << 20;
/// Most bytes of the files of one discard.
pub const MAX_DISCARD: u64 = 50 << 20;

/// What discarding a change does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Discard {
    /// The file goes back to what is staged of it, or was committed.
    Restore,
    /// The file is new, and goes.
    Remove,
}

/// What was discarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Discarded {
    /// What [`Repo::undo_discard`] takes.
    pub id: String,
    /// How many files went back to what is staged.
    pub restored: usize,
    /// How many new files were removed.
    pub removed: usize,
    /// Until when it can be undone.
    pub until: SystemTime,
}

/// The exact bytes of a path: as text where they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Name {
    Text(String),
    Bytes(Vec<u8>),
}

impl Name {
    pub(crate) fn of(path: &Path) -> Name {
        path.to_str().map_or_else(|| Name::Bytes(path.as_os_str().as_bytes().into()), |text| Name::Text(text.into()))
    }

    pub(crate) fn path(&self) -> PathBuf {
        match self {
            Name::Text(text) => text.into(),
            Name::Bytes(bytes) => OsString::from_vec(bytes.clone()).into(),
        }
    }
}

pub(crate) fn no(why: impl Into<String>) -> Error {
    Error::Other(why.into())
}

/// 64-bit FNV-1a: the same for the same bytes in every build. Goes on from
/// `hash`.
fn fnv(bytes: &[u8], hash: Option<u64>) -> u64 {
    bytes.iter().fold(hash.unwrap_or(0xcbf2_9ce4_8422_2325), |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// The folder under `kept` that has what the discard `id` of the repository at
/// `root` took away.
pub fn kept_copy(kept: &Path, root: &Path, id: &str) -> PathBuf {
    kept::folder(kept, root, id)
}

/// Removes from `kept` what is kept for too long.
pub fn prune_kept(kept: &Path) {
    kept::prune(kept, SystemTime::now(), 0);
}

impl FileChange {
    /// What discarding this change of `group` does, or a sentence why NyX does
    /// not discard it.
    pub fn discard(&self, group: Group) -> Result<Discard> {
        let path = self.display_path();
        Err(no(match (group, self.status) {
            _ if self.conflicted => format!("{path} has conflicts: resolve them first"),
            _ if self.submodule => format!("{path} is a submodule: discard its changes in its own folder"),
            (Group::Staged, _) => format!("{path} is staged: unstage it first"),
            // Git lists a folder only when it is one.
            (Group::Untracked, _) if self.path.as_os_str().as_bytes().ends_with(b"/") => format!("{path} is a repository of its own: NyX does not remove it"),
            (Group::Untracked, _) => return Ok(Discard::Remove),
            (_, FileStatus::Modified | FileStatus::Deleted | FileStatus::TypeChanged) => return Ok(Discard::Restore),
            (_, FileStatus::Renamed | FileStatus::Copied) => format!("{path} was renamed, which NyX does not discard: stage it, or rename it back"),
            // Of `git add --intent-to-add`: the index has nothing to go back to.
            (_, _) => format!("{path} is new to Git and has nothing to go back to: stage it, or unstage it first"),
        }))
    }
}

/// A file about to be discarded.
struct Going {
    path: PathBuf,
    how: Discard,
    now: There,
}

impl Going {
    fn bytes(&self) -> u64 {
        if let There::File(stamp) = &self.now { stamp.len } else { 0 }
    }
}

impl Repo {
    /// Discards what is not staged of the files at `paths`: they go back to what
    /// is staged of them, and those that are new are removed. What is lost is
    /// kept under `kept`, for [`undo_discard`](Repo::undo_discard). All of them
    /// or, with an error that says why, none.
    pub fn discard(&self, paths: &[&Path], kept: &Path) -> Result<Discarded> {
        let _turn = turns::files(self.git_dir())?;
        self.is_idle()?;
        let going = self.going(paths)?;
        let bytes: u64 = going.iter().map(Going::bytes).sum();
        if bytes > MAX_DISCARD {
            let mb = |bytes: u64| bytes.div_ceil(1 << 20);
            return Err(no(format!("These files have {} MB, and NyX keeps at most {} MB of one discard: choose fewer", mb(bytes), mb(MAX_DISCARD))));
        }
        let now = SystemTime::now();
        kept::prune(kept, now, bytes);
        let copy = Kept::new(kept, self.root(), now)?;
        let mut list = self.keep(&going, &copy).inspect_err(|_| copy.remove())?;
        let mut taken = HashSet::new();
        if let Err(why) = self.take_away(&going, &mut taken) {
            return Err(if self.put_all_back(&going, &taken, &copy) {
                copy.remove();
                no(format!("{why}. Nothing was discarded"))
            } else {
                no(format!("{why}. Not everything could be put back: it is kept in {}", copy.shown()))
            });
        }
        let changed = self.differ().ok();
        for (item, going) in list.items.iter_mut().zip(&going) {
            // One that somebody wrote right after is not as this left it.
            let ours = going.how == Discard::Remove || changed.as_ref().is_some_and(|changed| !changed.contains(&going.path));
            item.left = Was::at(&self.root().join(&going.path)).ok().flatten().filter(|_| ours);
            if going.how == Discard::Remove {
                place::remove_empty(self.root(), &going.path);
            }
        }
        // It is done. Without this it cannot be undone, but the copies are there.
        let _ = copy.write(&list);
        let removed = going.iter().filter(|going| going.how == Discard::Remove).count();
        Ok(Discarded { id: copy.id, restored: going.len() - removed, removed, until: now + KEPT_FOR })
    }

    /// Puts back what the discard `id` took away, when the files are still as it
    /// left them: all of them or, with an error that says why, none. How many
    /// there are.
    pub fn undo_discard(&self, id: &str, kept: &Path) -> Result<usize> {
        let _turn = turns::files(self.git_dir())?;
        self.is_idle()?;
        let (copy, list) = Kept::open(kept, self.root(), id)?;
        let kept_in = || format!("What was discarded is kept in {}", copy.shown());
        let mut back = Vec::new();
        for item in &list.items {
            let path = item.path.path();
            if !place::is_inside(&path) {
                return Err(no(format!("The list of what was discarded is damaged. {}", kept_in())));
            }
            place::check_way(self.root(), &path).map_err(|why| no(format!("{why}. {}", kept_in())))?;
            let at = self.root().join(&path);
            if !item.left.as_ref().is_some_and(|left| left.is_at(&at).unwrap_or(false)) {
                return Err(no(format!("{} changed after it was discarded, so nothing was put back. {}", path.display(), kept_in())));
            }
            back.push((path, item));
        }
        let failed = |path: &Path, why: std::io::Error| no(format!("{} could not be put back: {why}. {}", path.display(), kept_in()));
        // All of them are written beside their places first: a full disk is
        // found before anything changed.
        let mut new = Vec::new();
        for (i, (path, item)) in back.iter().enumerate() {
            let made = match item.was {
                Was::Nothing => Ok(None),
                Was::File { mode, .. } => self.beside(path, i, mode, &copy).map(Some),
                Was::Link(_) => self.beside(path, i, 0, &copy).map(Some),
            };
            match made {
                Ok(made) => new.push(made),
                Err(why) => {
                    new.into_iter().flatten().for_each(|new| _ = fs::remove_file(new));
                    back.iter().for_each(|(path, _)| place::remove_empty(self.root(), path));
                    return Err(failed(path, why));
                }
            }
        }
        for ((path, item), new) in back.iter().zip(new) {
            let at = self.root().join(path);
            match new {
                Some(new) => place::place(&new, &at, item.left != Some(Was::Nothing)).inspect_err(|_| _ = fs::remove_file(&new)),
                None => fs::remove_file(&at),
            }
            .map_err(|why| failed(path, why))?;
        }
        copy.remove();
        Ok(back.len())
    }

    /// An error while another git writes to the index.
    pub(crate) fn is_idle(&self) -> Result<()> {
        if self.git_dir().join("index.lock").exists() {
            return Err(no("Git is at work in this repository (it has an index.lock): try again when it is done"));
        }
        Ok(())
    }

    /// The files at `paths` with what is to become of them; an error when that
    /// cannot be done with one of them.
    fn going(&self, paths: &[&Path]) -> Result<Vec<Going>> {
        if paths.is_empty() {
            return Err(no("There is nothing to discard"));
        }
        let status = self.porcelain()?;
        let (mut going, mut seen) = (Vec::new(), HashSet::new());
        for &path in paths.iter().filter(|path| seen.insert(**path)) {
            let find = |files: &[FileChange]| files.iter().find(|file| file.path == path).cloned();
            let (file, group) = find(&status.unstaged)
                .map(|file| (file, Group::Unstaged))
                .or_else(|| find(&status.untracked).map(|file| (file, Group::Untracked)))
                .or_else(|| find(&status.staged).map(|file| (file, Group::Staged)))
                .ok_or_else(|| self.not_listed(path))?;
            let how = file.discard(group)?;
            let shown = path.display();
            if !place::is_inside(path) {
                return Err(no(format!("{shown} is not a file of this repository")));
            }
            place::check_way(self.root(), path)?;
            let now = look(&self.root().join(path)).map_err(|e| no(format!("{shown} could not be read: {e}")))?;
            match (&now, how) {
                (There::File(_) | There::Link(_), _) | (There::Nothing, Discard::Restore) => {}
                (There::Nothing, Discard::Remove) => return Err(changed(path)),
                (There::Folder, _) => return Err(no(format!("There is a folder where {shown} was: move it away first"))),
                (There::Other, _) => return Err(no(format!("{shown} is neither a file nor a link, and NyX cannot keep it"))),
            }
            going.push(Going { path: path.into(), how, now });
        }
        Ok(going)
    }

    /// Why a file that git does not list cannot be discarded.
    fn not_listed(&self, path: &Path) -> Error {
        let shown = path.display();
        let listed = || self.read().args(["ls-files", "--others", "--ignored", "--exclude-standard", "-z", "--"]).arg(path).run();
        let ignored = place::is_inside(path) && listed().is_ok_and(|files| files.strip_suffix(&[0]) == Some(path.as_os_str().as_bytes()));
        no(if ignored { format!("{shown} is ignored by Git, and NyX does not discard it") } else { format!("{shown} has no changes to discard") })
    }

    /// Copies all of `going`, and writes down what they are.
    fn keep(&self, going: &[Going], copy: &Kept) -> Result<List> {
        let mut items = Vec::new();
        for file in going {
            let from = self.root().join(&file.path);
            let kept = || -> std::io::Result<Option<Was>> {
                if file.now != There::Nothing {
                    place::copy(&from, &copy.copy_for(&file.path)?, 0o600)?;
                }
                // Of the copy, but with the mode that the file has.
                Ok(Was::at(&copy.copy(&file.path))?.map(|was| match (was, &file.now) {
                    (Was::File { len, hash, .. }, There::File(stamp)) => Was::File { len, hash, mode: stamp.mode },
                    (was, _) => was,
                }))
            };
            let was = kept().map_err(|e| no(format!("{} could not be kept, so nothing was discarded: {e}", file.path.display())))?;
            items.push(Item { path: Name::of(&file.path), was: was.ok_or_else(|| changed(&file.path))?, left: None });
        }
        let list = List { root: Name::of(self.root()), items };
        copy.write(&list).map_err(|e| no(format!("The changes could not be kept, so nothing was discarded: {e}")))?;
        if let Some(file) = going.iter().find(|file| !self.is_still(file)) {
            return Err(changed(&file.path));
        }
        Ok(list)
    }

    /// Whether `file` is what it was when it was looked at.
    fn is_still(&self, file: &Going) -> bool {
        look(&self.root().join(&file.path)).is_ok_and(|now| now == file.now)
    }

    /// Removes all of `going`, and has git write those it has. `taken` has those
    /// that are gone, or were before.
    fn take_away<'a>(&self, going: &'a [Going], taken: &mut HashSet<&'a Path>) -> Result<()> {
        taken.extend(going.iter().filter(|file| file.now == There::Nothing).map(|file| file.path.as_path()));
        for file in going.iter().filter(|file| file.now != There::Nothing) {
            if !self.is_still(file) {
                return Err(changed(&file.path));
            }
            fs::remove_file(self.root().join(&file.path)).map_err(|e| no(format!("{} could not be removed: {e}", file.path.display())))?;
            taken.insert(&file.path);
        }
        let restored = || going.iter().filter(|file| file.how == Discard::Restore);
        let names: Vec<u8> = restored().flat_map(|file| file.path.as_os_str().as_bytes().iter().copied().chain([0])).collect();
        if !names.is_empty() {
            // Without `--force`: it writes only where nothing is.
            self.write().args(["checkout-index", "--index", "--quiet", "-z", "--stdin"]).stdin(names).run()?;
        }
        match restored().find(|file| look(&self.root().join(&file.path)).is_ok_and(|now| now == There::Nothing)) {
            Some(file) => Err(no(format!("Git did not write {}", file.path.display()))),
            None => Ok(()),
        }
    }

    /// After a discard that failed: puts those that were `taken` back. Whether
    /// all of `going` is as it was, and no copy is needed.
    fn put_all_back(&self, going: &[Going], taken: &HashSet<&Path>, copy: &Kept) -> bool {
        let differ = self.differ();
        let mut all = true;
        for (i, file) in going.iter().enumerate().filter(|(_, file)| taken.contains(file.path.as_path())) {
            let at = self.root().join(&file.path);
            let there = look(&at).is_ok_and(|now| now != There::Nothing);
            // What is there now is what git wrote, or somebody else did.
            if there && !(file.how == Discard::Restore && differ.as_ref().is_ok_and(|differ| !differ.contains(&file.path))) {
                all = false;
                continue;
            }
            all &= match &file.now {
                There::Nothing => !there || fs::remove_file(&at).is_ok(),
                now => {
                    let mode = if let There::File(stamp) = now { stamp.mode } else { 0 };
                    self.beside(&file.path, i, mode, copy).and_then(|new| place::place(&new, &at, there)).is_ok()
                }
            };
        }
        all
    }

    /// The copy of the file at `path` with this mode, beside the place it
    /// goes to. It is the `i`th.
    fn beside(&self, path: &Path, i: usize, mode: u32, copy: &Kept) -> std::io::Result<PathBuf> {
        let at = self.root().join(path);
        let folder = at.parent().unwrap_or(self.root());
        fs::create_dir_all(folder)?;
        let new = folder.join(format!(".nyx-{}-{i}", copy.id));
        let made = place::copy(&copy.copy(path), &new, 0o600).and_then(|()| place::finish(&new, mode));
        made.inspect_err(|_| _ = fs::remove_file(&new))?;
        Ok(new)
    }

    /// The files that are not as the index has them.
    fn differ(&self) -> Result<HashSet<PathBuf>> {
        let out = self.read().args(["diff", "--no-ext-diff", "--name-only", "--no-renames", "--no-relative", "-z"]).run()?;
        Ok(records(&out)?.map(bytes_to_path).collect())
    }
}

fn changed(path: &Path) -> Error {
    no(format!("{} changed just now, so nothing was discarded", path.display()))
}
