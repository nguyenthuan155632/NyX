//! The folders whose projects a phone can begin a session in: each folder directly inside
//! one is offered, without a pane being open there. The config file names them, and a
//! paired phone may too.
//!
//! That is the only place where text of a phone becomes a path. So it is looked at closely
//! ([`asked`], and [`allowed`] again once the disk said where it leads), it has to be there
//! already, and all that is read in it are the names of the folders. A session still starts
//! only in a folder that was offered by its id.

pub mod looking;

use std::path::{Component, Path, PathBuf};

use nyx_remote::{WorkspaceFrom, WorkspaceParent, Workspaces};

use super::host::{Event, Link};
use super::repos::id;
use super::saying::clean;
use super::sessions::places;
use crate::instance;
use looking::{Found, Seen};

/// Most that phones can add, and most that count of the config file.
pub const MOST: usize = 16;

const EMPTY: &str = "write the path of a folder, such as ~/workspaces";
const WHOLE: &str = "write the whole path: it begins with ~/ or with /";
const OUTSIDE: &str = "choose your home folder, a folder in it, or one on a disk under /Volumes: NyX takes no other";
pub const THERE: &str = "this folder is in the list already";
pub const FULL: &str = "there are 16 folders from phones already: remove one first";
pub const GONE: &str = "this folder is not in the list any more";
pub const CONFIGURED: &str = "this folder is in the config file of NyX: take it out there, on the Mac";
const CUT: &str = "NyX does not offer all folders in it: there are too many";

/// A folder with projects.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Parent {
    pub path: PathBuf,
    /// A phone named it, and not the config file: it has to be [`allowed`].
    pub phone: bool,
}

/// All of them, those of the config file first, and each once.
pub fn merged(config: &[PathBuf], phones: &[PathBuf]) -> Vec<Parent> {
    let phones = phones.iter().filter(|path| !config.contains(path));
    let config = config.iter().map(|path| Parent { path: path.clone(), phone: false });
    config.chain(phones.map(|path| Parent { path: path.clone(), phone: true })).collect()
}

/// Whether a phone may name `path`, which has no `..` in it.
pub fn allowed(path: &Path, home: &Path) -> bool {
    let disk = path.strip_prefix("/Volumes").is_ok_and(|rest| rest.components().next().is_some());
    disk || (home.parent().is_some() && path.starts_with(home))
}

/// The path that a person typed on a phone, or why it is none. The disk is not asked.
pub fn asked(text: &str, home: &Path) -> Result<PathBuf, String> {
    let text: String = clean(text).chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    if text.is_empty() {
        return Err(EMPTY.into());
    }
    let whole = match text.strip_prefix('~') {
        Some("") => home.into(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ if text.starts_with('/') => PathBuf::from(text),
        // That of somebody else, as a shell reads it, or one from nowhere.
        _ => return Err(WHOLE.into()),
    };
    let mut path = PathBuf::from("/");
    for part in whole.components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::ParentDir => drop(path.pop()),
            _ => {}
        }
    }
    if allowed(&path, home) { Ok(path) } else { Err(OUTSIDE.into()) }
}

/// What a phone is told of `parent`, of which the first `offered` folders are offered.
pub fn told(parent: &Parent, seen: &Seen, offered: usize) -> WorkspaceParent {
    let (folders, error) = match seen {
        Ok(found) => (Some(offered as u32), (found.more || offered < found.names.len()).then(|| CUT.to_string())),
        Err(why) => (None, Some(why.to_string())),
    };
    let from = if parent.phone { WorkspaceFrom::Phone } else { WorkspaceFrom::Config };
    WorkspaceParent { id: id(&parent.path), label: super::sessions::label(&parent.path), from, folders, error }
}

/// Whether `new` is one of `known`, whatever those are called.
fn is_known(new: &Found, known: &[(Parent, Seen)]) -> bool {
    known.iter().any(|(parent, seen)| parent.path == new.real || seen.as_ref().is_ok_and(|seen| seen.real == new.real))
}

impl Link {
    pub(super) fn workspaces_now(&self) -> Result<Workspaces, String> {
        let open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        Ok(Workspaces { parents: places(&open, &self.looking).parents })
    }

    pub(super) fn add_workspace(&self, text: &str) -> Result<Workspaces, String> {
        let open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        let (known, home) = (open.parents, open.home);
        let new = Parent { path: asked(text, &home)?, phone: true };
        let all: Vec<Parent> = std::iter::once(new).chain(known.iter().cloned()).collect();
        let mut seen = self.looking.look(&all, &home).into_iter();
        let new = seen.next().ok_or(GONE)??;
        if is_known(&new, &known.into_iter().zip(seen).collect::<Vec<_>>()) {
            return Err(THERE.into());
        }
        let (path, asked) = (new.real.clone(), std::time::Instant::now());
        self.ask(instance::ANSWER_WAIT, |reply| Event::WorkspaceAdd { path, asked, reply })??;
        self.workspaces_now()
    }

    pub(super) fn remove_workspace(&self, workspace: &str) -> Result<Workspaces, String> {
        let (workspace, asked) = (workspace.to_string(), std::time::Instant::now());
        self.ask(instance::ANSWER_WAIT, |reply| Event::WorkspaceRemove { workspace, asked, reply })??;
        self.workspaces_now()
    }
}

#[cfg(test)]
mod tests;
