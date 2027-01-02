//! Keeping contents as they are at a moment, to be approved and committed later
//! whatever becomes of the files meanwhile.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use crate::discard::no;
use crate::discard::place::{There, is_inside, look};
use crate::error::Result;
use crate::repo::Repo;
use crate::run::{broke_off, records, text};
use crate::tree::{Entry, parse_tree};

use super::{Blob, Mode};
use crate::scratch::Scratch;

/// The most bytes of a file that is kept. No host takes larger ones.
const MAX_FILE: u64 = 200 << 20;

/// Some lines of a file and what they became: these lines of the old one,
/// counted from 0, are replaced by those of the new one. Either may be none.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LineChange {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// What came of a look at a file that is to be kept.
enum Kept {
    Done(Option<Blob>),
    /// It is there so, and git is to keep it.
    Staged(There),
}

/// Whether the folder is the top of a repository.
fn is_repository(folder: &Path) -> bool {
    look(&folder.join(".git")).is_ok_and(|git| git != There::Nothing)
}

impl Repo {
    /// Keeps the contents that the files at `paths` have now as blobs, and tells
    /// which: for [`CommitFor`](super::CommitFor). `None` for one that is gone
    /// and is in the commit that this worktree is at. Git's filters run, so an
    /// error when they are not those of commit `base`. No link is followed.
    pub fn keep_contents(&self, base: &str, paths: &[&Path]) -> Result<BTreeMap<PathBuf, Option<Blob>>> {
        if let Some(path) = paths.iter().find(|path| !is_inside(path)) {
            return Err(no(format!("{} is not a file of this repository", path.display())));
        }
        if let Some(path) = self.filters_differ(base, paths.iter().copied())?.first() {
            return Err(no(format!("The filter that Git runs on {} was changed in .gitattributes, so it is not run", path.display())));
        }
        let was = self.entries_at_head(paths)?;
        let mut kept = BTreeMap::new();
        let mut staged = Vec::new();
        for path in paths {
            match self.keep_one(path, was.get(*path))? {
                Kept::Staged(there) => staged.push((*path, there)),
                Kept::Done(blob) => _ = kept.insert(path.to_path_buf(), blob),
            }
        }
        let blobs = self.keep_staged(staged.iter().map(|(path, _)| *path), &was)?;
        for (path, before) in staged {
            let (shown, blob) = (path.display(), blobs.get(path).ok_or_else(broke_off)?);
            if (before == There::Folder) != (blob.mode == Mode::Submodule) || look(&self.root().join(path)).ok().as_ref() != Some(&before) {
                return Err(no(format!("{shown} changed just now: try again")));
            }
            kept.insert(path.into(), Some(blob.clone()));
        }
        Ok(kept)
    }

    /// What the commit that this worktree is at has at `paths`.
    fn entries_at_head(&self, paths: &[&Path]) -> Result<BTreeMap<PathBuf, Entry>> {
        let mut all = BTreeMap::new();
        // A command line is not endless.
        for some in paths.chunks(500) {
            all.extend(parse_tree(&self.read().args(["ls-tree", "-z", "--full-tree", "HEAD", "--"]).args(some).run()?)?);
        }
        Ok(all)
    }

