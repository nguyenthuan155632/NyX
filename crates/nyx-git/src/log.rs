//! Commits: the log, paged and filtered, with the refs that point at each
//! commit; a commit's detail; branches and tags made at a commit.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};

use crate::diff::{Diff, DiffLimits, mark_cut, parse_diff};
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{Output, broke_off, bytes_to_path, check_rev, line, records, rows};
use crate::status::{DIFF_OPTIONS, FileChange, FileStatus, join_counts, numstat_record};

/// What kind of ref a label names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum RefKind {
    /// `HEAD`: the commit that is checked out.
    Head,
    /// A local branch.
    Branch,
    /// A remote-tracking branch, such as `origin/main`.
    RemoteBranch,
    /// A tag.
    Tag,
}

/// A ref pointing at a commit, as a chip in the log.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefLabel {
    /// What it is.
    pub kind: RefKind,
    /// Its short name: `HEAD`, `main`, `origin/main`, `v0.14.2`.
    pub name: String,
    /// For a branch: it is the checked-out branch.
    pub current: bool,
}

/// One commit of the log.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Commit {
    /// The full SHA, ready to copy.
    pub sha: String,
    /// The abbreviated SHA git chose (unique in this repository).
    pub short_sha: String,
    /// Parents' full SHAs; none for a root commit, two or more for a merge.
    pub parents: Vec<String>,
    /// The first line of the message.
    pub subject: String,
    /// The rest of the message, without trailing blank lines.
    pub body: String,
    /// Author's name (after `.mailmap`).
    pub author_name: String,
    /// Author's email (after `.mailmap`).
    pub author_email: String,
    /// When it was authored, in seconds since the Unix epoch.
    pub author_time: i64,
    /// Refs pointing at it: HEAD first, then local branches (the current
    /// one first), remote branches and tags, each by name.
    pub refs: Vec<RefLabel>,
}

impl Commit {
    /// A merge commit (more than one parent).
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }

    /// The panel's text filter: `query` appears in the message or the
    /// author's name or email (ignoring case), or is the start of the SHA.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        let q = query.to_lowercase();
        if q.chars().all(|c| c.is_ascii_hexdigit()) && self.sha.starts_with(&q) {
            return true;
        }
        [&self.subject, &self.body, &self.author_name, &self.author_email].iter().any(|field| field.to_lowercase().contains(&q))
    }
}

/// Which commits the log walks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LogScope {
    /// History of HEAD (the current branch).
    #[default]
    Head,
    /// Every local branch, remote branch and tag, and HEAD (stashes and
    /// notes are left out).
    All,
    /// History of one revision: a branch, tag or SHA.
    Rev(String),
}

/// A page of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogQuery {
    /// Which history.
    pub scope: LogScope,
    /// Commits to leave out at the start (after any filter is applied).
    pub skip: usize,
    /// Start after this commit instead: the page begins with the commit that
    /// follows it in the log. An unknown SHA gives an empty page.
    pub after: Option<String>,
    /// Most commits to return.
    pub limit: usize,
    /// Text filter, see [`Commit::matches`].
    pub filter: Option<String>,
}

impl Default for LogQuery {
    fn default() -> Self {
        LogQuery { scope: LogScope::Head, skip: 0, after: None, limit: 200, filter: None }
    }
}

/// A commit with what the detail view shows.
#[derive(Clone, Debug, PartialEq)]
pub struct CommitDetail {
    /// The commit.
    pub commit: Commit,
    /// Files changed, with line counts, compared with the first parent (with
    /// nothing for a root commit).
    pub files: Vec<FileChange>,
    /// The diff, compared the same way.
    pub diff: Diff,
}

/// `git log` format: fields separated by NUL, each record ending in NUL;
/// tformat adds a newline between records.
const FORMAT: &str = "--format=tformat:%H%x00%h%x00%P%x00%aN%x00%aE%x00%at%x00%s%x00%b%x00";
const FIELDS: usize = 8;

