//! The diff model shared by the working tree, commits and (later) pull
//! requests: files → hunks → lines, with word-level changes on paired lines,
//! and a parser for unified diff text.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::repo::Repo;
use crate::run::bytes_to_path;
use crate::status::{DIFF_OPTIONS, FileChange, FileStatus, Group};
use crate::words;

/// How much of a diff is kept. Past either limit the diff is cut and marked
/// [`truncated`](Diff::truncated), so the panel can say so instead of
/// showing a partial file as if it were whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffLimits {
    /// Most diff lines kept over all files.
    pub max_lines: usize,
    /// Most bytes of diff text read from git.
    pub max_bytes: usize,
}

impl Default for DiffLimits {
    fn default() -> Self {
        DiffLimits { max_lines: 20_000, max_bytes: 8 << 20 }
    }
}

/// A parsed diff: one entry per file.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Diff {
    /// The files, in git's order.
    pub files: Vec<FileDiff>,
    /// Some lines (or files) were left out because of [`DiffLimits`].
    pub truncated: bool,
}

/// One file's part of a diff.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FileDiff {
    /// The path before the change; `None` for an added file, or when the
    /// diff text names no files (a bare list of hunks).
    pub old_path: Option<PathBuf>,
    /// The path after the change; `None` for a deleted file, or when the
    /// diff text names no files.
    pub new_path: Option<PathBuf>,
    /// How the file changed: added, deleted, modified, renamed or copied.
    pub status: FileStatus,
    /// The file mode before (`0o100644`, `0o100755`, `0o120000` for a
    /// symlink), when the diff says.
    pub old_mode: Option<u32>,
    /// The file mode after, when the diff says.
    pub new_mode: Option<u32>,
    /// Similarity of a rename or copy, in percent.
    pub similarity: Option<u8>,
    /// Git found the content binary; there are no hunks.
    pub binary: bool,
    /// The changed regions.
    pub hunks: Vec<Hunk>,
    /// Added lines in this file (counted over everything parsed, including
    /// hunks dropped by the limits).
    pub added: u32,
    /// Removed lines in this file, counted the same way.
    pub removed: u32,
    /// Some of this file's hunks or lines were left out.
    pub truncated: bool,
}

impl FileDiff {
    fn new() -> Self {
        FileDiff {
            old_path: None,
            new_path: None,
            status: FileStatus::Modified,
            old_mode: None,
            new_mode: None,
            similarity: None,
            binary: false,
            hunks: Vec::new(),
            added: 0,
            removed: 0,
            truncated: false,
        }
    }

    /// The path to show: the new path, or the old one for a deletion.
    pub fn path(&self) -> Option<&Path> {
        self.new_path.as_deref().or(self.old_path.as_deref())
    }

    /// The file mode changed (for example it became executable).
    pub fn mode_changed(&self) -> bool {
        matches!((self.old_mode, self.new_mode), (Some(a), Some(b)) if a != b)
    }
}

/// A changed region of a file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hunk {
    /// The whole header line, such as `@@ -12,9 +12,15 @@ impl Ranker {`.
    pub header: String,
    /// First line of the region in the old file (1-based; 0 for an empty file).
    pub old_start: u32,
    /// Lines of the old file in the region.
    pub old_count: u32,
    /// First line of the region in the new file.
    pub new_start: u32,
    /// Lines of the new file in the region.
    pub new_count: u32,
    /// The lines.
    pub lines: Vec<DiffLine>,
}

/// What a diff line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LineKind {
    /// Unchanged, shown for context.
    Context,
    /// Only in the new file.
    Added,
    /// Only in the old file.
    Removed,
}

/// One line of a hunk.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DiffLine {
    /// Context, added or removed.
    pub kind: LineKind,
    /// Line number in the old file (context and removed lines).
    pub old_line: Option<u32>,
    /// Line number in the new file (context and added lines).
    pub new_line: Option<u32>,
    /// The text without the `+`/`-`/space marker and without the newline.
    pub text: String,
    /// Byte ranges of `text` that differ from the line it was paired with
    /// (a removed line and the added line that replaced it). Empty for
    /// unpaired lines and for pairs that share nothing.
    pub changes: Vec<Range<usize>>,
    /// The line has no newline at its end ("\ No newline at end of file").
    pub no_newline: bool,
}

/// A row of a side-by-side view: indices into [`Hunk::lines`] for the left
/// (old) and right (new) column. A context line fills both; a removed line
/// and the added line paired with it share a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitRow {
    /// The line in the old column.
    pub left: Option<usize>,
    /// The line in the new column.
    pub right: Option<usize>,
}

