//! What git would run that whoever works in a worktree could have written: a
//! hook that lies in the folder, or a filter that `.gitattributes` names. A
//! commit for a seat runs outside of its sandbox, so these have to be as in the
//! commit that the person began from.
//!
//! A hook that is as it was may still start what was changed, such as the tests
//! of the repository. That is not found here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use crate::discard::no;
use crate::discard::place::{There, look};
use crate::error::Result;
use crate::repo::Repo;
use crate::run::{broke_off, bytes_to_path, check_rev, line, records, text};
use crate::tree::{Entry, parse_tree};

/// Where programs that run hooks keep what they run, beside `core.hooksPath`.
const MANAGERS: [&str; 5] = [".husky", ".lefthook", ".lefthook-local", ".pre-commit-config.yaml", ".overcommit.yml"];

/// What lefthook reads, before its ending. The local ones are usually ignored by
/// git, and run all the same.
const LEFTHOOK: [&str; 6] = ["lefthook", ".lefthook", ".config/lefthook", "lefthook-local", ".lefthook-local", ".config/lefthook-local"];
const ENDINGS: [&str; 5] = ["yml", "yaml", "json", "jsonc", "toml"];

/// The most files looked at below these.
const MAX_FILES: usize = 1000;

/// What is not as in the commit that the person knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Untrusted {
    /// Hooks that were added, changed or removed, and what they are made of.
    pub hooks: Vec<PathBuf>,
    /// Files that git would run another filter on.
    pub filters: Vec<PathBuf>,
}

impl Repo {
    /// What a commit of `paths` would run that is not as in commit `base`.
    pub(super) fn untrusted<'a>(&self, base: &str, paths: impl Iterator<Item = &'a PathBuf>) -> Result<Option<Untrusted>> {
        let filters = self.filters_differ(base, paths.map(PathBuf::as_path))?;
        let found = Untrusted { hooks: self.hooks_differ(base)?, filters };
        Ok((found != Untrusted::default()).then_some(found))
    }

    /// Those of `paths` that have another filter than in `base`.
    pub(super) fn filters_differ<'a>(&self, base: &str, paths: impl Iterator<Item = &'a Path>) -> Result<Vec<PathBuf>> {
        check_rev(base)?;
        let names: Vec<u8> = paths.flat_map(|path| path.as_os_str().as_bytes().iter().copied().chain([0])).collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let filters = |source: Option<String>| -> Result<Vec<(PathBuf, Vec<u8>)>> {
            let out = self.read().args(["check-attr", "-z"]).args(source).args(["--stdin", "filter"]).stdin(names.clone()).run()?;
            let all: Vec<&[u8]> = records(&out)?.collect();
            let (all, rest) = all.as_chunks();
            if !rest.is_empty() {
                return Err(broke_off());
            }
            Ok(all.iter().map(|[path, _name, value]| (bytes_to_path(path), value.to_vec())).collect())
        };
        let (was, is) = (filters(Some(format!("--source={base}")))?, filters(None)?);
        if was.len() != is.len() {
            return Err(broke_off());
        }
        Ok(was.into_iter().zip(is).filter(|(was, is)| was != is).map(|(_, (path, _))| path).collect())
    }

    /// The files of hooks in this folder that are not as in `base`.
    fn hooks_differ(&self, base: &str) -> Result<Vec<PathBuf>> {
        let hooks = bytes_to_path(line(&self.read().args(["rev-parse", "--git-path", "hooks"]).run()?));
        let mut places: BTreeSet<PathBuf> = MANAGERS.iter().map(PathBuf::from).collect();
        places.extend(LEFTHOOK.iter().flat_map(|name| ENDINGS.map(|ending| PathBuf::from(format!("{name}.{ending}")))));
        // By its name, and by where it is: either may be in the folder.
        let hooks = plain(&self.root().join(hooks));
        let root = self.root().canonicalize().map_err(|e| no(format!("The folder is gone: {e}")))?;
        let inside = [hooks.strip_prefix(self.root()).ok().map(PathBuf::from), hooks.canonicalize().ok().and_then(|real| real.strip_prefix(&root).ok().map(PathBuf::from))];
        // Those in the git directory are of the person: nobody writes there from
        // a sandbox.
        let common = self.common_dir()?;
        let is_kept = |place: &Path| [self.git_dir(), &common].iter().any(|dir| self.root().join(place).starts_with(dir) || root.join(place).starts_with(dir));
        for place in inside.into_iter().flatten().filter(|place| !is_kept(place)) {
            if place.as_os_str().is_empty() {
                // All of the folder would be hooks.
                return Ok(vec![PathBuf::from(".")]);
            }
            places.insert(place);
        }

        let out = self.read().args(["ls-tree", "-r", "-z", "--full-tree", base, "--"]).args(&places).run()?;
        let mut was: BTreeMap<PathBuf, Entry> = parse_tree(&out)?.into_iter().collect();
        let (mut differ, mut seen) = (BTreeSet::new(), BTreeSet::new());
        let mut open: Vec<PathBuf> = places.into_iter().collect();
        while let Some(path) = open.pop() {
            if seen.len() > MAX_FILES {
                differ.insert(path);
                break;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let at = self.root().join(&path);
            let unread = |e: std::io::Error| no(format!("{} could not be read: {e}", path.display()));
            match look(&at).map_err(unread)? {
                There::Nothing => {}
                There::Folder => {
                    for entry in fs::read_dir(&at).map_err(unread)? {
                        open.push(path.join(entry.map_err(unread)?.file_name()));
                    }
                }
                There::File(stamp) => {
                    let same = match was.remove(&path) {
                        Some((mode, id)) if (mode == "100755") == (stamp.mode & 0o100 != 0) => {
                            let bytes = fs::read(&at).map_err(unread)?;
                            text(&self.read().args(["hash-object", "--stdin", "--no-filters"]).stdin(bytes).run()?) == id
                        }
                        _ => false,
                    };
                    if !same {
                        differ.insert(path);
                    }
                }
                // A link leads to what nobody looked at.
                There::Link(_) | There::Other => {
                    was.remove(&path);
                    differ.insert(path);
                }
            }
        }
        // And those that are gone.
        differ.extend(was.into_keys());
        Ok(differ.into_iter().collect())
    }
}

/// `path` without `.` and `..`, by its words alone.
fn plain(path: &Path) -> PathBuf {
    path.components().fold(PathBuf::new(), |mut all, part| {
        match part {
            Component::CurDir => {}
            Component::ParentDir => _ = all.pop(),
            part => all.push(part),
        }
        all
    })
}