/// The most bytes of one commit in the log. Messages of a few hundred
/// kilobytes exist, so this leaves much room.
const MAX_COMMIT: usize = 16 << 20;
/// The most bytes of a page. The panel asks for 20,000 commits at most, so
/// they can have 6 kilobytes each; a usual one has less than one.
const MAX_PAGE: usize = 128 << 20;
/// The most bytes read of all refs, some 100 for each.
const MAX_REFS: usize = 64 << 20;

/// Builds a commit from its eight format fields.
fn commit_from<F: AsRef<[u8]>>(fields: &[F]) -> Option<Commit> {
    let text = |i: usize| String::from_utf8_lossy(fields[i].as_ref()).into_owned();
    // After the newline that ends the record before.
    let sha = text(0).trim().to_string();
    if sha.is_empty() {
        return None;
    }
    Some(Commit {
        sha,
        short_sha: text(1),
        parents: text(2).split_whitespace().map(String::from).collect(),
        author_name: text(3),
        author_email: text(4),
        author_time: text(5).trim().parse().unwrap_or(0),
        subject: text(6),
        body: text(7).trim_end().to_string(),
        refs: Vec::new(),
    })
}

/// Parses log output made with [`FORMAT`]; an error when it broke off.
pub(crate) fn parse_log(bytes: &[u8]) -> Result<Vec<Commit>> {
    Ok(rows(bytes, FIELDS)?.iter().filter_map(|fields| commit_from(fields)).collect())
}

/// Refs by the commit they point at.
pub(crate) type RefMap = HashMap<String, Vec<RefLabel>>;

/// Parses `for-each-ref` output made with
/// `%(objectname)%00%(*objectname)%00%(refname)%00%(symref)%00` (annotated
/// tags are filed under the commit they point at; symbolic refs such as
/// `origin/HEAD` are skipped) and adds HEAD. An error when it broke off.
pub(crate) fn parse_refs(bytes: &[u8], head: Option<&str>, head_branch: Option<&str>) -> Result<RefMap> {
    let mut map: RefMap = HashMap::new();
    for rec in rows(bytes, 4)? {
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let (oid, peeled, name, symref) = (text(rec[0]), text(rec[1]), text(rec[2]), rec[3]);
        if !symref.is_empty() {
            continue;
        }
        let (kind, short) = if let Some(s) = name.strip_prefix("refs/heads/") {
            (RefKind::Branch, s)
        } else if let Some(s) = name.strip_prefix("refs/remotes/") {
            (RefKind::RemoteBranch, s)
        } else if let Some(s) = name.strip_prefix("refs/tags/") {
            (RefKind::Tag, s)
        } else {
            continue;
        };
        let target = if peeled.is_empty() { oid } else { peeled };
        let current = kind == RefKind::Branch && head_branch == Some(short);
        map.entry(target).or_default().push(RefLabel { kind, name: short.to_string(), current });
    }
    if let Some(head) = head {
        map.entry(head.to_string()).or_default().push(RefLabel { kind: RefKind::Head, name: "HEAD".into(), current: false });
    }
    for labels in map.values_mut() {
        labels.sort_by(|a, b| (a.kind, !a.current, &a.name).cmp(&(b.kind, !b.current, &b.name)));
    }
    Ok(map)
}

