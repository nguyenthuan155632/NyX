//! The overview: where HEAD is, how it relates to its upstream and the base
//! branch, and the working tree's staged, unstaged and untracked files.
//! Plus the actions on the working tree: stage, unstage, commit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{broke_off, bytes_to_path, line, records};
use crate::turns;

/// How a file changed. [`letter`](FileStatus::letter) gives the one-letter
/// form shown in the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FileStatus {
    /// Content changed (`M`).
    Modified,
    /// New file (`A`).
    Added,
    /// Removed file (`D`).
    Deleted,
    /// Moved, perhaps with changes (`R`); see [`FileChange::orig_path`].
    Renamed,
    /// Copied from another file (`C`).
    Copied,
    /// Changed kind, such as a file that became a symlink (`T`).
    TypeChanged,
    /// Unmerged after a conflicting merge, rebase or cherry-pick (`U`).
    Unmerged,
    /// Not tracked by git (`?`).
    Untracked,
}

impl FileStatus {
    /// The letter git uses: `M A D R C T U ?`.
    pub fn letter(self) -> char {
        match self {
            FileStatus::Modified => 'M',
            FileStatus::Added => 'A',
            FileStatus::Deleted => 'D',
            FileStatus::Renamed => 'R',
            FileStatus::Copied => 'C',
            FileStatus::TypeChanged => 'T',
            FileStatus::Unmerged => 'U',
            FileStatus::Untracked => '?',
        }
    }

    /// The status for one of git's letters, if it is one.
    pub(crate) fn from_letter(letter: u8) -> Option<FileStatus> {
        Some(match letter {
            b'M' => FileStatus::Modified,
            b'A' => FileStatus::Added,
            b'D' => FileStatus::Deleted,
            b'R' => FileStatus::Renamed,
            b'C' => FileStatus::Copied,
            b'T' => FileStatus::TypeChanged,
            b'U' => FileStatus::Unmerged,
            b'?' => FileStatus::Untracked,
            _ => return None,
        })
    }
}

/// Lines added and removed in a text file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LineCounts {
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
}

/// One changed file, in the working tree or in a commit.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileChange {
    /// The path relative to the repository root (the new path of a rename).
    pub path: PathBuf,
    /// The path before a rename or copy.
    pub orig_path: Option<PathBuf>,
    /// How it changed.
    pub status: FileStatus,
    /// Lines added and removed; `None` for binary files and for untracked
    /// files, which have nothing to compare against.
    pub lines: Option<LineCounts>,
    /// Git treats the content as binary.
    pub binary: bool,
    /// The file has unresolved conflicts.
    pub conflicted: bool,
    /// It is a submodule. Said only of files of the working tree.
    #[serde(default)]
    pub submodule: bool,
}

impl FileChange {
    /// The path for display (lossy where it is not UTF-8).
    pub fn display_path(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    /// Every path the change touches: the path, and the original path of a
    /// rename. Stage or unstage all of them to move a rename as one.
    pub fn paths(&self) -> Vec<&Path> {
        let mut paths = vec![self.path.as_path()];
        paths.extend(self.orig_path.as_deref());
        paths
    }
}

/// Which list of the working tree a file is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// In the index, to be committed.
    Staged,
    /// Changed in the working tree but not staged, or conflicted.
    Unstaged,
    /// Not tracked.
    Untracked,
}

/// Where HEAD points.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Head {
    /// On a branch. `sha` is `None` before the branch's first commit.
    Branch {
        /// The branch name, such as `main`.
        name: String,
        /// The commit, if the branch has one yet.
        sha: Option<String>,
    },
    /// On a commit, not on a branch.
    Detached {
        /// The full SHA.
        sha: String,
    },
}

impl Head {
    /// The branch name, unless detached.
    pub fn branch(&self) -> Option<&str> {
        match self {
            Head::Branch { name, .. } => Some(name),
            Head::Detached { .. } => None,
        }
    }

