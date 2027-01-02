//! How a working tree is at a moment, by content, so that it can be told later
//! what somebody changed in it meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::discard::place::Was;
use crate::discard::no;
use crate::error::Result;
use crate::repo::Repo;
use crate::status::{Operation, operation};
use crate::tree::Change;

/// A path written down with its exact bytes, as text where they are.
mod exact {
    use super::*;
    use crate::discard::Name;

    pub fn serialize<S: serde::Serializer>(path: &Path, to: S) -> std::result::Result<S::Ok, S::Error> {
        Name::of(path).serialize(to)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(from: D) -> std::result::Result<PathBuf, D::Error> {
        Ok(Name::deserialize(from)?.path())
    }
}

/// A working tree at a moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The commit it was at.
    pub head: Option<String>,
    /// The branch it was on.
    pub branch: Option<String>,
    /// A merge or the like that was under way.
    pub operation: Option<Operation>,
    /// The files that were not as in this commit, by path: changed, staged,
    /// removed or not tracked. Not those that git ignores.
    pub files: Vec<SeenFile>,
}

/// A file that was not as in the commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenFile {
    #[serde(with = "exact")]
    pub path: PathBuf,
    /// What was staged of it, in words to compare; `None` when nothing was.
    pub staged: Option<String>,
    /// What the folder had.
    pub content: Content,
}

/// What a folder has at a path. Two that are equal are the same file by content,
/// whenever it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    Nothing,
    File {
        len: u64,
        /// It can be run.
        executable: bool,
        /// Of all its bytes. It finds a change, and is no proof against one who
        /// looks for two files with the same.
        hash: u64,
    },
    Link(#[serde(with = "exact")] PathBuf),
    /// A folder (a submodule, a repository of its own), or what is no file.
    Other,
}

impl Content {
    fn at(path: &Path) -> std::io::Result<Content> {
        Ok(match Was::at(path)? {
            Some(Was::Nothing) => Content::Nothing,
            Some(Was::File { len, mode, hash }) => Content::File { len, executable: mode & 0o100 != 0, hash },
            Some(Was::Link(to)) => Content::Link(to.path()),
            None => Content::Other,
        })
    }
}

/// How a working tree differs from what it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    /// It is at another commit: [`Repo::commits_since`] the old one tells which
    /// ones came.
    pub head: bool,
    /// It is on another branch.
    pub branch: bool,
    /// A merge or the like began or ended.
    pub operation: bool,
    /// The files with other changes than before, also those that have none any
    /// more: they were committed or taken back.
    pub files: Vec<PathBuf>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        *self == Differences::default()
    }
}

impl Snapshot {
    /// What is different in `now`, the later one.
    pub fn until(&self, now: &Snapshot) -> Differences {
        let by_path = |all: &'_ [SeenFile]| all.iter().cloned().map(|file| (file.path.clone(), file)).collect::<BTreeMap<_, _>>();
        let (was, is) = (by_path(&self.files), by_path(&now.files));
        let paths: BTreeSet<&PathBuf> = was.keys().chain(is.keys()).collect();
        Differences {
            head: self.head != now.head,
            branch: self.branch != now.branch,
            operation: self.operation != now.operation,
            files: paths.into_iter().filter(|path| was.get(*path) != is.get(*path)).cloned().collect(),
        }
    }
}

impl Repo {
    /// How this working tree is now. It reads every file that changed, and
    /// writes nothing.
    pub fn snapshot(&self) -> Result<Snapshot> {
        let now = self.porcelain()?;
        let staged: BTreeMap<PathBuf, String> = self.index_changes(None)?.into_iter().map(|change| (change.path.clone(), in_words(&change))).collect();
        let mut paths: BTreeSet<PathBuf> = staged.keys().cloned().collect();
        paths.extend(now.staged.iter().chain(&now.unstaged).chain(&now.untracked).flat_map(|file| file.paths()).map(PathBuf::from));
        let seen = |path: PathBuf| {
            let content = Content::at(&self.root().join(&path)).map_err(|e| no(format!("{} could not be read: {e}", path.display())))?;
            Ok(SeenFile { staged: staged.get(&path).cloned(), content, path })
        };
        Ok(Snapshot {
            head: now.head.sha().map(String::from),
            branch: now.head.branch().map(String::from),
            operation: operation(self.git_dir()),
            files: paths.into_iter().map(seen).collect::<Result<_>>()?,
        })
    }
}

fn in_words(change: &Change) -> String {
    match &change.new {
        _ if change.unmerged => "in conflict".into(),
        Some((mode, id)) => format!("{mode} {id}"),
        None => "removed".into(),
    }
}