/// Parses `--raw --numstat -z` output of one commit into its files: raw
/// records (`:modes shas status NUL path [NUL path]`) give the status, the
/// numstat records that follow give the line counts. An error when any part
/// is missing.
pub(crate) fn parse_raw_numstat(bytes: &[u8]) -> Result<Vec<FileChange>> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut parts = records(bytes)?;
    let mut counts = Vec::new();
    while let Some(part) = parts.next() {
        if part.is_empty() {
            continue;
        }
        if let Some(meta) = part.strip_prefix(b":") {
            let status = meta.rsplit(|&b| b == b' ').next().unwrap_or_default();
            let letter = status.first().copied().unwrap_or(b'M');
            let two = matches!(letter, b'R' | b'C');
            let mut name = || parts.next().filter(|name| !name.is_empty()).ok_or_else(broke_off);
            let first = name()?;
            let (orig, path) = if two { (Some(first), name()?) } else { (None, first) };
            let status = FileStatus::from_letter(letter).unwrap_or(FileStatus::Modified);
            files.push(FileChange {
                path: bytes_to_path(path),
                orig_path: orig.map(bytes_to_path),
                status,
                lines: None,
                binary: false,
                conflicted: status == FileStatus::Unmerged,
                submodule: false,
            });
        } else {
            counts.push(numstat_record(part, &mut parts)?);
        }
    }
    // Both lists come in the same order, so the counts of a file are at its
    // place. Should they not be, they are looked up by path.
    if files.iter().map(|f| &f.path).eq(counts.iter().map(|n| &n.path)) {
        for (f, n) in files.iter_mut().zip(counts) {
            f.lines = n.lines;
            f.binary = n.lines.is_none();
        }
    } else {
        join_counts(&mut files, counts);
    }
    Ok(files)
}

impl Repo {
    /// Refs by commit, and HEAD.
    pub(crate) fn ref_map(&self) -> Result<RefMap> {
        let git = || self.read_at_most(MAX_REFS);
        let (refs, head, branch) = std::thread::scope(|s| {
            let head = s.spawn(|| git().args(["rev-parse", "--quiet", "--verify", "HEAD"]).output());
            let branch = s.spawn(|| git().args(["symbolic-ref", "--quiet", "--short", "HEAD"]).output());
            let refs = git()
                .args(["for-each-ref", "--format=%(objectname)%00%(*objectname)%00%(refname)%00%(symref)%00", "refs/heads", "refs/remotes", "refs/tags"])
                .run();
            (refs, head.join(), branch.join())
        });
        // An error is not taken for a repository without a commit: its log
        // would be empty. Where the branch is damaged, `rev-parse` says no
        // more than that there is no commit, and `symbolic-ref` fails.
        let text = |r: std::thread::Result<Result<Output>>| r.map_err(|_| Error::Other("A git reader thread panicked".into()))??.line_if_any();
        let (refs, head, branch) = (refs?, text(head)?, text(branch)?);
        parse_refs(&refs, head.as_deref(), branch.as_deref())
    }