/// Pairs removed and added lines: in each run of removed lines followed by
/// added lines, the i-th removed line goes with the i-th added line.
/// Calls `pair(removed, added)` for each pair and returns the rows.
fn pair_lines(lines: &[DiffLine], mut pair: impl FnMut(usize, usize)) -> Vec<SplitRow> {
    let mut rows = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        match lines[i].kind {
            LineKind::Context => {
                rows.push(SplitRow { left: Some(i), right: Some(i) });
                i += 1;
            }
            LineKind::Added => {
                rows.push(SplitRow { left: None, right: Some(i) });
                i += 1;
            }
            LineKind::Removed => {
                let removed_start = i;
                while i < lines.len() && lines[i].kind == LineKind::Removed {
                    i += 1;
                }
                let added_start = i;
                while i < lines.len() && lines[i].kind == LineKind::Added {
                    i += 1;
                }
                let (removed, added) = (added_start - removed_start, i - added_start);
                for k in 0..removed.max(added) {
                    let left = (k < removed).then_some(removed_start + k);
                    let right = (k < added).then_some(added_start + k);
                    if let (Some(l), Some(r)) = (left, right) {
                        pair(l, r);
                    }
                    rows.push(SplitRow { left, right });
                }
            }
        }
    }
    rows
}

/// The rows of a side-by-side view of `hunk`, pairing lines the same way the
/// word-level changes were computed.
pub fn split_rows(hunk: &Hunk) -> Vec<SplitRow> {
    pair_lines(&hunk.lines, |_, _| {})
}

/// Fills in the word-level changes of a finished hunk.
fn mark_words(hunk: &mut Hunk) {
    let mut pairs = Vec::new();
    pair_lines(&hunk.lines, |l, r| pairs.push((l, r)));
    for (l, r) in pairs {
        let (old, new) = words::changes(&hunk.lines[l].text, &hunk.lines[r].text);
        hunk.lines[l].changes = old;
        hunk.lines[r].changes = new;
    }
}

/// Decodes a path as git prints it in diff headers: either raw, or in double
/// quotes with C escapes when it holds special characters.
fn unquote(raw: &[u8]) -> Vec<u8> {
    let Some(inner) = raw.strip_prefix(b"\"").and_then(|r| r.strip_suffix(b"\"")) else {
        return raw.to_vec();
    };
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        let b = inner[i];
        i += 1;
        if b != b'\\' || i == inner.len() {
            out.push(b);
            continue;
        }
        let e = inner[i];
        i += 1;
        out.push(match e {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'a' => 0x07,
            b'b' => 0x08,
            b'f' => 0x0c,
            b'v' => 0x0b,
            b'0'..=b'7' => {
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    if i < inner.len() && (b'0'..=b'7').contains(&inner[i]) {
                        v = v * 8 + u32::from(inner[i] - b'0');
                        i += 1;
                    }
                }
                v as u8
            }
            other => other,
        });
    }
    out
}

/// Takes one possibly quoted name off the front of `s`; returns it and the
/// rest after the separating space.
fn take_name(s: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    if s.first() == Some(&b'"') {
        let mut i = 1;
        while i < s.len() {
            match s[i] {
                b'\\' => i += 2,
                b'"' => break,
                _ => i += 1,
            }
        }
        let end = (i + 1).min(s.len());
        let rest = s.get(end..).unwrap_or(&[]);
        return Some((unquote(&s[..end]), rest.strip_prefix(b" ").unwrap_or(rest)));
    }
    None
}

/// A path from a `---`/`+++`/`rename from` line: `None` for `/dev/null`,
/// prefix stripped when `prefix` is given.
fn header_path(raw: &[u8], prefix: Option<&[u8]>) -> Option<PathBuf> {
    let name = if raw.first() == Some(&b'"') {
        unquote(raw)
    } else {
        // Git ends the name with a tab when it contains a space; other diff
        // tools put a timestamp after the tab. An unquoted name has no tabs.
        let end = raw.iter().position(|&b| b == b'\t').unwrap_or(raw.len());
        raw[..end].to_vec()
    };
    if name == b"/dev/null" {
        return None;
    }
    let name = match prefix {
        Some(p) => name.strip_prefix(p).map(<[u8]>::to_vec).unwrap_or(name),
        None => name,
    };
    Some(bytes_to_path(&name))
}

