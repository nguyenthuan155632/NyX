//! Joining what the seats made: merges of two commits each, in a worktree that
//! is there for it. What is a conflict is told and given up, never solved here.
//!
//! A join can be ended at any moment, with the program or by `kill`. What came of
//! it is then told by what git has ([`Repo::find_join`]), not by what was meant.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::commit::words;
use crate::discard::no;
use crate::error::Result;
use crate::repo::Repo;
use crate::run::{Git, broke_off, bytes_to_path, records};
use crate::scratch::Scratch;
use crate::status::{Operation, operation};
use crate::turns;

/// The most commits that are joined one after another.
pub const MAX_JOIN: usize = 5;

/// What the names of the branches begin with that NyX makes. It merges, and
/// puts commits elsewhere, on these only.
const OURS: &str = "council/";

/// The most files in conflict whose lines are looked for.
const MAX_CLASHES: usize = 200;
const MAX_DIFF: usize = 16 << 20;

/// What came of a join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joined {
    /// The merge commit, whose parents are exactly the two.
    Done(String),
    /// The commit was in it before, and there is nothing to merge.
    AlreadyIn,
    /// Both changed the same. The merge is under way until
    /// [`Repo::abort_join`].
    Conflicts(Vec<Clash>),
    /// Git gave up for another reason, such as a signature that failed: what it
    /// printed. To be followed by [`Repo::abort_join`] too.
    BrokenOff(String),
}

/// A file that two commits change in ways that do not go together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub path: PathBuf,
    /// The commit joined onto has the file, and so has the one that was to be
    /// joined. One without it removed or renamed it.
    pub there: (bool, bool),
    /// The lines of both, counted from 1, for each place. None where it is not
    /// about lines: a file that one removed, a picture.
    pub lines: Vec<(Range<u32>, Range<u32>)>,
}

/// What came of several joins, one after another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedAll {
    /// The commit after each one that is in.
    pub made: Vec<String>,
    /// Why the next one is not. `None`: all are in.
    pub stopped: Option<Joined>,
}

/// What there is of a join that was begun and of which nobody knows the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FoundJoin {
    /// It was made: a merge of exactly these two is in the branch.
    Made(String),
    /// It was broken off, and is under way still: [`Repo::abort_join`].
    BrokenOff,
    /// Something else is under way in this worktree.
    Another(Operation),
    /// There is nothing of it. `left` are files with changes: git was killed
    /// while it wrote them, and its lock is there too ([`Repo::index_lock`]), or
    /// somebody else did. With any, this worktree cannot join, and another one
    /// has to be made.
    NeverBegan { left: Vec<PathBuf> },
}

/// What there is of several joins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundJoins {
    /// The commit after each one that is in.
    pub made: Vec<String>,
    /// What there is of the next one. `None`: all are in.
    pub next: Option<FoundJoin>,
}

impl Repo {
    /// Merges commit `part` into the branch of this worktree, which is at commit
    /// `onto`, as a commit of its own in any case. Only in a linked worktree on
    /// a `council/` branch, with no change in it.
    pub fn join(&self, onto: &str, part: &str, message: &str) -> Result<Joined> {
        let _turn = turns::files(self.git_dir())?;
        self.check_ours()?;
        let (onto, part) = (self.resolve(onto)?, self.resolve(part)?);
        if message.trim().is_empty() {
            return Err(no("The message of the join is empty"));
        }
        self.forget_done()?;
        self.check_idle()?;
        self.check_clean()?;
        if self.head_commit()?.as_ref() != Some(&onto) {
            return Err(no(format!("{} is not at the commit to join onto any more", self.root().display())));
        }
        if self.contains(&onto, &part)? {
            return Ok(Joined::AlreadyIn);
        }
        let options = ["--no-ff", "--commit", "--no-squash", "--no-autostash", "--no-edit", "--no-verify", "--no-stat", "--no-log", "--cleanup=whitespace", "-m"];
        let out = self.quiet_merge().arg("merge").args(options).args([message, &part]).output()?;
        if out.status.success() {
            return Ok(self.find_merge(&onto, &part)?.map_or_else(|| Joined::BrokenOff(words(&out)), Joined::Done));
        }
        let clashes = self.clashes()?;
        Ok(if clashes.is_empty() { Joined::BrokenOff(words(&out)) } else { Joined::Conflicts(clashes) })
    }

    /// Joins up to [`MAX_JOIN`] commits onto `onto`, each with its message, one
    /// after another, until one does not go.
    pub fn join_all(&self, onto: &str, parts: &[(&str, &str)]) -> Result<JoinedAll> {
        check_count(parts.len())?;
        let (mut at, mut made) = (self.resolve(onto)?, Vec::new());
        for (part, message) in parts {
            match self.join(&at, part, message)? {
                Joined::Done(sha) => at = sha,
                Joined::AlreadyIn => {}
                stopped => return Ok(JoinedAll { made, stopped: Some(stopped) }),
            }
            made.push(at.clone());
        }
        Ok(JoinedAll { made, stopped: None })
    }