    /// A page of the log in topological order (children before parents,
    /// like `git log --graph`), with refs on each commit. Feed the pages to
    /// one [`Graph`](crate::Graph) in order. With a filter, the graph of the
    /// matching commits has gaps; the panel may hide it then. Empty before
    /// the first commit. A page with fewer commits than asked for is the
    /// last one; a log that broke off, took too long or has too much in it is
    /// an error.
    pub fn log(&self, query: &LogQuery) -> Result<Vec<Commit>> {
        let mut revs: Vec<String> = match &query.scope {
            LogScope::Head => vec!["HEAD".into()],
            LogScope::All => ["--branches", "--remotes", "--tags", "HEAD"].map(String::from).to_vec(),
            LogScope::Rev(rev) => {
                check_rev(rev)?;
                vec![rev.clone()]
            }
        };
        if let Some(after) = &query.after {
            check_rev(after)?;
        }
        let refs = self.ref_map()?;
        let unborn = !refs.values().flatten().any(|r| r.kind == RefKind::Head);
        if unborn {
            match query.scope {
                LogScope::Head => return Ok(Vec::new()),
                // HEAD has no commit yet; other branches may.
                LogScope::All => revs.retain(|r| r != "HEAD"),
                LogScope::Rev(_) => {}
            }
        }
        let filter = query.filter.as_deref().map(str::trim).filter(|f| !f.is_empty());
        let mut git = self.read().args(["log", "--no-color", "--no-show-signature", "--topo-order", "--encoding=UTF-8", FORMAT]);
        if filter.is_none() && query.after.is_none() {
            // Without a filter git can skip and stop by itself.
            git = git.arg(format!("--skip={}", query.skip)).arg(format!("--max-count={}", query.limit));
        }
        let mut stream = git.args(&revs).arg("--").stream(self.read_timeout)?;

        let mut out = Vec::new();
        let mut skip = if filter.is_none() && query.after.is_none() { 0 } else { query.skip };
        let mut waiting_for = query.after.as_deref();
        let mut reader = BufReader::new(&mut stream);
        let mut fields: Vec<Vec<u8>> = Vec::with_capacity(FIELDS);
        // Bytes of the commit being read, and of those in `out`.
        let (mut size, mut page) = (0, 0);
        let mut whole = true;
        let mut done = query.limit == 0;
        while !done {
            let mut field = Vec::new();
            let room = MAX_COMMIT - size;
            // With its NUL, a field may have one byte more.
            if let Err(e) = reader.by_ref().take(room as u64 + 1).read_until(0, &mut field) {
                return Err(Error::Other(format!("Could not read git log: {e}")));
            }
            if field.last() == Some(&0) {
                field.pop();
            } else if field.len() > room {
                return Err(Error::Other(format!("The log has a commit of more than {} MB", MAX_COMMIT >> 20)));
            } else {
                // The end, with the newline after the last record.
                whole = fields.is_empty() && matches!(field.as_slice(), b"" | b"\n");
                break;
            }
            size += field.len();
            fields.push(field);
            if fields.len() < FIELDS {
                continue;
            }
            let commit = commit_from(&fields);
            let size = std::mem::take(&mut size);
            fields.clear();
            let Some(mut commit) = commit else { continue };
            if let Some(after) = waiting_for {
                if commit.sha.starts_with(after) {
                    waiting_for = None;
                }
                continue;
            }
            if !filter.is_none_or(|f| commit.matches(f)) {
                continue;
            }
            if skip > 0 {
                skip -= 1;
                continue;
            }
            page += size;
            if page > MAX_PAGE {
                return Err(Error::Other(format!("This part of the log has more than {} MB", MAX_PAGE >> 20)));
            }
            commit.refs = refs.get(&commit.sha).cloned().unwrap_or_default();
            out.push(commit);
            done = out.len() >= query.limit;
        }
        drop(reader);
        if !done {
            stream.finish()?;
            if !whole {
                return Err(Error::Other("Git log broke off within a commit".into()));
            }
        }
        Ok(out)
    }

    /// A `git log` whose output [`parse_log`] reads, without its revisions.
    pub(crate) fn log_format(&self) -> crate::run::Git {
        self.read_at_most(MAX_PAGE).args(["log", "--no-color", "--no-show-signature", "--encoding=UTF-8", FORMAT])
    }

    /// The commits on `rev` that are not on `not`, newest first, at most
    /// `limit`; refs are left empty.
    pub(crate) fn commits_between(&self, rev: &str, not: &str, limit: usize) -> Result<Vec<Commit>> {
        let out = self
            .read()
            .args(["log", "--no-color", "--no-show-signature", "--encoding=UTF-8", FORMAT])
            .arg(format!("--max-count={limit}"))
            .args([rev, &format!("^{not}"), "--"])
            .run()?;
        parse_log(&out)
    }

    /// One commit with its refs.
    pub fn find_commit(&self, rev: &str) -> Result<Commit> {
        check_rev(rev)?;
        let (out, refs) = std::thread::scope(|s| {
            let refs = s.spawn(|| self.ref_map());
            let out = self.read().args(["log", "--no-color", "--no-show-signature", "--encoding=UTF-8", "--max-count=1", FORMAT, rev, "--"]).run();
            (out, refs.join())
        });
        let mut commit = parse_log(&out?)?.into_iter().next().ok_or_else(|| Error::Other(format!("No commit {rev}")))?;
        if let Ok(Ok(refs)) = refs {
            commit.refs = refs.get(&commit.sha).cloned().unwrap_or_default();
        }
        Ok(commit)
    }