/// The two names on a `diff --git a/x b/y` line. When both are unquoted and
/// contain spaces the split is ambiguous; it is guessed as two equal names,
/// and the `---`/`+++` or `rename` lines that follow correct it.
fn git_header_names(rest: &[u8]) -> (Option<PathBuf>, Option<PathBuf>) {
    let strip = |name: &[u8], p: &[u8]| bytes_to_path(name.strip_prefix(p).unwrap_or(name));
    if let Some((a, after)) = take_name(rest) {
        let b = take_name(after).map(|(b, _)| b).unwrap_or_else(|| after.to_vec());
        return (Some(strip(&a, b"a/")), Some(strip(&b, b"b/")));
    }
    if let Some(q) = rest.windows(2).position(|w| w == b" \"") {
        let b = unquote(&rest[q + 1..]);
        return (Some(strip(&rest[..q], b"a/")), Some(strip(&b, b"b/")));
    }
    // "a/N b/N": both halves the same length.
    if rest.len() >= 5 && (rest.len() - 1).is_multiple_of(2) {
        let half = (rest.len() - 1) / 2;
        let (a, b) = (&rest[..half], &rest[half + 1..]);
        if rest[half] == b' ' && a.get(2..) == b.get(2..) {
            return (Some(strip(a, b"a/")), Some(strip(b, b"b/")));
        }
    }
    match rest.iter().position(|&b| b == b' ') {
        Some(i) => (Some(strip(&rest[..i], b"a/")), Some(strip(&rest[i + 1..], b"b/"))),
        None => (None, None),
    }
}

fn parse_mode(s: &[u8]) -> Option<u32> {
    u32::from_str_radix(std::str::from_utf8(s).ok()?.trim(), 8).ok()
}