    /// Keeps one file, or tells what is there of one that is kept with others.
    /// `was`: what the commit has there.
    fn keep_one(&self, path: &Path, was: Option<&Entry>) -> Result<Kept> {
        let shown = path.display();
        let unread = |e: io::Error| no(format!("{shown} could not be read: {e}"));
        for folder in path.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
            match look(&self.root().join(folder)).map_err(unread)? {
                There::Link(_) => return Err(no(format!("{shown} is behind {}, a link that NyX does not follow", folder.display()))),
                There::Folder if is_repository(&self.root().join(folder)) => {
                    return Err(no(format!("{shown} is in {}, a repository of its own", folder.display())));
                }
                _ => {}
            }
        }
        let at = self.root().join(path);
        let mut there = look(&at).map_err(unread)?;
        if there != There::Nothing && has_other_case(self.root(), path).map_err(unread)? {
            // Git tells `a` from `A`, and there is no such file to it.
            there = There::Nothing;
        }
        let was = was.map(|(mode, _)| Mode::of(mode));
        match &there {
            There::File(stamp) if stamp.len > MAX_FILE => Err(no(format!("{shown} has more than {} MB", MAX_FILE >> 20))),
            There::File(_) => Ok(Kept::Staged(there)),
            There::Link(to) => {
                let to = to.as_os_str().as_bytes().to_vec();
                let id = text(&self.quiet().args(["hash-object", "-w", "--stdin", "--no-filters"]).stdin(to).run()?);
                Ok(Kept::Done(Some(Blob { mode: Mode::Link, id })))
            }
            There::Folder if is_repository(&at) => {
                let is_known = was == Some(Some(Mode::Submodule)) || self.is_new_submodule(path)?;
                if is_known { Ok(Kept::Staged(there)) } else { Err(no(format!("{shown} is a repository of its own, and no submodule"))) }
            }
            There::Nothing | There::Folder => match was {
                // Git makes an empty folder for one that is not there.
                Some(Some(Mode::Submodule)) if there == There::Folder => Err(no(format!("The submodule {shown} is not checked out"))),
                Some(Some(_)) if self.is_left_out(path)? => Err(no(format!("{shown} is not checked out here (a sparse checkout), and was not removed"))),
                Some(Some(_)) => Ok(Kept::Done(None)),
                _ => Err(no(format!("There is no file {shown}"))),
            },
            There::Other => Err(no(format!("{shown} is neither a file nor a link"))),
        }
    }

    /// Keeps the files and submodules at `paths` as `git add` would, in an index
    /// of its own. It has what the commit has there, since git leaves the ends of
    /// lines alone in a file that was committed with those of Windows. Of a
    /// submodule git reads only the commit it is at, and runs nothing in there.
    fn keep_staged<'a>(&self, paths: impl Iterator<Item = &'a Path> + Clone, was: &BTreeMap<PathBuf, Entry>) -> Result<BTreeMap<PathBuf, Blob>> {
        let names: Vec<u8> = paths.clone().flat_map(|path| path.as_os_str().as_bytes().iter().copied().chain([0])).collect();
        if names.is_empty() {
            return Ok(BTreeMap::new());
        }
        let scratch = Scratch::new(self)?;
        let files = paths.filter_map(|path| was.get(path).filter(|(mode, _)| mode.starts_with("100")).map(|entry| (path, Some(entry.clone()))));
        self.put(Some(&scratch), files, 0)?;
        let git = || self.quiet().env("GIT_INDEX_FILE", scratch.index());
        git().args(["update-index", "--add", "-z", "--stdin"]).stdin(names).run()?;
        // In the form of `ls-tree`.
        let out = git().args(["ls-files", "-z", "--format=%(objectmode) - %(objectname)%x09%(path)"]).run()?;
        let blob = |(path, (mode, id)): (PathBuf, Entry)| Ok((path, Blob { mode: Mode::of(&mode).ok_or_else(broke_off)?, id }));
        parse_tree(&out)?.into_iter().map(blob).collect()
    }

    /// Whether the file is in the index, and git was told not to have it in the
    /// folder.
    fn is_left_out(&self, path: &Path) -> Result<bool> {
        let out = self.read().args(["ls-files", "-v", "-z", "--"]).arg(path).run()?;
        Ok(out.first().is_some_and(|mark| mark.eq_ignore_ascii_case(&b'S')))
    }

    /// Whether `.gitmodules` in the folder names a submodule at `path`.
    fn is_new_submodule(&self, path: &Path) -> Result<bool> {
        if !matches!(look(&self.root().join(".gitmodules")), Ok(There::File(_))) {
            return Ok(false);
        }
        let out = self.read().args(["config", "--file", ".gitmodules", "-z", "--get-regexp", r"^submodule\..*\.path$"]).output()?;
        // The name, a newline, the value.
        let named = |record: &[u8]| record.iter().position(|&b| b == b'\n').is_some_and(|at| &record[at + 1..] == path.as_os_str().as_bytes());
        Ok(records(out.if_any()?.unwrap_or_default())?.any(named))
    }

    /// The places where two contents of a file differ, from the first on. `old`
    /// is `None` for a new file. An error when they are not text.
    pub fn line_changes(&self, old: Option<&Blob>, new: &Blob) -> Result<Vec<LineChange>> {
        let Some(old) = old else {
            return Ok(vec![LineChange { old: 0..0, new: 0..lines(&self.content(new)?).len() }]);
        };
        check_ids([old, new])?;
        let options = ["--unified=0", "--inter-hunk-context=0", "--no-color", "--no-ext-diff", "--no-textconv"];
        let out = self.read().timeout(self.read_timeout).arg("diff").args(options).args([&old.id, &new.id, "--"]).run()?;
        let heads = out.split(|&b| b == b'\n').filter(|line| line.starts_with(b"@@ "));
        let all = heads.map(|head| parse_head(&String::from_utf8_lossy(head)).ok_or_else(broke_off)).collect::<Result<Vec<_>>>()?;
        if all.is_empty() && old.id != new.id {
            return Err(no("The file is not text, and has no lines to choose"));
        }
        Ok(all)
    }

    /// Keeps `old` with only the changes `chosen` of those that make it `new`:
    /// for a file with lines that are not in the commit. They are ordered and do
    /// not overlap, and may be parts of what
    /// [`line_changes`](Repo::line_changes) told.
    pub fn keep_part(&self, old: Option<&Blob>, new: &Blob, chosen: &[LineChange]) -> Result<Blob> {
        let has_lines = |blob: &Blob| matches!(blob.mode, Mode::File | Mode::Executable);
        if !has_lines(new) || !old.is_none_or(has_lines) {
            return Err(no("A link or a submodule has no lines to choose"));
        }
        let was = old.map(|old| self.content(old)).transpose()?.unwrap_or_default();
        let content = part(&was, &self.content(new)?, chosen).ok_or_else(|| no("The chosen lines are not in the file"))?;
        let out = self.quiet().args(["hash-object", "-w", "--stdin", "--no-filters"]).stdin(content).run()?;
        Ok(Blob { mode: new.mode, id: text(&out) })
    }

    fn content(&self, blob: &Blob) -> Result<Vec<u8>> {
        check_ids([blob])?;
        self.read_at_most(MAX_FILE as usize).args(["cat-file", "blob", &blob.id]).run()
    }
}

