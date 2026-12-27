//! Where NyX keeps what was discarded: a folder for each discard, with the
//! files under the names they had and a list of what to do with them.

use std::fs::{self, DirBuilder, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::Result;

use super::place::{There, Was, look};
use super::{KEPT_FOR, MAX_KEPT, Name, fnv, no};

const LIST: &str = "discarded.json";
const FILES: &str = "files";

/// One place of a discard.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Item {
    pub path: Name,
    /// What was there, of which there is a copy.
    pub was: Was,
    /// What discarding left there. `None` when that is not known.
    pub left: Option<Was>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct List {
    /// The top folder of the working tree.
    pub root: Name,
    pub items: Vec<Item>,
}

/// The folder of one discard.
#[derive(Debug)]
pub(super) struct Kept {
    pub id: String,
    pub folder: PathBuf,
}

/// The folder of the discard `id` of the repository at `root`.
pub(super) fn folder(kept: &Path, root: &Path, id: &str) -> PathBuf {
    kept.join(format!("{:016x}", fnv(root.as_os_str().as_bytes(), None))).join(id)
}

/// When the discard `id` was; `None` when that is no id.
fn when(id: &str) -> Option<SystemTime> {
    let (time, rest) = id.split_once('-')?;
    let is_id = !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit()) && rest.len() == 8 && rest.bytes().all(|b| b.is_ascii_hexdigit());
    UNIX_EPOCH.checked_add(Duration::from_secs(time.parse().ok().filter(|_| is_id)?))
}

/// Makes the folders down to `folder`, for this user only.
fn make(folder: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

impl Kept {
    /// A new one, made at `now`.
    pub fn new(kept: &Path, root: &Path, now: SystemTime) -> Result<Kept> {
        let time = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let id = format!("{time}-{:08x}", RandomState::new().build_hasher().finish() as u32);
        let folder = folder(kept, root, &id);
        make(&folder.join(FILES)).map_err(|e| no(format!("There is no place to keep what would be discarded, so nothing was: {e}")))?;
        Ok(Kept { id, folder })
    }

    pub fn open(kept: &Path, root: &Path, id: &str) -> Result<(Kept, List)> {
        let gone = || no("What was discarded is not kept any more: it was put back, is older than 14 days, or made room for newer");
        when(id).ok_or_else(gone)?;
        let folder = folder(kept, root, id);
        let text = fs::read(folder.join(LIST)).map_err(|_| gone())?;
        let list: List = serde_json::from_slice(&text).ok().filter(|list: &List| list.root == Name::of(root)).ok_or_else(gone)?;
        Ok((Kept { id: id.into(), folder }, list))
    }

    /// Where the copy of the file at `path` is.
    pub fn copy(&self, path: &Path) -> PathBuf {
        self.folder.join(FILES).join(path)
    }

    /// The same, with the folders it needs.
    pub fn copy_for(&self, path: &Path) -> io::Result<PathBuf> {
        let copy = self.copy(path);
        make(copy.parent().unwrap_or(&copy))?;
        Ok(copy)
    }

    /// Writes the list, all of it or none.
    pub fn write(&self, list: &List) -> io::Result<()> {
        let new = self.folder.join("new");
        let _ = fs::remove_file(&new);
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?.write_all(&serde_json::to_vec(list)?)?;
        fs::rename(&new, self.folder.join(LIST))
    }

    /// Nothing of it is needed any more.
    pub fn remove(&self) {
        let _ = fs::remove_dir_all(&self.folder);
        // That of the repository, when it was the last.
        let _ = self.folder.parent().map(fs::remove_dir);
    }

    /// For a sentence, with `~` for the home folder.
    pub fn shown(&self) -> String {
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|home| !home.as_os_str().is_empty());
        match home.and_then(|home| self.folder.strip_prefix(home).ok().map(Path::to_path_buf)) {
            Some(rest) => format!("~/{}", rest.display()),
            None => self.folder.display().to_string(),
        }
    }
}

/// Removes what is older than [`KEPT_FOR`] by `now`, and then the oldest until
/// `room` more bytes fit into [`MAX_KEPT`]. Only folders that were made here.
pub(super) fn prune(kept: &Path, now: SystemTime, room: u64) {
    let folders = |of: &Path| fs::read_dir(of).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| look(path).is_ok_and(|is| is == There::Folder));
    let mut all: Vec<_> = folders(kept)
        .flat_map(|repo| folders(&repo))
        .filter_map(|folder| Some((when(folder.file_name()?.to_str()?)?, folder)))
        .map(|(when, folder)| (when, size(&folder), folder))
        .collect();
    all.sort();
    let mut bytes: u64 = all.iter().map(|(_, size, _)| size).sum();
    for (when, size, folder) in all {
        let old = now.duration_since(when).is_ok_and(|age| age > KEPT_FOR);
        if (old || bytes + room > MAX_KEPT) && fs::remove_dir_all(&folder).is_ok() {
            bytes -= size;
            let _ = folder.parent().map(fs::remove_dir);
        }
    }
}

fn size(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.metadata().map_or(0, |is| if is.is_dir() { size(&entry.path()) } else { is.len() })).sum()
}