/// Parses `-12,9` or `+12` (count 1 when left out).
fn parse_range(s: &[u8]) -> Option<(u32, u32)> {
    let s = std::str::from_utf8(&s[1..]).ok()?;
    match s.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

/// A hunk being filled.
struct OpenHunk {
    hunk: Hunk,
    /// Number of parents for a combined diff (`@@@`), else 1.
    parents: usize,
    old_left: u32,
    new_left: u32,
    old_at: u32,
    new_at: u32,
    /// Lines are counted but not kept: the line limit was reached.
    dropping: bool,
}

/// Parses a hunk header: `@@ -a,b +c,d @@ section`, or the combined form
/// with more `@` and one `-` range per parent.
fn parse_hunk_header(line: &[u8]) -> Option<(Hunk, usize)> {
    let ats = line.iter().take_while(|&&b| b == b'@').count();
    if ats < 2 || line.get(ats) != Some(&b' ') {
        return None;
    }
    let parents = ats - 1;
    let marker = &line[..ats];
    let body = &line[ats + 1..];
    let close = body.windows(ats).position(|w| w == marker)?;
    let ranges: Vec<&[u8]> = body[..close].split(|&b| b == b' ').filter(|r| !r.is_empty()).collect();
    let old = ranges.iter().find(|r| r.starts_with(b"-")).and_then(|r| parse_range(r))?;
    let new = ranges.iter().find(|r| r.starts_with(b"+")).and_then(|r| parse_range(r))?;
    let hunk = Hunk {
        header: String::from_utf8_lossy(line).into_owned(),
        old_start: old.0,
        old_count: old.1,
        new_start: new.0,
        new_count: new.1,
        lines: Vec::new(),
    };
    Some((hunk, parents))
}

/// The parser's state.
struct Parser {
    limits: DiffLimits,
    lines_kept: usize,
    diff: Diff,
    file: Option<FileDiff>,
    /// The current file came with a `diff --git` header, so `---`/`+++`
    /// belong to it rather than starting a new file.
    in_git_header: bool,
    hunk: Option<OpenHunk>,
}

impl Parser {
    fn finish_hunk(&mut self) {
        if let Some(open) = self.hunk.take() {
            let mut hunk = open.hunk;
            mark_words(&mut hunk);
            let file = self.file.as_mut().expect("a hunk belongs to a file");
            if open.dropping && hunk.lines.is_empty() {
                file.truncated = true;
            } else {
                file.hunks.push(hunk);
            }
        }
    }

    fn finish_file(&mut self) {
        self.finish_hunk();
        if let Some(file) = self.file.take() {
            self.diff.truncated |= file.truncated;
            self.diff.files.push(file);
        }
    }

    fn start_file(&mut self, git_header: bool) -> &mut FileDiff {
        self.finish_file();
        self.in_git_header = git_header;
        self.file.insert(FileDiff::new())
    }

    /// Handles a line inside a hunk; false when the line is not part of it.
    fn hunk_line(&mut self, line: &[u8]) -> bool {
        let Some(open) = self.hunk.as_mut() else { return false };
        if line.first() == Some(&b'\\') {
            // "\ No newline at end of file" belongs to the line before it.
            if let Some(last) = open.hunk.lines.last_mut() {
                last.no_newline = true;
            }
            return true;
        }
        let n = open.parents;
        let (kind, text) = if n == 1 {
            if open.old_left == 0 && open.new_left == 0 {
                return false;
            }
            match line.first() {
                Some(b' ') => (LineKind::Context, &line[1..]),
                Some(b'+') => (LineKind::Added, &line[1..]),
                Some(b'-') => (LineKind::Removed, &line[1..]),
                // diff.suppressBlankEmpty drops the space of an empty context line.
                None => (LineKind::Context, line),
                _ => return false,
            }
        } else {
            if line.len() < n || !line[..n].iter().all(|b| matches!(b, b' ' | b'+' | b'-')) {
                return false;
            }
            let prefix = &line[..n];
            let kind = if prefix.contains(&b'-') {
                LineKind::Removed
            } else if prefix.contains(&b'+') {
                LineKind::Added
            } else {
                LineKind::Context
            };
            if open.new_left == 0 && kind != LineKind::Removed {
                return false;
            }
            (kind, &line[n..])
        };

        let (old_line, new_line) = match kind {
            LineKind::Context => (Some(open.old_at), Some(open.new_at)),
            LineKind::Added => (None, Some(open.new_at)),
            LineKind::Removed => (Some(open.old_at), None),
        };
        if kind != LineKind::Added {
            open.old_at += 1;
            open.old_left = open.old_left.saturating_sub(1);
        }
        if kind != LineKind::Removed {
            open.new_at += 1;
            open.new_left = open.new_left.saturating_sub(1);
        }
        let file = self.file.as_mut().expect("a hunk belongs to a file");
        match kind {
            LineKind::Added => file.added += 1,
            LineKind::Removed => file.removed += 1,
            LineKind::Context => {}
        }
        if self.lines_kept >= self.limits.max_lines {
            open.dropping = true;
            file.truncated = true;
            return true;
        }
        self.lines_kept += 1;
        let (old_line, new_line) = if n == 1 { (old_line, new_line) } else { (None, new_line) };
        open.hunk.lines.push(DiffLine {
            kind,
            old_line,
            new_line,
            text: String::from_utf8_lossy(text).into_owned(),
            changes: Vec::new(),
            no_newline: false,
        });
        true
    }

    fn line(&mut self, line: &[u8]) {
        if self.hunk_line(line) {
            return;
        }
        self.finish_hunk();

        if let Some(rest) = line.strip_prefix(b"diff --git ") {
            let (old, new) = git_header_names(rest);
            let file = self.start_file(true);
            file.old_path = old;
            file.new_path = new;
            return;
        }
        if let Some(rest) = line.strip_prefix(b"diff --cc ").or_else(|| line.strip_prefix(b"diff --combined ")) {
            let path = header_path(rest, None);
            let file = self.start_file(true);
            file.old_path = path.clone();
            file.new_path = path;
            return;
        }
        if let Some((hunk, parents)) = parse_hunk_header(line) {
            if self.file.is_none() {
                // A bare list of hunks, as in one file of a GitHub patch.
                self.start_file(false);
            }
            self.in_git_header = false;
            let dropping = self.lines_kept >= self.limits.max_lines;
            self.hunk = Some(OpenHunk {
                old_left: if parents == 1 { hunk.old_count } else { 0 },
                new_left: hunk.new_count,
                old_at: hunk.old_start,
                new_at: hunk.new_start,
                parents,
                dropping,
                hunk,
            });
            return;
        }
        if let Some(rest) = line.strip_prefix(b"--- ") {
            let starts_new = match &self.file {
                None => true,
                Some(f) => !self.in_git_header || !f.hunks.is_empty(),
            };
            if starts_new {
                self.start_file(true);
            }
            let path = header_path(rest, Some(b"a/"));
            let file = self.file.as_mut().expect("file was just started");
            if path.is_none() {
                file.status = FileStatus::Added;
            }
            file.old_path = path;
            return;
        }
        let Some(file) = self.file.as_mut() else { return };
        if let Some(rest) = line.strip_prefix(b"+++ ") {
            let path = header_path(rest, Some(b"b/"));
            if path.is_none() {
                file.status = FileStatus::Deleted;
            }
            file.new_path = path;
        } else if let Some(m) = line.strip_prefix(b"new file mode ") {
            file.status = FileStatus::Added;
            file.new_mode = parse_mode(m);
            file.old_path = None;
        } else if let Some(m) = line.strip_prefix(b"deleted file mode ") {
            file.status = FileStatus::Deleted;
            file.old_mode = parse_mode(m);
            file.new_path = None;
        } else if let Some(m) = line.strip_prefix(b"old mode ") {
            file.old_mode = parse_mode(m);
        } else if let Some(m) = line.strip_prefix(b"new mode ") {
            file.new_mode = parse_mode(m);
        } else if let Some(p) = line.strip_prefix(b"rename from ") {
            file.status = FileStatus::Renamed;
            file.old_path = header_path(p, None);
        } else if let Some(p) = line.strip_prefix(b"rename to ") {
            file.status = FileStatus::Renamed;
            file.new_path = header_path(p, None);
        } else if let Some(p) = line.strip_prefix(b"copy from ") {
            file.status = FileStatus::Copied;
            file.old_path = header_path(p, None);
        } else if let Some(p) = line.strip_prefix(b"copy to ") {
            file.status = FileStatus::Copied;
            file.new_path = header_path(p, None);
        } else if let Some(s) = line.strip_prefix(b"similarity index ") {
            file.similarity = std::str::from_utf8(s).ok().and_then(|s| s.trim_end_matches('%').parse().ok());
        } else if let Some(rest) = line.strip_prefix(b"index ") {
            // "index abc..def 100644": the mode did not change.
            if let Some(space) = rest.iter().position(|&b| b == b' ') {
                let mode = parse_mode(&rest[space + 1..]);
                file.old_mode = file.old_mode.or(mode);
                file.new_mode = file.new_mode.or(mode);
            }
        } else if line.starts_with(b"Binary files ") || line == b"GIT binary patch" {
            file.binary = true;
            if let Some(names) = line.strip_prefix(b"Binary files ").and_then(|r| r.strip_suffix(b" differ")) {
                // "Binary files /dev/null and b/x differ" marks additions and
                // deletions when there were no mode lines.
                if names.starts_with(b"/dev/null ") && file.status == FileStatus::Modified {
                    file.status = FileStatus::Added;
                    file.old_path = None;
                } else if names.ends_with(b" /dev/null") && file.status == FileStatus::Modified {
                    file.status = FileStatus::Deleted;
                    file.new_path = None;
                }
            }
        }
    }
}

/// Parses unified diff text: `git diff`/`git show` output (with `diff --git`
/// headers, renames, modes, binary markers, combined `diff --cc` hunks),
/// plain `---`/`+++` unified diffs, or a bare list of hunks with no header at
/// all (one file of a GitHub pull request patch), which yields one file with
/// no paths. Lines past [`DiffLimits::max_lines`] are counted but not kept.
pub fn parse_diff(input: &[u8], limits: DiffLimits) -> Diff {
    let mut parser = Parser { limits, lines_kept: 0, diff: Diff::default(), file: None, in_git_header: false, hunk: None };
    let input = input.strip_suffix(b"\n").unwrap_or(input);
    if !input.is_empty() {
        for line in input.split(|&b| b == b'\n') {
            parser.line(line);
        }
    }
    parser.finish_file();
    parser.diff
}

/// Builds the all-added diff of a file git does not track yet, from its
/// content: binary when it holds a NUL byte near the start, as git decides.
pub(crate) fn added_file_diff(path: &Path, content: &[u8], mode: Option<u32>, limits: DiffLimits) -> Diff {
    let mut file = FileDiff::new();
    file.status = FileStatus::Added;
    file.new_path = Some(path.to_path_buf());
    file.new_mode = mode;
    let mut truncated = false;
    let content = if content.len() > limits.max_bytes {
        truncated = true;
        &content[..limits.max_bytes]
    } else {
        content
    };
    if content[..content.len().min(8000)].contains(&0) {
        file.binary = true;
    } else if !content.is_empty() {
        let no_newline = !content.ends_with(b"\n");
        let body = content.strip_suffix(b"\n").unwrap_or(content);
        let all: Vec<&[u8]> = body.split(|&b| b == b'\n').collect();
        let count = all.len() as u32;
        let mut lines = Vec::new();
        for (i, text) in all.iter().enumerate() {
            if lines.len() >= limits.max_lines {
                truncated = true;
                break;
            }
            lines.push(DiffLine {
                kind: LineKind::Added,
                old_line: None,
                new_line: Some(i as u32 + 1),
                text: String::from_utf8_lossy(text).into_owned(),
                changes: Vec::new(),
                no_newline: no_newline && i + 1 == all.len(),
            });
        }
        file.added = count;
        file.hunks.push(Hunk { header: format!("@@ -0,0 +1,{count} @@"), old_start: 0, old_count: 0, new_start: 1, new_count: count, lines });
    }
    file.truncated = truncated;
    Diff { files: vec![file], truncated }
}

impl Repo {
    /// The diff of one working-tree file in `group`: staged (index against
    /// HEAD), unstaged (working tree against the index) or untracked (the
    /// whole file as added lines). A rename's original path is included, so a
    /// staged rename shows as one.
    pub fn file_diff(&self, change: &FileChange, group: Group, limits: DiffLimits) -> Result<Diff> {
        if group == Group::Untracked {
            return self.untracked_diff(&change.path, limits);
        }
        let mut git = self.read().arg("diff").args(DIFF_OPTIONS).max_stdout(limits.max_bytes);
        if group == Group::Staged {
            git = git.arg("--cached");
        }
        let out = git.arg("--").args(change.paths()).output()?;
        out.ok()?;
        let mut diff = parse_diff(&out.stdout, limits);
        mark_cut(&mut diff, out.truncated);
        Ok(diff)
    }

    /// The diff of a file git does not track: every line added.
    pub(crate) fn untracked_diff(&self, path: &Path, limits: DiffLimits) -> Result<Diff> {
        use std::os::unix::fs::PermissionsExt;
        let full = self.root().join(path);
        let meta = std::fs::symlink_metadata(&full).map_err(|e| crate::Error::Other(format!("Could not read {}: {e}", path.display())))?;
        let read_err = |e: std::io::Error| crate::Error::Other(format!("Could not read {}: {e}", path.display()));
        if meta.file_type().is_symlink() {
            // Git stores a symlink as its target text, with no newline.
            use std::os::unix::ffi::OsStrExt;
            let target = std::fs::read_link(&full).map_err(read_err)?;
            return Ok(added_file_diff(path, target.as_os_str().as_bytes(), Some(0o120000), limits));
        }
        if meta.is_dir() {
            // An untracked nested repository: nothing to show line by line.
            let mut diff = added_file_diff(path, b"", None, limits);
            diff.files[0].new_mode = Some(0o160000);
            return Ok(diff);
        }
        let mode = if meta.permissions().mode() & 0o111 != 0 { 0o100755 } else { 0o100644 };
        let mut content = Vec::new();
        use std::io::Read;
        std::fs::File::open(&full)
            .and_then(|f| f.take(limits.max_bytes as u64 + 1).read_to_end(&mut content))
            .map_err(read_err)?;
        Ok(added_file_diff(path, &content, Some(mode), limits))
    }
}

/// Marks a diff whose text was cut by the byte limit.
pub(crate) fn mark_cut(diff: &mut Diff, cut: bool) {
    if cut {
        diff.truncated = true;
        if let Some(last) = diff.files.last_mut() {
            last.truncated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Diff {
        parse_diff(text.as_bytes(), DiffLimits::default())
    }

    fn kinds(h: &Hunk) -> String {
        h.lines.iter().map(|l| match l.kind {
            LineKind::Context => ' ',
            LineKind::Added => '+',
            LineKind::Removed => '-',
        }).collect()
    }

    const MODIFIED: &str = "diff --git a/crates/ui/rank.rs b/crates/ui/rank.rs
index 1111111..2222222 100644
--- a/crates/ui/rank.rs
+++ b/crates/ui/rank.rs
@@ -12,4 +12,8 @@ impl Ranker {
     pub fn score(&self, entry: &Entry, cwd: &Path) -> f32 {
-        recency(entry.last_used)
+        let base = recency(entry.last_used);
+        if entry.cwd == cwd {
+            base + self.dir_bonus
+        } else { base }
     }
 }
@@ -40 +44 @@ fn tail() {
-old
+new
\\ No newline at end of file
";

    #[test]
    fn modified_file_with_two_hunks() {
        let d = parse(MODIFIED);
        assert!(!d.truncated);
        assert_eq!(d.files.len(), 1);
        let f = &d.files[0];
        assert_eq!(f.status, FileStatus::Modified);
        assert_eq!(f.old_path.as_deref(), Some(Path::new("crates/ui/rank.rs")));
        assert_eq!(f.new_path.as_deref(), Some(Path::new("crates/ui/rank.rs")));
        assert_eq!((f.old_mode, f.new_mode), (Some(0o100644), Some(0o100644)));
        assert!(!f.mode_changed());
        assert_eq!((f.added, f.removed), (5, 2));
        let h = &f.hunks[0];
        assert_eq!(h.header, "@@ -12,4 +12,8 @@ impl Ranker {");
        assert_eq!((h.old_start, h.old_count, h.new_start, h.new_count), (12, 4, 12, 8));
        assert_eq!(kinds(h), " -++++  ");
        let numbers: Vec<_> = h.lines.iter().map(|l| (l.old_line, l.new_line)).collect();
        assert_eq!(
            numbers,
            [(Some(12), Some(12)), (Some(13), None), (None, Some(13)), (None, Some(14)), (None, Some(15)), (None, Some(16)), (Some(14), Some(17)), (Some(15), Some(18))]
        );
        assert_eq!(h.lines[1].text, "        recency(entry.last_used)");
        // The removed line pairs with the first added line.
        assert!(h.lines[1].changes.is_empty());
        assert_eq!(&h.lines[2].text[h.lines[2].changes[0].clone()], "let base = ");
        let tail = &f.hunks[1];
        assert_eq!((tail.old_start, tail.old_count, tail.new_start, tail.new_count), (40, 1, 44, 1));
        assert_eq!(kinds(tail), "-+");
        assert!(!tail.lines[0].no_newline);
        assert!(tail.lines[1].no_newline);
    }

    #[test]
    fn hunk_lines_that_look_like_headers() {
        let d = parse("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n--- a/y\n+++ b/y\n diff --git a/z b/z\n");
        assert_eq!(d.files.len(), 1);
        assert_eq!(kinds(&d.files[0].hunks[0]), "-+ ");
        assert_eq!(d.files[0].hunks[0].lines[0].text, "-- a/y");
    }

    #[test]
    fn added_deleted_renamed_and_mode() {
        let text = "diff --git a/new.rs b/new.rs
new file mode 100644
index 0000000..1111111
--- /dev/null
+++ b/new.rs
@@ -0,0 +1,2 @@
+a
+b
diff --git a/old.rs b/old.rs
deleted file mode 100755
index 1111111..0000000
--- a/old.rs
+++ /dev/null
@@ -1 +0,0 @@
-gone
diff --git a/from dir/a.rs b/to dir/a.rs
similarity index 90%
rename from from dir/a.rs
rename to to dir/a.rs
index 1111111..2222222 100644
--- a/from dir/a.rs\t
+++ b/to dir/a.rs\t
@@ -1 +1 @@
-x
+y
diff --git a/pure b/pure
similarity index 100%
rename from pure
rename to moved
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
";
        let d = parse(text);
        let summary: Vec<_> = d.files.iter().map(|f| (f.status, f.old_path.clone(), f.new_path.clone())).collect();
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(
            summary,
            [
                (FileStatus::Added, None, p("new.rs")),
                (FileStatus::Deleted, p("old.rs"), None),
                (FileStatus::Renamed, p("from dir/a.rs"), p("to dir/a.rs")),
                (FileStatus::Renamed, p("pure"), p("moved")),
                (FileStatus::Modified, p("run.sh"), p("run.sh")),
            ]
        );
        assert_eq!(d.files[0].new_mode, Some(0o100644));
        assert_eq!(d.files[1].old_mode, Some(0o100755));
        assert_eq!(d.files[1].hunks[0].lines[0].old_line, Some(1));
        assert_eq!(d.files[2].similarity, Some(90));
        assert_eq!(d.files[3].similarity, Some(100));
        assert!(d.files[3].hunks.is_empty());
        assert!(d.files[4].mode_changed());
        assert_eq!((d.files[4].old_mode, d.files[4].new_mode), (Some(0o100644), Some(0o100755)));
    }

    #[test]
    fn binary_files() {
        let d = parse("diff --git a/i.png b/i.png\nnew file mode 100644\nindex 0000000..1111111\nBinary files /dev/null and b/i.png differ\ndiff --git a/j.png b/j.png\nindex 1..2 100644\nBinary files a/j.png and b/j.png differ\n");
        assert_eq!(d.files.len(), 2);
        assert!(d.files.iter().all(|f| f.binary && f.hunks.is_empty()));
        assert_eq!(d.files[0].status, FileStatus::Added);
        assert_eq!(d.files[1].status, FileStatus::Modified);
        assert_eq!(d.files[1].path(), Some(Path::new("j.png")));
    }

    #[test]
    fn quoted_names() {
        use std::os::unix::ffi::OsStrExt;
        let d = parse("diff --git \"a/tab\\there\" \"b/caf\\303\\251\\n\"\nnew file mode 100644\n--- /dev/null\n+++ \"b/caf\\303\\251\\n\"\n@@ -0,0 +1 @@\n+x\n");
        assert_eq!(d.files[0].new_path.as_ref().unwrap().as_os_str().as_bytes(), "café\n".as_bytes());
        let d = parse("diff --git a/x \"b/y\\\"z\"\nindex 1..2 100644\nBinary files a/x and \"b/y\\\"z\" differ\n");
        assert_eq!(d.files[0].new_path.as_deref(), Some(Path::new("y\"z")));
        assert_eq!(unquote(b"\"\\377\""), [0xff]);
    }

    #[test]
    fn names_with_spaces_from_the_git_header() {
        let d = parse("diff --git a/a b c b/a b c\nold mode 100644\nnew mode 100755\n");
        assert_eq!(d.files[0].new_path.as_deref(), Some(Path::new("a b c")));
        assert_eq!(d.files[0].old_path.as_deref(), Some(Path::new("a b c")));
    }

    #[test]
    fn bare_hunks_and_plain_unified() {
        // One file of a GitHub patch: hunks only.
        let d = parse("@@ -1,2 +1,2 @@\n a\n-b\n+c\n@@ -10 +10,2 @@\n x\n+y\n");
        assert_eq!(d.files.len(), 1);
        assert_eq!(d.files[0].path(), None);
        assert_eq!(d.files[0].hunks.len(), 2);
        assert_eq!((d.files[0].added, d.files[0].removed), (2, 1));

        let d = parse("--- a/one\n+++ b/one\n@@ -1 +1 @@\n-a\n+b\n--- a/two\n+++ b/two\n@@ -1 +1 @@\n-c\n+d\n");
        let paths: Vec<_> = d.files.iter().map(|f| f.path().unwrap().to_path_buf()).collect();
        assert_eq!(paths, [PathBuf::from("one"), PathBuf::from("two")]);
    }

    #[test]
    fn blank_context_without_its_space() {
        let d = parse("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n\n-b\n+c\n");
        assert_eq!(kinds(&d.files[0].hunks[0]), "  -+");
        assert_eq!(d.files[0].hunks[0].lines[1].text, "");
    }

    #[test]
    fn combined_diff_of_a_conflict() {
        let d = parse("diff --cc f\nindex 1,2..0000000\n--- a/f\n+++ b/f\n@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +ours\n++=======\n+ theirs\n++>>>>>>> topic\n");
        assert_eq!(d.files.len(), 1);
        assert_eq!(d.files[0].path(), Some(Path::new("f")));
        let h = &d.files[0].hunks[0];
        assert_eq!(kinds(h), "+++++");
        assert_eq!(h.lines[1].text, "ours");
        assert_eq!(h.lines[4].new_line, Some(5));
    }

    #[test]
    fn line_limit_truncates_truthfully() {
        let mut text = String::from("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n-1\n-2\n-3\n+4\n+5\n+6\n");
        text.push_str("diff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -1 +1 @@\n-x\n+y\n");
        let d = parse_diff(text.as_bytes(), DiffLimits { max_lines: 4, ..DiffLimits::default() });
        assert!(d.truncated);
        assert_eq!(d.files.len(), 2);
        assert_eq!(d.files[0].hunks[0].lines.len(), 4);
        assert!(d.files[0].truncated);
        assert_eq!((d.files[0].added, d.files[0].removed), (3, 3));
        // The second file is still listed, with its counts but no lines.
        assert!(d.files[1].truncated && d.files[1].hunks.is_empty());
        assert_eq!((d.files[1].added, d.files[1].removed), (1, 1));
    }

    #[test]
    fn split_view_rows() {
        let d = parse("@@ -1,5 +1,5 @@\n a\n-b\n-c\n-d\n+B\n+C\n e\n+f\n");
        let rows = split_rows(&d.files[0].hunks[0]);
        let r = |l: Option<usize>, r: Option<usize>| SplitRow { left: l, right: r };
        assert_eq!(rows, [r(Some(0), Some(0)), r(Some(1), Some(4)), r(Some(2), Some(5)), r(Some(3), None), r(Some(6), Some(6)), r(None, Some(7))]);
        // Words were compared along the same pairs.
        assert!(d.files[0].hunks[0].lines[3].changes.is_empty());
    }

    #[test]
    fn untracked_content() {
        let d = added_file_diff(Path::new("n.md"), b"one\ntwo", Some(0o100644), DiffLimits::default());
        let f = &d.files[0];
        assert_eq!(f.status, FileStatus::Added);
        assert_eq!(f.hunks[0].header, "@@ -0,0 +1,2 @@");
        assert_eq!(kinds(&f.hunks[0]), "++");
        assert!(f.hunks[0].lines[1].no_newline);
        assert_eq!(f.added, 2);

        let d = added_file_diff(Path::new("b"), b"\x89PNG\0\0", None, DiffLimits::default());
        assert!(d.files[0].binary && d.files[0].hunks.is_empty());

        let d = added_file_diff(Path::new("big"), b"1\n2\n3\n", None, DiffLimits { max_lines: 2, ..DiffLimits::default() });
        assert!(d.truncated && d.files[0].truncated);
        assert_eq!(d.files[0].hunks[0].lines.len(), 2);
        assert_eq!(d.files[0].added, 3);
    }
}