    /// Files a commit changed, with status and line counts, compared with its
    /// first parent (a merge shows what it brought in; a root commit shows
    /// every file as added).
    pub fn commit_files(&self, sha: &str) -> Result<Vec<FileChange>> {
        check_rev(sha)?;
        let out = self
            .read()
            .args(["-c", "log.showRoot=true", "show", "--format=", "--no-show-signature", "--diff-merges=first-parent"])
            .args(DIFF_OPTIONS)
            .args(["--raw", "--numstat", "-z", sha, "--"])
            .run()?;
        parse_raw_numstat(&out)
    }

    /// The diff of a commit against its first parent (everything added for a
    /// root commit).
    pub fn commit_diff(&self, sha: &str, limits: DiffLimits) -> Result<Diff> {
        check_rev(sha)?;
        let out = self
            .read()
            .args(["-c", "log.showRoot=true", "show", "--format=", "--no-show-signature", "--diff-merges=first-parent", "--patch"])
            .args(DIFF_OPTIONS)
            .args([sha, "--"])
            .max_stdout(limits.max_bytes)
            .output()?;
        out.ok()?;
        let mut diff = parse_diff(&out.stdout, limits);
        mark_cut(&mut diff, out.truncated);
        Ok(diff)
    }

    /// Everything the commit detail view shows; the git calls run in parallel.
    pub fn commit_detail(&self, sha: &str, limits: DiffLimits) -> Result<CommitDetail> {
        let (commit, files, diff) = std::thread::scope(|s| {
            let files = s.spawn(|| self.commit_files(sha));
            let diff = s.spawn(|| self.commit_diff(sha, limits));
            (self.find_commit(sha), files.join(), diff.join())
        });
        let panicked = || Error::Other("A git reader thread panicked".into());
        Ok(CommitDetail { commit: commit?, files: files.map_err(|_| panicked())??, diff: diff.map_err(|_| panicked())?? })
    }

    /// The full SHA of a revision.
    pub fn resolve(&self, rev: &str) -> Result<String> {
        check_rev(rev)?;
        let out = self.read().args(["rev-parse", "--verify", "--end-of-options", &format!("{rev}^{{commit}}")]).run()?;
        Ok(String::from_utf8_lossy(line(&out)).into_owned())
    }