    /// Gives up the merge of `part` that is under way here, and brings the
    /// worktree back to what it was before. Whether there was one. An error when
    /// it is the merge of another commit, or when somebody changed a file since it
    /// began, as one does who solves a conflict: that would be lost.
    pub fn abort_join(&self, part: &str) -> Result<bool> {
        let _turn = turns::files(self.git_dir())?;
        self.check_ours()?;
        let part = self.resolve(part)?;
        match self.merging()? {
            None => Ok(false),
            Some(with) if with == [part] => {
                self.check_untouched()?;
                self.quiet_merge().args(["merge", "--abort"]).run().map(|_| true)
            }
            Some(_) => Err(no(format!("The merge in {} is another one, and was not begun by NyX", self.root().display()))),
        }
    }

    /// What there is of the join of `part` onto `onto`, by looking.
    pub fn find_join(&self, onto: &str, part: &str) -> Result<FoundJoin> {
        self.check_linked()?;
        let (onto, part) = (self.resolve(onto)?, self.resolve(part)?);
        if let Some(sha) = self.find_merge(&onto, &part)? {
            return Ok(FoundJoin::Made(sha));
        }
        if self.merging()? == Some(vec![part]) {
            return Ok(FoundJoin::BrokenOff);
        }
        if let Some(operation) = operation(self.git_dir())
            && !self.is_done()?
        {
            return Ok(FoundJoin::Another(operation));
        }
        let now = self.porcelain()?;
        let left = now.staged.iter().chain(&now.unstaged).chain(&now.untracked).map(|file| file.path.clone());
        let left: std::collections::BTreeSet<PathBuf> = left.collect();
        Ok(FoundJoin::NeverBegan { left: left.into_iter().collect() })
    }

    /// What there is of the joins of `parts` onto `onto`, one after another.
    pub fn find_joins(&self, onto: &str, parts: &[&str]) -> Result<FoundJoins> {
        check_count(parts.len())?;
        let (mut at, mut made) = (self.resolve(onto)?, Vec::new());
        for part in parts {
            if !self.contains(&at, part)? {
                match self.find_join(&at, part)? {
                    FoundJoin::Made(sha) => at = sha,
                    next => return Ok(FoundJoins { made, next: Some(next) }),
                }
            }
            made.push(at.clone());
        }
        Ok(FoundJoins { made, next: None })
    }

    /// The merge of exactly `part` into `onto` that HEAD has in it.
    fn find_merge(&self, onto: &str, part: &str) -> Result<Option<String>> {
        let out = self.read().args(["rev-list", "--parents", "--min-parents=2", "--max-parents=2", "HEAD", &format!("^{onto}"), "--"]).run()?;
        if out.last().is_some_and(|&b| b != b'\n') {
            return Err(broke_off());
        }
        let text = String::from_utf8_lossy(&out);
        Ok(text.lines().find_map(|line| line.strip_suffix(&format!(" {onto} {part}")).map(String::from)))
    }

    /// The commits that are being merged here.
    fn merging(&self) -> Result<Option<Vec<String>>> {
        match std::fs::read_to_string(self.git_dir().join("MERGE_HEAD")) {
            Ok(text) => Ok(Some(text.lines().map(String::from).collect())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(no(format!("What is being merged could not be read: {e}"))),
        }
    }

    /// Whether the merge that seems to be under way is in HEAD already: git was
    /// ended after it made the commit, and before it took its notes away.
    fn is_done(&self) -> Result<bool> {
        let Some(with) = self.merging()?.filter(|_| operation(self.git_dir()) == Some(Operation::Merge)) else { return Ok(false) };
        Ok(!with.is_empty() && with.iter().map(|part| self.contains("HEAD", part)).collect::<Result<Vec<_>>>()?.into_iter().all(|is_in| is_in))
    }

    /// Takes the notes of such a merge away. It changes no file.
    pub(super) fn forget_done(&self) -> Result<()> {
        if self.is_done()? { self.quiet().args(["merge", "--quit"]).run().map(drop) } else { Ok(()) }
    }

    /// An error when a file is neither as git left it at a conflict here, nor as
    /// it was before.
    pub(super) fn check_untouched(&self) -> Result<()> {
        // The tree that it wrote to the folder, with the marks of the conflicts.
        if !self.git_dir().join("AUTO_MERGE").exists() {
            return Ok(());
        }
        let scratch = Scratch::new(self)?;
        scratch.copy_index(self)?;
        let differ = |from: &str| {
            self.quiet().env("GIT_INDEX_FILE", scratch.index()).args(["read-tree", "--reset", from]).run()?;
            self.unstaged_in(&scratch)
        };
        let mut changed = differ("AUTO_MERGE")?;
        if !changed.is_empty() {
            let differ = differ("HEAD")?;
            changed.retain(|path| differ.contains(path));
        }
        match changed.first() {
            Some(path) => Err(no(format!("{} in {} was changed since the merge stopped, and that would be lost: commit it or take it back first", path.display(), self.root().display()))),
            None => Ok(()),
        }
    }

    /// Git for a merge or a rebase here, with nothing of the configuration that
    /// would solve a conflict by itself or go beyond this worktree.
    pub(super) fn quiet_merge(&self) -> Git {
        let settings = ["rerere.enabled=false", "submodule.recurse=false", "rebase.updateRefs=false", "rebase.autoSquash=false", "rebase.autoStash=false", "merge.autoStash=false"];
        settings.into_iter().fold(self.quiet(), |git, setting| git.args(["-c", setting]))
    }

    /// An error unless this is a linked worktree on a branch that NyX made.
    fn check_ours(&self) -> Result<()> {
        self.check_linked()?;
        match self.head_branch()? {
            Some(branch) => check_name(&branch),
            None => Err(no(format!("{} is on no branch", self.root().display()))),
        }
    }

    pub(super) fn check_idle(&self) -> Result<()> {
        self.is_idle()?;
        match operation(self.git_dir()) {
            Some(what) => Err(no(format!("A {} is under way in {}", name(what), self.root().display()))),
            None => Ok(()),
        }
    }

    /// The files in conflict here.
    pub(super) fn clashes(&self) -> Result<Vec<Clash>> {
        let mut all = parse_unmerged(&self.read_at_most(super::MAX_LIST).args(["ls-files", "--unmerged", "-z"]).run()?)?;
        for clash in all.iter_mut().take(MAX_CLASHES).filter(|clash| clash.there == (true, true)) {
            let diff = self.read_at_most(MAX_DIFF).args(["diff", "--cc", "--unified=0", "--inter-hunk-context=0", "--no-color", "--no-ext-diff", "--no-textconv", "--"]).arg(&clash.path).output()?;
            clash.lines = parse_places(&diff.stdout);
        }
        Ok(all)
    }
}

pub(super) fn check_name(branch: &str) -> Result<()> {
    if branch.starts_with(OURS) { Ok(()) } else { Err(no(format!("{branch} is not a branch that NyX made"))) }
}

fn check_count(count: usize) -> Result<()> {
    if (1..=MAX_JOIN).contains(&count) { Ok(()) } else { Err(no(format!("NyX joins 1 to {MAX_JOIN} branches, not {count}"))) }
}

pub(super) fn name(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::Rebase => "rebase",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
        Operation::Bisect => "bisect",
    }
}