fn check_ids<const N: usize>(blobs: [&Blob; N]) -> Result<()> {
    blobs.into_iter().try_for_each(|blob| crate::run::check_rev(&blob.id))
}

/// Whether the file that is found at `path` is written there with other large and
/// small letters, in its name or in that of a folder. Most disks of a Mac do not
/// tell them apart.
fn has_other_case(root: &Path, path: &Path) -> io::Result<bool> {
    let mut at = root.to_path_buf();
    // The usual case, without a look at all files of the folders.
    if fs::canonicalize(root.join(path)).ok() == fs::canonicalize(root).ok().map(|root| root.join(path)) {
        return Ok(false);
    }
    for name in path.iter() {
        let small = |name: &OsStr| name.to_string_lossy().to_lowercase();
        let mut alike = false;
        for entry in fs::read_dir(&at)? {
            let is = entry?.file_name();
            if is == name {
                alike = false;
                break;
            }
            alike |= small(&is) == small(name);
        }
        if alike {
            return Ok(true);
        }
        at.push(name);
    }
    Ok(false)
}

/// The lines of a file, each with its end.
fn lines(content: &[u8]) -> Vec<&[u8]> {
    content.split_inclusive(|&b| b == b'\n').collect()
}

/// `@@ -line,count +line,count @@`, with lines from 1, where a count of none
/// names the line before.
fn parse_head(head: &str) -> Option<LineChange> {
    let range = |part: &str, sign: char| {
        let part = part.strip_prefix(sign)?;
        let (from, count) = part.split_once(',').unwrap_or((part, "1"));
        let (from, count): (usize, usize) = (from.parse().ok()?, count.parse().ok()?);
        let from = if count == 0 { from } else { from.checked_sub(1)? };
        Some(from..from.checked_add(count)?)
    };
    let mut parts = head.split(' ').skip(1);
    Some(LineChange { old: range(parts.next()?, '-')?, new: range(parts.next()?, '+')? })
}

/// `old` with the lines of `chosen` replaced by those of `new`.
fn part(old: &[u8], new: &[u8], chosen: &[LineChange]) -> Option<Vec<u8>> {
    let (old, new) = (lines(old), lines(new));
    let (mut all, mut at) = (Vec::new(), (0, 0));
    for change in chosen {
        if change.old.start < at.0 || change.new.start < at.1 {
            return None;
        }
        all.extend_from_slice(old.get(at.0..change.old.start)?);
        old.get(change.old.clone())?;
        all.extend_from_slice(new.get(change.new.clone())?);
        at = (change.old.end, change.new.end);
    }
    all.extend_from_slice(old.get(at.0..)?);
    let mut content = Vec::new();
    for line in all {
        // The last line of a file may have no end, and may not be the last here.
        if content.last().is_some_and(|&b| b != b'\n') {
            content.push(b'\n');
        }
        content.extend_from_slice(line);
    }
    Some(content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chosen_lines() {
        let change = |old: Range<usize>, new: Range<usize>| LineChange { old, new };
        let (old, new) = (b"1\n2\n3".as_slice(), b"theirs\n2\n3\nmine\n".as_slice());
        let both = [change(0..1, 0..1), change(2..3, 2..4)];
        assert_eq!(part(old, new, &both).unwrap(), new);
        assert_eq!(part(old, new, &both[..1]).unwrap(), b"theirs\n2\n3");
        assert_eq!(part(old, new, &[change(3..3, 3..4)]).unwrap(), b"1\n2\n3\nmine\n", "a last line without an end");
        assert_eq!(part(old, new, &[]).unwrap(), old);
        assert_eq!(part(b"", new, &[change(0..0, 0..2)]).unwrap(), b"theirs\n2\n");
        for bad in [&[change(0..9, 0..1)][..], &[change(0..1, 0..9)], &[change(9..9, 0..0)], &[both[1].clone(), both[0].clone()]] {
            assert_eq!(part(old, new, bad), None);
        }
        // Built so that the range is the wrong way round.
        assert_eq!(part(old, new, &[LineChange { old: Range { start: 2, end: 1 }, new: 0..0 }]), None);
    }

    #[test]
    fn heads_of_hunks() {
        assert_eq!(parse_head("@@ -1 +1,2 @@ fn x"), Some(LineChange { old: 0..1, new: 0..2 }));
        assert_eq!(parse_head("@@ -3,0 +4 @@"), Some(LineChange { old: 3..3, new: 3..4 }));
        assert_eq!(parse_head("@@ -1,2 +0,0 @@"), Some(LineChange { old: 0..2, new: 0..0 }));
        for bad in ["@@ -0 +1 @@", "@@ -a +1 @@", "@@", "@@ +1 -1 @@"] {
            assert_eq!(parse_head(bad), None);
        }
    }
}