    /// Creates a tag at a commit: annotated when `message` is given, else
    /// lightweight.
    pub fn create_tag(&self, name: &str, at: &str, message: Option<&str>) -> Result<()> {
        check_rev(at)?;
        self.check_tag_name(name)?;
        match message {
            Some(m) => self.write().args(["tag", "--annotate", "--cleanup=whitespace", "--file=-", name, at]).stdin(m.as_bytes().to_vec()).run(),
            None => self.write().args(["tag", name, at]).run(),
        }
        .map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn log_records() {
        let out = format!(
            "{SHA_B}\0bbbbbbb\0{SHA_A}\0Zoë Ångström\0zoe@example.com\01700000000\0Add history store\0Longer text.\n\nTrailer: x\n\n\0\n\
             {SHA_A}\0aaaaaaa\0\0you\0you@example.com\01690000000\0Root\0\0\n"
        );
        let commits = parse_log(out.as_bytes()).unwrap();
        assert_eq!(commits.len(), 2);
        let c = &commits[0];
        assert_eq!((c.sha.as_str(), c.short_sha.as_str()), (SHA_B, "bbbbbbb"));
        assert_eq!(c.parents, [SHA_A]);
        assert_eq!((c.author_name.as_str(), c.author_email.as_str(), c.author_time), ("Zoë Ångström", "zoe@example.com", 1_700_000_000));
        assert_eq!(c.subject, "Add history store");
        assert_eq!(c.body, "Longer text.\n\nTrailer: x");
        assert!(!c.is_merge());
        assert!(commits[1].parents.is_empty());
        assert_eq!(commits[1].body, "");
    }

    #[test]
    fn filter_matches_message_author_and_sha() {
        let c = Commit {
            sha: SHA_B.into(),
            short_sha: "bbbbbbb".into(),
            parents: vec![],
            subject: "Clamp scrollback".into(),
            body: "To 100k lines".into(),
            author_name: "Priya Natarajan".into(),
            author_email: "priya@example.com".into(),
            author_time: 0,
            refs: vec![],
        };
        for q in ["scroll", "CLAMP", "100K", "priya", "natarajan", "example.com", "bbbb", "  bbbbbbb ", ""] {
            assert!(c.matches(q), "{q:?}");
        }
        for q in ["zoë", "bbbbc", "aaaa"] {
            assert!(!c.matches(q), "{q:?}");
        }
    }

    #[test]
    fn refs_by_commit() {
        let out = format!(
            "{SHA_A}\0\0refs/heads/main\0\0\n{SHA_A}\0\0refs/remotes/origin/main\0\0\n{SHA_A}\0\0refs/remotes/origin/HEAD\0refs/remotes/origin/main\0\n\
             {SHA_B}\0{SHA_A}\0refs/tags/v1.0\0\0\n{SHA_A}\0\0refs/heads/feat\0\0\n{SHA_A}\0\0refs/tags/light\0\0\n"
        );
        let map = parse_refs(out.as_bytes(), Some(SHA_A), Some("main")).unwrap();
        let labels: Vec<(RefKind, &str, bool)> = map[SHA_A].iter().map(|r| (r.kind, r.name.as_str(), r.current)).collect();
        assert_eq!(
            labels,
            [
                (RefKind::Head, "HEAD", false),
                (RefKind::Branch, "main", true),
                (RefKind::Branch, "feat", false),
                (RefKind::RemoteBranch, "origin/main", false),
                (RefKind::Tag, "light", false),
                (RefKind::Tag, "v1.0", false),
            ]
        );
        // The annotated tag object itself has no entry.
        assert!(!map.contains_key(SHA_B));
    }

    #[test]
    fn raw_and_numstat_together() {
        let out = b":100644 100644 1111111 2222222 M\0src/a.rs\0:000000 100644 0000000 3333333 A\0img.png\0:100644 100644 4444444 4444444 R100\0old dir/x.rs\0new dir/x.rs\0\
3\t1\tsrc/a.rs\0-\t-\timg.png\0\
0\t0\t\0old dir/x.rs\0new dir/x.rs\0";
        let files = parse_raw_numstat(out).unwrap();
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(files.len(), 3);
        assert_eq!((files[0].status, &files[0].path, files[0].lines.map(|l| (l.added, l.removed))), (FileStatus::Modified, &p("src/a.rs"), Some((3, 1))));
        assert_eq!((files[1].status, files[1].binary, files[1].lines), (FileStatus::Added, true, None));
        assert_eq!((files[2].status, &files[2].path, files[2].orig_path.as_ref()), (FileStatus::Renamed, &p("new dir/x.rs"), Some(&p("old dir/x.rs"))));
        assert_eq!(files[2].lines.map(|l| (l.added, l.removed)), Some((0, 0)));
    }

    /// A commit of a whole folder of packages: with a search of all files for
    /// each count, this took seconds.
    #[test]
    fn counts_of_a_huge_commit() {
        const FILES: usize = 50_000;
        let name = |i: usize| format!("lib/site-packages/pkg/module_{i:05}.py");
        let raw: String = (0..FILES).map(|i| format!(":000000 100644 0000000 1111111 A\0{}\0", name(i))).collect();
        let count = |i: usize| format!("{i}\t0\t{}\0", name(i));
        let in_order: String = (0..FILES).map(count).collect();
        let turned_round: String = (0..FILES).rev().map(count).collect();
        for counts in [in_order, turned_round] {
            let start = std::time::Instant::now();
            let files = parse_raw_numstat(format!("{raw}{counts}").as_bytes()).unwrap();
            let took = start.elapsed();
            assert_eq!(files.len(), FILES);
            for (i, f) in files.iter().enumerate() {
                assert_eq!(f.lines.map(|l| (l.added, l.removed)), Some((i as u32, 0)), "{:?}", f.path);
            }
            assert!(took.as_secs() < 2, "{took:?}");
        }
    }
}