    /// The commit's full SHA, if there is a commit.
    pub fn sha(&self) -> Option<&str> {
        match self {
            Head::Branch { sha, .. } => sha.as_deref(),
            Head::Detached { sha } => Some(sha),
        }
    }

    /// The first seven characters of the SHA, as shown for a detached HEAD.
    pub fn short_sha(&self) -> Option<&str> {
        self.sha().map(|s| &s[..s.len().min(7)])
    }
}

/// A branch's upstream and how far apart they are.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Upstream {
    /// The upstream's short name, such as `origin/main`.
    pub name: String,
    /// Commits on the branch that the upstream does not have.
    pub ahead: u32,
    /// Commits on the upstream that the branch does not have.
    pub behind: u32,
    /// The upstream is configured but no longer exists (deleted on the
    /// remote and pruned).
    pub gone: bool,
}

/// An operation that stopped half way and waits for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Operation {
    /// A merge with conflicts to resolve.
    Merge,
    /// A rebase in progress.
    Rebase,
    /// A cherry-pick in progress.
    CherryPick,
    /// A revert in progress.
    Revert,
    /// A bisect session.
    Bisect,
}

/// Everything the overview shows.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Status {
    /// Where HEAD points.
    pub head: Head,
    /// The current branch's upstream, if it has one.
    pub upstream: Option<Upstream>,
    /// The base (default) branch, such as `main`: `origin/HEAD`, else `main`
    /// or `master`.
    pub base: Option<String>,
    /// When this working tree last fetched (the time `FETCH_HEAD` was
    /// written), if ever.
    pub last_fetch: Option<SystemTime>,
    /// A merge, rebase and so on that is in progress.
    pub operation: Option<Operation>,
    /// Changes in the index.
    pub staged: Vec<FileChange>,
    /// Changes in the working tree that are not staged, and conflicted files.
    pub unstaged: Vec<FileChange>,
    /// Files git does not track (each file, not collapsed folders).
    pub untracked: Vec<FileChange>,
}

impl Status {
    /// Nothing to commit and nothing untracked.
    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty() && self.untracked.is_empty()
    }

    /// Any file has unresolved conflicts.
    pub fn has_conflicts(&self) -> bool {
        self.unstaged.iter().any(|f| f.conflicted)
    }
}

/// What `git status --porcelain=v2 -z --branch` says, before line counts are
/// joined in.
#[derive(Debug, PartialEq)]
pub(crate) struct Porcelain {
    pub head: Head,
    pub upstream: Option<Upstream>,
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub untracked: Vec<FileChange>,
}

fn change(path: &[u8], orig: Option<&[u8]>, status: FileStatus) -> FileChange {
    FileChange {
        path: bytes_to_path(path),
        orig_path: orig.map(bytes_to_path),
        status,
        lines: None,
        binary: false,
        conflicted: status == FileStatus::Unmerged,
        submodule: false,
    }
}

/// Splits off the first `n` space-separated fields; the rest is the path,
/// which may itself contain spaces. An error when there is no path.
fn fields(record: &[u8], n: usize) -> Result<(Vec<&[u8]>, &[u8])> {
    let mut out = Vec::with_capacity(n);
    let mut rest = record;
    for _ in 0..n {
        let space = rest.iter().position(|&b| b == b' ').ok_or_else(broke_off)?;
        out.push(&rest[..space]);
        rest = &rest[space + 1..];
    }
    if rest.is_empty() { Err(broke_off()) } else { Ok((out, rest)) }
}

