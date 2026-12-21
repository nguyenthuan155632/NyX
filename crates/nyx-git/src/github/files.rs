//! The review screen's files: each changed file with its counts and viewed
//! state, and the pull request's diff parsed with the crate's diff model.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

use super::raw::{Nodes, at};
use super::{GitHub, Invocation, Request};
use crate::diff::{Diff, DiffLimits, FileDiff, mark_cut, parse_diff};
use crate::error::{Error, Result};
use crate::status::FileStatus;

/// Files read per request.
const FILES_PAGE: u32 = 100;
/// GitHub lists at most this many files of a pull request.
const MAX_FILES: usize = 3000;

/// Whether the viewer marked a file as viewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FileViewed {
    /// Marked viewed.
    Viewed,
    /// Not marked.
    Unviewed,
    /// Was marked, but the file changed since.
    Dismissed,
}

/// A changed file of a pull request.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrFile {
    /// The path, `/`-separated.
    pub path: String,
    /// Added, deleted, modified, renamed or copied (GitHub's `CHANGED`, a
    /// mode or type change, shows as type-changed).
    pub status: FileStatus,
    /// Lines added.
    pub additions: u32,
    /// Lines removed.
    pub deletions: u32,
    /// The viewer's viewed mark.
    pub viewed: FileViewed,
}

/// The file list of the review screen with its totals.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrFiles {
    /// The files in GitHub's order (by path).
    pub files: Vec<PrFile>,
}

impl PrFiles {
    /// How many files ("43 files").
    pub fn count(&self) -> usize {
        self.files.len()
    }

    /// How many are marked viewed ("12 viewed").
    pub fn viewed(&self) -> usize {
        self.files.iter().filter(|f| f.viewed == FileViewed::Viewed).count()
    }

    /// Lines added over all files.
    pub fn additions(&self) -> u64 {
        self.files.iter().map(|f| f.additions as u64).sum()
    }

    /// Lines removed over all files.
    pub fn deletions(&self) -> u64 {
        self.files.iter().map(|f| f.deletions as u64).sum()
    }
}

/// Splits a `/`-separated path into its folder, with the trailing `/`, and
/// its file name: `crates/nyx-term/src/grid/reflow.rs` →
/// (`crates/nyx-term/src/grid/`, `reflow.rs`); a top-level file has an
/// empty folder.
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => path.split_at(i + 1),
        None => ("", path),
    }
}

fn status_from(change: &str) -> FileStatus {
    match change.to_ascii_uppercase().as_str() {
        "ADDED" => FileStatus::Added,
        "DELETED" | "REMOVED" => FileStatus::Deleted,
        "RENAMED" => FileStatus::Renamed,
        "COPIED" => FileStatus::Copied,
        "CHANGED" => FileStatus::TypeChanged,
        _ => FileStatus::Modified,
    }
}

const FILES_QUERY: &str = "query($owner: String!, $name: String!, $number: Int!, $first: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      files(first: $first, after: $after) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes { path additions deletions changeType viewerViewedState }
      }
    }
  }
}";