/// Parses `ls-files --unmerged -z`: `mode id stage TAB path NUL`, where stage 2
/// is the commit joined onto and 3 the one to be joined.
fn parse_unmerged(bytes: &[u8]) -> Result<Vec<Clash>> {
    let mut all: Vec<Clash> = Vec::new();
    for record in records(bytes)? {
        let tab = record.iter().position(|&b| b == b'\t').filter(|&tab| tab > 0).ok_or_else(broke_off)?;
        let path: &Path = &bytes_to_path(&record[tab + 1..]);
        if all.last().is_none_or(|last| last.path != path) {
            all.push(Clash { path: path.into(), there: (false, false), lines: Vec::new() });
        }
        let last = all.last_mut().ok_or_else(broke_off)?;
        match record[tab - 1] {
            b'2' => last.there.0 = true,
            b'3' => last.there.1 = true,
            _ => {}
        }
    }
    Ok(all)
}

/// The places of a combined diff without context: each begins with
/// `@@@ -line,count -line,count +line,count @@@`. Lines of the files begin with
/// two other characters.
fn parse_places(diff: &[u8]) -> Vec<(Range<u32>, Range<u32>)> {
    let range = |part: Option<&str>| {
        let part = part?.strip_prefix('-')?;
        let (from, count) = part.split_once(',').unwrap_or((part, "1"));
        let (from, count): (u32, u32) = (from.parse().ok()?, count.parse().ok()?);
        // Of no lines it names the one before.
        let from = if count == 0 { from.checked_add(1)? } else { from };
        Some(from..from.checked_add(count)?)
    };
    let text = String::from_utf8_lossy(diff);
    let heads = text.lines().filter_map(|line| line.strip_prefix("@@@ "));
    heads.filter_map(|head| {
        let mut parts = head.split(' ');
        Some((range(parts.next())?, range(parts.next())?))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_and_sides_of_a_conflict() {
        let diff = b"diff --cc f\n@@@ -5,2 -6 +6,7 @@@ to\n++<<<<<<< HEAD\n @@@ -1 -1 +1 @@@\n@@@ -20,0 -21,3 +26,5 @@@\n@@@ -x -1 +1 @@@\n@@@ -4294967295,9 -1 +1 @@@\n";
        assert_eq!(parse_places(diff), [(5..7, 6..7), (21..21, 21..24)]);
        let list = b"100644 aa 1\ta b\x00100644 bb 2\ta b\x00100644 cc 3\ta b\x00100644 aa 1\tg\x00100644 aa 3\tg\0";
        let all = parse_unmerged(list).unwrap();
        assert_eq!(all.iter().map(|clash| (clash.path.to_str().unwrap(), clash.there)).collect::<Vec<_>>(), [("a b", (true, true)), ("g", (false, true))]);
        assert!(parse_unmerged(&list[..list.len() - 1]).is_err() && parse_unmerged(b"\tx\0").is_err());
    }
}