/// Parses `git status --porcelain=v2 -z --branch` output. Records git adds
/// in later versions, and ignored files, are skipped. An error when any part
/// is missing: a file that is not listed looks as if it had no change.
pub(crate) fn parse_porcelain(bytes: &[u8]) -> Result<Porcelain> {
    // Git says where HEAD is before all else, also when nothing changed.
    let (mut has_oid, mut has_head) = (false, false);
    let mut oid: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut upstream: Option<Upstream> = None;
    let mut has_ab = false;
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut untracked = Vec::new();

    let mut records = records(bytes)?;
    while let Some(record) = records.next() {
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        if let Some(header) = record.strip_prefix(b"# ") {
            let (key, value) = match header.iter().position(|&b| b == b' ') {
                Some(i) => (&header[..i], &header[i + 1..]),
                None => (header, &b""[..]),
            };
            has_oid |= key == b"branch.oid";
            has_head |= key == b"branch.head";
            match key {
                b"branch.oid" if value != b"(initial)" => oid = Some(text(value)),
                b"branch.head" if value != b"(detached)" => branch = Some(text(value)),
                b"branch.upstream" => upstream = Some(Upstream { name: text(value), ..Upstream::default() }),
                b"branch.ab" => {
                    has_ab = true;
                    if let Some(up) = upstream.as_mut() {
                        for part in value.split(|&b| b == b' ') {
                            let n = |s: &[u8]| String::from_utf8_lossy(s).parse().unwrap_or(0);
                            if let Some(a) = part.strip_prefix(b"+") {
                                up.ahead = n(a);
                            } else if let Some(b) = part.strip_prefix(b"-") {
                                up.behind = n(b);
                            }
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        match record.first().ok_or_else(broke_off)? {
            b'1' => {
                // 1 XY sub mH mI mW hH hI path
                let (f, path) = fields(record, 8)?;
                push_ordinary((f[1], f[2]), path, None, &mut staged, &mut unstaged)?;
            }
            b'2' => {
                // 2 XY sub mH mI mW hH hI Xscore path NUL origPath
                let (f, path) = fields(record, 9)?;
                let orig = records.next().filter(|name| !name.is_empty()).ok_or_else(broke_off)?;
                push_ordinary((f[1], f[2]), path, Some(orig), &mut staged, &mut unstaged)?;
            }
            b'u' => {
                // u XY sub m1 m2 m3 mW h1 h2 h3 path
                let (_, path) = fields(record, 10)?;
                unstaged.push(change(path, None, FileStatus::Unmerged));
            }
            b'?' => {
                let (_, path) = fields(record, 1)?;
                untracked.push(change(path, None, FileStatus::Untracked));
            }
            _ => {}
        }
    }

    if !has_oid || !has_head {
        return Err(broke_off());
    }
    if let Some(up) = upstream.as_mut() {
        // Git prints the upstream but no ahead/behind line when the
        // upstream branch no longer exists.
        up.gone = !has_ab;
    }
    let head = match branch {
        Some(name) => Head::Branch { name, sha: oid },
        None => Head::Detached { sha: oid.unwrap_or_default() },
    };
    Ok(Porcelain { head, upstream, staged, unstaged, untracked })
}

/// `sub` is `N...` but for a submodule, where it begins with `S`.
fn push_ordinary((xy, sub): (&[u8], &[u8]), path: &[u8], orig: Option<&[u8]>, staged: &mut Vec<FileChange>, unstaged: &mut Vec<FileChange>) -> Result<()> {
    let &[x, y] = xy else { return Err(broke_off()) };
    let submodule = sub.starts_with(b"S");
    let change = |orig: Option<&[u8]>, status| {
        let orig = orig.filter(|_| matches!(status, FileStatus::Renamed | FileStatus::Copied));
        FileChange { submodule, ..change(path, orig, status) }
    };
    if let Some(status) = FileStatus::from_letter(x) {
        staged.push(change(orig, status));
    }
    if let Some(status) = FileStatus::from_letter(y) {
        // The worktree side of a staged rename is the new path, unrenamed.
        let orig = if x == b'.' { orig } else { None };
        unstaged.push(change(orig, status));
    }
    Ok(())
}

/// One `--numstat` record: counts (`None` for binary) and the new path.
#[derive(Debug, PartialEq)]
pub(crate) struct Numstat {
    pub lines: Option<LineCounts>,
    pub path: PathBuf,
    pub orig_path: Option<PathBuf>,
}

/// Parses `--numstat -z` output: `added TAB removed TAB path NUL`, or for a
/// rename `added TAB removed TAB NUL old NUL new NUL`; binary files have `-`
/// for both counts. An error when any part is missing.
pub(crate) fn parse_numstat(bytes: &[u8]) -> Result<Vec<Numstat>> {
    let mut out = Vec::new();
    let mut records = records(bytes)?;
    while let Some(record) = records.next() {
        out.push(numstat_record(record, &mut records)?);
    }
    Ok(out)
}

/// One numstat record whose first part is `record`; takes the two extra
/// path parts of a rename from `rest`.
pub(crate) fn numstat_record<'a>(record: &'a [u8], rest: &mut impl Iterator<Item = &'a [u8]>) -> Result<Numstat> {
    let mut parts = record.splitn(3, |&b| b == b'\t');
    let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { return Err(broke_off()) };
    let count = |b: &[u8]| std::str::from_utf8(b).ok()?.parse::<u32>().ok();
    let lines = match (count(added), count(removed)) {
        (Some(added), Some(removed)) => Some(LineCounts { added, removed }),
        _ => None,
    };
    if path.is_empty() {
        let mut name = || rest.next().filter(|name| !name.is_empty()).ok_or_else(broke_off);
        let (old, new) = (name()?, name()?);
        Ok(Numstat { lines, path: bytes_to_path(new), orig_path: Some(bytes_to_path(old)) })
    } else {
        Ok(Numstat { lines, path: bytes_to_path(path), orig_path: None })
    }
}

/// Puts numstat counts on the matching files.
pub(crate) fn join_counts(files: &mut [FileChange], numstat: Vec<Numstat>) {
    let by_path: HashMap<PathBuf, Option<LineCounts>> = numstat.into_iter().map(|n| (n.path, n.lines)).collect();
    for file in files {
        if let Some(lines) = by_path.get(&file.path) {
            file.lines = *lines;
            file.binary = lines.is_none();
        }
    }
}

/// The operation in progress, from the marker files in the git directory.
pub(crate) fn operation(git_dir: &Path) -> Option<Operation> {
    let exists = |name: &str| git_dir.join(name).exists();
    if exists("rebase-merge") || exists("rebase-apply") {
        Some(Operation::Rebase)
    } else if exists("MERGE_HEAD") {
        Some(Operation::Merge)
    } else if exists("CHERRY_PICK_HEAD") {
        Some(Operation::CherryPick)
    } else if exists("REVERT_HEAD") {
        Some(Operation::Revert)
    } else if exists("BISECT_LOG") {
        Some(Operation::Bisect)
    } else {
        None
    }
}

/// Options shared by every diff we parse or count: plain output whatever the
/// user's diff configuration, with renames found. A submodule is always one
/// `Subproject commit` line per side (`diff.submodule` set to `log` or
/// `diff` would print lines the parser drops, or the submodule's own files).
pub(crate) const DIFF_OPTIONS: &[&str] =
    &["--no-color", "--no-ext-diff", "--no-textconv", "--src-prefix=a/", "--dst-prefix=b/", "--no-relative", "--find-renames", "--submodule=short"];

/// The most bytes read of the list of changed files, and of each list of
/// line counts: about a million files, untracked ones too.
const MAX_STATUS: usize = 128 << 20;

/// How long a lookup may hold up a status that does without it: the base
/// branch, and whether there is a remote.
pub(crate) const HINT_TIMEOUT: Duration = Duration::from_secs(10);

impl Repo {
    /// The overview: HEAD, upstream with ahead/behind, base branch, last
    /// fetch time and the working tree in three groups with line counts.
    /// The git calls behind it run in parallel. A list that is too long, late
    /// or cut off is an error; only the base branch may be missing.
    pub fn status(&self) -> Result<Status> {
        let read = || self.read_at_most(MAX_STATUS);
        let (porcelain, staged, unstaged, base) = std::thread::scope(|s| {
            let staged = s.spawn(|| read().arg("diff").args(DIFF_OPTIONS).args(["--cached", "--numstat", "-z"]).run());
            let unstaged = s.spawn(|| read().arg("diff").args(DIFF_OPTIONS).args(["--numstat", "-z"]).run());
            let base = s.spawn(|| self.base_branch(self.read_timeout.min(HINT_TIMEOUT)));
            (self.porcelain(), staged.join(), unstaged.join(), base.join())
        });
        let joined = |r: std::thread::Result<Result<Vec<u8>>>| r.unwrap_or_else(|_| Err(Error::Other("A git reader thread panicked".into())));
        let mut p = porcelain?;
        join_counts(&mut p.staged, parse_numstat(&joined(staged)?)?);
        join_counts(&mut p.unstaged, parse_numstat(&joined(unstaged)?)?);
        let base = base.ok().and_then(Result::ok).flatten().map(|b| b.name);
        let last_fetch = std::fs::metadata(self.git_dir().join("FETCH_HEAD")).and_then(|m| m.modified()).ok();
        Ok(Status {
            head: p.head,
            upstream: p.upstream,
            base,
            last_fetch,
            operation: operation(self.git_dir()),
            staged: p.staged,
            unstaged: p.unstaged,
            untracked: p.untracked,
        })
    }

    /// What changed in the working tree, without line counts.
    pub(crate) fn porcelain(&self) -> Result<Porcelain> {
        let out = self.read_at_most(MAX_STATUS).args(["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--find-renames"]).run()?;
        parse_porcelain(&out)
    }

    /// Stages files (`git add`), including deletions.
    pub fn stage(&self, paths: &[&Path]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write().args(["add", "--"]).args(paths).run().map(drop)
    }

    /// Unstages files, keeping their changes in the working tree. Works
    /// before the first commit too. Pass both paths of a rename
    /// ([`FileChange::paths`]) to unstage it as a whole.
    pub fn unstage(&self, paths: &[&Path]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write().args(["reset", "--quiet", "--"]).args(paths).run().map(drop)
    }

    /// Stages everything: changes, deletions and untracked files (`git add -A`).
    pub fn stage_all(&self) -> Result<()> {
        self.write().args(["add", "--all"]).run().map(drop)
    }

    /// Commits the staged changes with `message` (any number of lines; passed
    /// on stdin, so no quoting is involved) and returns the new commit's SHA.
    /// Hooks run as usual. Lines starting with `#` are kept.
    pub fn commit(&self, message: &str) -> Result<String> {
        if message.trim().is_empty() {
            return Err(Error::Other("The commit message is empty".into()));
        }
        let _turn = turns::commit(self.git_dir());
        self.write()
            .args(["commit", "--quiet", "--cleanup=whitespace", "--file=-"])
            .stdin(message.as_bytes().to_vec())
            .run()?;
        let sha = self.read().args(["rev-parse", "--verify", "HEAD"]).run()?;
        Ok(String::from_utf8_lossy(line(&sha)).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn porcelain_branch_and_groups() {
        let out = b"# branch.oid 1111111111111111111111111111111111111111\0# branch.head feat/x\0# branch.upstream origin/feat/x\0# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb crates/a b.rs\0\
1 .M N... 100644 100644 100644 aaa aaa view.rs\0\
1 .M SCM. 160000 160000 160000 aaa aaa lib\0\
1 MM N... 100644 100644 100644 aaa bbb both.rs\0\
1 A. N... 000000 100644 100644 000 bbb new.rs\0\
1 .D N... 100644 100644 000000 aaa aaa gone.rs\0\
2 R. N... 100644 100644 100644 aaa aaa R100 to.rs\0from.rs\0\
u UU N... 100644 100644 100644 100644 a b c conflict.rs\0\
? docs/new file.md\0\
! target/x\0";
        let st = parse_porcelain(out).unwrap();
        assert_eq!(st.head, Head::Branch { name: "feat/x".into(), sha: Some("1".repeat(40)) });
        assert_eq!(st.head.short_sha(), Some("1111111"));
        assert_eq!(st.upstream, Some(Upstream { name: "origin/feat/x".into(), ahead: 2, behind: 1, gone: false }));
        let summary = |files: &[FileChange]| files.iter().map(|f| (f.status.letter(), f.path.clone(), f.orig_path.clone())).collect::<Vec<_>>();
        assert_eq!(
            summary(&st.staged),
            [('M', p("crates/a b.rs"), None), ('M', p("both.rs"), None), ('A', p("new.rs"), None), ('R', p("to.rs"), Some(p("from.rs")))]
        );
        assert_eq!(summary(&st.unstaged), [('M', p("view.rs"), None), ('M', p("lib"), None), ('M', p("both.rs"), None), ('D', p("gone.rs"), None), ('U', p("conflict.rs"), None)]);
        assert!(st.unstaged[4].conflicted && !st.unstaged[0].conflicted);
        assert!(st.unstaged[1].submodule && !st.unstaged[0].submodule);
        assert_eq!(summary(&st.untracked), [('?', p("docs/new file.md"), None)]);
    }

    #[test]
    fn porcelain_unborn_detached_and_gone() {
        let st = parse_porcelain(b"# branch.oid (initial)\0# branch.head main\0").unwrap();
        assert_eq!(st.head, Head::Branch { name: "main".into(), sha: None });
        assert_eq!(st.upstream, None);

        let st = parse_porcelain(b"# branch.oid abcdef0123456789abcdef0123456789abcdef01\0# branch.head (detached)\0").unwrap();
        assert_eq!(st.head, Head::Detached { sha: "abcdef0123456789abcdef0123456789abcdef01".into() });
        assert_eq!(st.head.short_sha(), Some("abcdef0"));

        let st = parse_porcelain(b"# branch.oid abc\0# branch.head topic\0# branch.upstream origin/topic\0").unwrap();
        assert_eq!(st.upstream, Some(Upstream { name: "origin/topic".into(), ahead: 0, behind: 0, gone: true }));
    }

    #[test]
    fn porcelain_keeps_odd_names_exact() {
        use std::os::unix::ffi::OsStrExt;
        let st = parse_porcelain(b"# branch.oid (initial)\0# branch.head main\0? line\nbreak\0? bad\xff name\0? \"quoted\"\0").unwrap();
        let names: Vec<&[u8]> = st.untracked.iter().map(|f| f.path.as_os_str().as_bytes()).collect();
        assert_eq!(names, [&b"line\nbreak"[..], b"bad\xff name", b"\"quoted\""]);
        assert_eq!(st.untracked[1].display_path(), "bad\u{FFFD} name");
    }

    #[test]
    fn numstat_records() {
        let out = b"38\t6\tsrc/rank.rs\0-\t-\timage.png\0" as &[u8];
        let rename = b"1\t2\t\0old name.rs\0new name.rs\0";
        let all = [out, rename].concat();
        assert_eq!(
            parse_numstat(&all).unwrap(),
            [
                Numstat { lines: Some(LineCounts { added: 38, removed: 6 }), path: p("src/rank.rs"), orig_path: None },
                Numstat { lines: None, path: p("image.png"), orig_path: None },
                Numstat { lines: Some(LineCounts { added: 1, removed: 2 }), path: p("new name.rs"), orig_path: Some(p("old name.rs")) },
            ]
        );
        assert_eq!(parse_numstat(b""), Ok(Vec::new()));
    }

    #[test]
    fn counts_join_by_new_path() {
        let mut files = vec![change(b"a.rs", None, FileStatus::Modified), change(b"b.png", None, FileStatus::Added), change(b"c", None, FileStatus::Modified)];
        join_counts(&mut files, parse_numstat(b"3\t1\ta.rs\0-\t-\tb.png\0").unwrap());
        assert_eq!(files[0].lines, Some(LineCounts { added: 3, removed: 1 }));
        assert!(!files[0].binary);
        assert_eq!(files[1].lines, None);
        assert!(files[1].binary);
        assert!(!files[2].binary && files[2].lines.is_none());
    }
}