pub(crate) fn files_request(owner: &str, name: &str, number: u32, after: Option<&str>) -> Request {
    Request::query(FILES_QUERY, json!({ "owner": owner, "name": name, "number": number, "first": FILES_PAGE, "after": after }))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawFile {
    path: String,
    additions: u32,
    deletions: u32,
    change_type: String,
    viewer_viewed_state: String,
}

/// One page of files and the next page's cursor.
pub(crate) fn parse_files(data: &Value) -> Result<(Vec<PrFile>, Option<String>)> {
    let conn: Nodes<RawFile> = at(data, &["repository", "pullRequest", "files"])?;
    let next = conn.next();
    let files = conn
        .items()
        .map(|f| PrFile {
            status: status_from(&f.change_type),
            viewed: match f.viewer_viewed_state.as_str() {
                "VIEWED" => FileViewed::Viewed,
                "DISMISSED" => FileViewed::Dismissed,
                _ => FileViewed::Unviewed,
            },
            path: f.path,
            additions: f.additions,
            deletions: f.deletions,
        })
        .collect();
    Ok((files, next))
}

/// The flag that makes `gh pr diff` print a diff that holds terminal
/// escape sequences (a changed file with such bytes in it) and not refuse
/// it: the diff is parsed and drawn here, never written to a terminal.
const ALLOW_ESCAPES: &str = "--allow-escape-sequences";

/// The argv of `gh pr diff`, without colour. `verbatim` asks for the diff
/// as it is, escape sequences included.
pub(crate) fn diff_args(repo: &str, number: u32, verbatim: bool) -> Vec<String> {
    let mut args: Vec<String> = vec!["pr".into(), "diff".into(), number.to_string(), "--repo".into(), repo.into(), "--color".into(), "never".into()];
    if verbatim {
        args.push(ALLOW_ESCAPES.into());
    }
    args
}

/// An older `gh` does not know the flag (and refuses no diff either).
fn flag_unknown(stderr: &[u8]) -> bool {
    let m = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    m.contains("unknown flag") && m.contains(ALLOW_ESCAPES)
}

/// The argv for the per-file patches (REST), every page.
pub(crate) fn patches_args(host: &str, owner: &str, name: &str, number: u32) -> Vec<String> {
    vec!["api".into(), "--hostname".into(), host.into(), "--paginate".into(), format!("repos/{owner}/{name}/pulls/{number}/files?per_page=100")]
}

/// GitHub refuses the whole diff of a very large pull request (more than
/// 300 files or 20 000 lines); the per-file patches still work.
fn too_large(e: &Error) -> bool {
    let m = e.to_string().to_ascii_lowercase();
    m.contains("http 406") || m.contains("too_large") || m.contains("too large") || m.contains("exceeded the maximum")
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawPatch {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    additions: u32,
    deletions: u32,
    patch: Option<String>,
}

/// Builds a diff from REST's per-file patches: `gh api --paginate` prints
/// one JSON array per page, back to back. A file without a patch is binary
/// or too large for GitHub to show. The limits hold for the whole diff, as
/// for one from git: the files' patches share the lines and the bytes.
///
/// `cut`: the output was cut at the byte limit, so the last page is
/// incomplete; the pages before it are used and the diff is marked cut.
pub(crate) fn parse_patches(bytes: &[u8], limits: DiffLimits, cut: bool) -> Result<Diff> {
    let mut diff = Diff::default();
    let mut lines = 0usize;
    let mut used = 0usize;
    for page in serde_json::Deserializer::from_slice(bytes).into_iter::<Vec<RawPatch>>() {
        let page = match page {
            Ok(page) => page,
            Err(_) if cut => {
                diff.truncated = true;
                break;
            }
            Err(e) => return Err(Error::Other(format!("Could not read GitHub's file list: {e}"))),
        };
        for f in page {
            let status = status_from(&f.status);
            let budget = DiffLimits { max_lines: limits.max_lines.saturating_sub(lines), max_bytes: limits.max_bytes.saturating_sub(used) };
            // Past the byte budget the patch is cut at a line end.
            let full = f.patch.as_deref().unwrap_or_default();
            let kept = if full.len() > budget.max_bytes { full.as_bytes()[..budget.max_bytes].iter().rposition(|&b| b == b'\n').unwrap_or(0) } else { full.len() };
            let cut_here = kept < full.len();
            let mut file = match &full[..kept] {
                "" => None,
                patch => parse_diff(patch.as_bytes(), budget).files.into_iter().next(),
            }
            .unwrap_or(FileDiff {
                old_path: None,
                new_path: None,
                status,
                old_mode: None,
                new_mode: None,
                similarity: None,
                binary: f.patch.is_none() && f.additions + f.deletions > 0,
                hunks: Vec::new(),
                added: f.additions,
                removed: f.deletions,
                truncated: false,
            });
            file.status = status;
            file.new_path = (status != FileStatus::Deleted).then(|| PathBuf::from(&f.filename));
            file.old_path = match status {
                FileStatus::Added => None,
                FileStatus::Renamed | FileStatus::Copied => Some(PathBuf::from(f.previous_filename.as_deref().unwrap_or(&f.filename))),
                _ => Some(PathBuf::from(&f.filename)),
            };
            file.truncated |= cut_here;
            lines += file.hunks.iter().map(|h| h.lines.len()).sum::<usize>();
            used += kept;
            diff.truncated |= file.truncated;
            diff.files.push(file);
        }
    }
    Ok(diff)
}

impl GitHub {
    /// The changed files with their viewed marks, every page (GitHub lists
    /// up to 3000).
    pub fn pull_request_files(&self, number: u32) -> Result<PrFiles> {
        let mut files = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let (page, next) = parse_files(&self.graphql(&files_request(&self.owner, &self.name, number, after.as_deref()))?)?;
            files.extend(page);
            match next {
                Some(cursor) if files.len() < MAX_FILES => after = Some(cursor),
                _ => break,
            }
        }
        Ok(PrFiles { files })
    }

    /// The pull request's diff (`gh pr diff`), parsed and cut to `limits`.
    /// For a pull request too large for GitHub's diff, it is built from the
    /// per-file patches instead, where GitHub leaves out the patches of
    /// files that are binary or very large (those files have no hunks).
    pub fn pull_request_diff(&self, number: u32, limits: DiffLimits) -> Result<Diff> {
        let read = |verbatim| self.run(Invocation { args: diff_args(&self.repo_arg(), number, verbatim), stdin: None }, self.read_timeout(), Some(limits.max_bytes));
        let mut out = read(true)?;
        if !out.status.success() && !out.truncated && flag_unknown(&out.stderr) {
            out = read(false)?;
        }
        if out.truncated || out.status.success() {
            let mut diff = parse_diff(&out.stdout, limits);
            mark_cut(&mut diff, out.truncated);
            return Ok(diff);
        }
        let err = super::errors::classify(&out.stderr, out.status.code());
        if !too_large(&err) {
            return Err(err);
        }
        // Up to 3000 files: read no more than the diff may hold.
        let out = self.run(Invocation { args: patches_args(&self.host, &self.owner, &self.name, number), stdin: None }, self.read_timeout(), Some(limits.max_bytes))?;
        if !out.status.success() && !out.truncated {
            return Err(super::errors::classify(&out.stderr, out.status.code()));
        }
        parse_patches(&out.stdout, limits, out.truncated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::LineKind;
    use crate::github::list::tests::fixture;

    #[test]
    fn paths_split_into_folder_and_name() {
        assert_eq!(split_path("crates/nyx-term/src/grid/reflow.rs"), ("crates/nyx-term/src/grid/", "reflow.rs"));
        assert_eq!(split_path("Cargo.lock"), ("", "Cargo.lock"));
        assert_eq!(split_path("docs/"), ("docs/", ""));
    }

    #[test]
    fn requests() {
        let req = files_request("nyx-term", "nyx", 412, Some("MTAw"));
        assert_eq!(req.variables, json!({ "owner": "nyx-term", "name": "nyx", "number": 412, "first": 100, "after": "MTAw" }));
        assert_eq!(diff_args("github.com/nyx-term/nyx", 412, false), ["pr", "diff", "412", "--repo", "github.com/nyx-term/nyx", "--color", "never"]);
        assert_eq!(diff_args("github.com/nyx-term/nyx", 412, true).last().map(String::as_str), Some("--allow-escape-sequences"));
        assert!(flag_unknown(b"unknown flag: --allow-escape-sequences\n\nUsage:  gh pr diff"));
        assert!(!flag_unknown(b"the diff contains terminal escape sequences; pass --allow-escape-sequences to output it anyway"));
        assert_eq!(patches_args("github.com", "nyx-term", "nyx", 412), ["api", "--hostname", "github.com", "--paginate", "repos/nyx-term/nyx/pulls/412/files?per_page=100"]);
    }

    #[test]
    fn file_list_and_totals() {
        let (files, next) = parse_files(&fixture("files-412.json")).unwrap();
        assert_eq!(next.as_deref(), Some("MTAw"));
        let files = PrFiles { files };
        assert_eq!((files.count(), files.viewed(), files.additions(), files.deletions()), (5, 2, 228, 8));
        assert_eq!(files.files[0], PrFile { path: "crates/nyx-term/src/csv/detect.rs".into(), status: FileStatus::Added, additions: 88, deletions: 0, viewed: FileViewed::Viewed });
        assert_eq!(files.files[2].viewed, FileViewed::Dismissed);
        assert_eq!(files.files[3].status, FileStatus::Renamed);
        assert_eq!(files.files[4].status, FileStatus::Deleted);
    }

    #[test]
    fn too_large_is_recognized() {
        let e = super::super::errors::classify(b"could not find pull request diff: HTTP 406: Sorry, the diff exceeded the maximum number of files (300). Consider using 'List pull requests files' API or locally cloning the repository instead. (https://api.github.com/repos/o/n/pulls/1)\n", Some(1));
        assert!(too_large(&e));
        assert!(!too_large(&Error::NotFound("Not Found (HTTP 404)".into())));
    }

    #[test]
    fn patches_become_a_diff() {
        // Two pages, as `gh api --paginate` prints them.
        let pages = br#"[{"sha":"1","filename":"crates/nyx-term/src/grid/reflow.rs","status":"modified","additions":2,"deletions":1,"changes":3,"patch":"@@ -41,3 +41,4 @@ impl Grid {\n-    pub fn reflow(&mut self, cols: u16) {\n+    pub fn reflow(&mut self, cols: u16, layout: &CsvLayout) {\n         for row in self.rows.iter_mut() {\n+            continue;"},
{"sha":"2","filename":"docs/new.md","previous_filename":"docs/old.md","status":"renamed","additions":0,"deletions":0,"changes":0}]
[{"sha":"3","filename":"assets/icon.png","status":"added","additions":0,"deletions":0,"changes":0},{"sha":"4","filename":"gone.rs","status":"removed","additions":0,"deletions":1,"changes":1,"patch":"@@ -1 +0,0 @@\n-fn gone() {}"},{"sha":"5","filename":"huge.json","status":"modified","additions":9000,"deletions":10,"changes":9010}]"#;
        let diff = parse_patches(pages, DiffLimits::default(), false).unwrap();
        assert_eq!(diff.files.len(), 5);
        let reflow = &diff.files[0];
        assert_eq!(reflow.path(), Some(std::path::Path::new("crates/nyx-term/src/grid/reflow.rs")));
        assert_eq!((reflow.added, reflow.removed, reflow.hunks.len()), (2, 1, 1));
        assert_eq!(reflow.hunks[0].lines[1].kind, LineKind::Added);
        assert_eq!(reflow.hunks[0].lines[1].new_line, Some(41));
        assert!(!reflow.hunks[0].lines[1].changes.is_empty(), "paired lines get word changes");
        let renamed = &diff.files[1];
        assert_eq!((renamed.status, renamed.old_path.as_deref(), renamed.new_path.as_deref()), (FileStatus::Renamed, Some(std::path::Path::new("docs/old.md")), Some(std::path::Path::new("docs/new.md"))));
        assert!(!renamed.binary);
        let deleted = &diff.files[3];
        assert_eq!((deleted.status, deleted.new_path.as_deref(), deleted.removed), (FileStatus::Deleted, None, 1));
        assert!(diff.files[4].binary && diff.files[4].hunks.is_empty(), "no patch: shown as not displayable");
        assert_eq!(diff.files[4].added, 9000);
        assert!(parse_patches(b"[{\"filename\": 3}]", DiffLimits::default(), false).is_err());
    }

    #[test]
    fn patches_respect_the_line_limit() {
        let patch = |name: &str| format!(r#"{{"filename":"{name}","status":"modified","additions":3,"deletions":0,"patch":"@@ -1,0 +1,3 @@\n+a\n+b\n+c"}}"#);
        let pages = format!("[{},{}]", patch("a.rs"), patch("b.rs"));
        let diff = parse_patches(pages.as_bytes(), DiffLimits { max_lines: 4, max_bytes: 1 << 20 }, false).unwrap();
        assert_eq!(diff.files[0].hunks[0].lines.len(), 3);
        assert_eq!(diff.files[1].hunks[0].lines.len(), 1);
        assert!(diff.truncated && diff.files[1].truncated);
    }

    #[test]
    fn patches_share_the_byte_limit() {
        // Each patch is 24 bytes; a 30-byte limit holds the first one whole
        // and the first line of the second.
        let patch = |name: &str| format!(r#"{{"filename":"{name}","status":"modified","additions":3,"deletions":0,"patch":"@@ -1,0 +1,3 @@\n+a\n+b\n+c"}}"#);
        let pages = format!("[{},{},{}]", patch("a.rs"), patch("b.rs"), patch("c.rs"));
        let diff = parse_patches(pages.as_bytes(), DiffLimits { max_lines: 1000, max_bytes: 30 }, false).unwrap();
        assert_eq!(diff.files.len(), 3, "every file is still listed");
        assert_eq!(diff.files[0].hunks[0].lines.len(), 3);
        assert!(diff.files[1].hunks.is_empty() && diff.files[1].truncated, "the hunk header alone shows no lines");
        assert!(diff.files[2].hunks.is_empty() && diff.files[2].truncated, "nothing is left for the third");
        assert!(diff.truncated);
        assert!(!diff.files[0].truncated);

        // Output cut at the byte limit mid-page: the whole pages are used.
        let cut = format!("[{}]\n[{},{}", patch("a.rs"), patch("b.rs"), &patch("c.rs")[..20]);
        let diff = parse_patches(cut.as_bytes(), DiffLimits::default(), true).unwrap();
        assert_eq!(diff.files.len(), 1);
        assert!(diff.truncated);
        assert!(parse_patches(cut.as_bytes(), DiffLimits::default(), false).is_err(), "not cut: a broken answer");
    }
}
