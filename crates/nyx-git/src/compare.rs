//! Two states of the repository compared as a whole: a branch against the
//! commit it left its base at, or what is staged or everything in the working
//! tree against HEAD, with the content of single files on either side. The
//! rule here: what is compared is named by full commit ids the caller got from
//! [`Repo::resolve`], [`Repo::head_commit`] and [`Repo::merge_base`], so a
//! branch that moves meanwhile cannot change what is read. Nothing here writes,
//! not even the index.

use std::io::Read;
use std::path::{Component, Path};

use crate::diff::{Diff, DiffLimits, mark_cut, parse_diff};
use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{bytes_to_path, check_rev, line, records};
use crate::status::DIFF_OPTIONS;

/// Most untracked files put into a working tree's diff. More than that is a
/// folder that should have been ignored.
const MAX_UNTRACKED: usize = 2000;
/// Most bytes read of the list of untracked files.
const MAX_LIST: usize = 32 << 20;

impl Repo {
    /// The commit HEAD is at; `None` before the first one.
    pub fn head_commit(&self) -> Result<Option<String>> {
        let head = self.read().args(["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).output()?.line_if_any()?;
        if head.is_none() {
            // A damaged branch says no more than that either, but fails here.
            self.current_branch()?;
        }
        Ok(head)
    }

    /// The branch HEAD is on; `None` when it is detached.
    pub fn head_branch(&self) -> Result<Option<String>> {
        self.current_branch()
    }

    /// The whole name of the ref that `rev` is, such as `refs/heads/main`;
    /// `None` when it is a revision but the name of none, as `main~1` is.
    pub fn ref_name(&self, rev: &str) -> Result<Option<String>> {
        check_rev(rev)?;
        let out = self.read().args(["rev-parse", "--verify", "--quiet", "--symbolic-full-name", "--end-of-options", rev]).output()?;
        let name = String::from_utf8_lossy(line(out.if_any()?.unwrap_or_default())).into_owned();
        Ok((!name.is_empty()).then_some(name))
    }

    /// The last commit two revisions have in common; `None` when their
    /// histories have none.
    pub fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>> {
        check_rev(a)?;
        check_rev(b)?;
        self.read().args(["merge-base", a, b]).output()?.line_if_any()
    }

    /// The first parent of commit `sha`; `None` for one that has none.
    pub fn parent(&self, sha: &str) -> Result<Option<String>> {
        check_rev(sha)?;
        self.read().args(["rev-parse", "--verify", "--quiet", &format!("{sha}^1^{{commit}}")]).output()?.line_if_any()
    }

    /// What changed from commit `from` to commit `to`, over all files.
    pub fn range_diff(&self, from: &str, to: &str, limits: DiffLimits) -> Result<Diff> {
        check_rev(from)?;
        check_rev(to)?;
        self.whole_diff(&[from, to], limits)
    }

    /// What is staged, against HEAD. Before the first commit all of it is
    /// added.
    pub fn staged_diff(&self, limits: DiffLimits) -> Result<Diff> {
        self.whole_diff(&["--cached"], limits)
    }

    /// Everything that differs from HEAD: staged and unstaged changes as one
    /// diff, then the untracked files as added ones. Before the first commit
    /// all of it is added.
    pub fn working_diff(&self, limits: DiffLimits) -> Result<Diff> {
        let from = match self.head_commit()? {
            Some(sha) => sha,
            None => self.empty_tree()?,
        };
        self.diff_since(&from, limits)
    }

    /// The same against commit `from`: all that was done since then, committed
    /// or not.
    pub fn diff_since(&self, from: &str, limits: DiffLimits) -> Result<Diff> {
        check_rev(from)?;
        let mut diff = self.whole_diff(&[from], limits)?;
        let mut lines: usize = diff.files.iter().flat_map(|f| &f.hunks).map(|h| h.lines.len()).sum();
        let mut bytes = 0;
        let list = self.read_at_most(MAX_LIST).args(["ls-files", "--others", "--exclude-standard", "-z"]).run()?;
        for (i, path) in records(&list)?.enumerate() {
            let left = DiffLimits { max_lines: limits.max_lines.saturating_sub(lines), max_bytes: limits.max_bytes.saturating_sub(bytes) };
            if diff.truncated || i >= MAX_UNTRACKED || left.max_lines == 0 || left.max_bytes == 0 {
                diff.truncated = true;
                break;
            }
            // One that went away since it was listed is not in the tree.
            let Ok(mut one) = self.untracked_diff(&bytes_to_path(path), left) else { continue };
            for hunk in one.files.iter().flat_map(|f| &f.hunks) {
                lines += hunk.lines.len();
                bytes += hunk.lines.iter().map(|l| l.text.len() + 1).sum::<usize>();
            }
            diff.truncated |= one.truncated;
            diff.files.append(&mut one.files);
        }
        Ok(diff)
    }

    /// The content of `path` (from the top folder) in commit `rev`; `None`
    /// when there is no such file in it. An error when it has more than `max`
    /// bytes.
    pub fn file_at(&self, rev: &str, path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
        check_rev(rev)?;
        let list = self.read().args(["ls-tree", "-z", "--full-tree", rev, "--"]).arg(path).run()?;
        // `<mode> <type> <id>\t<path>`: a folder is a tree, a submodule a commit.
        let Some(entry) = records(&list)?.next() else { return Ok(None) };
        let head = entry.split(|&b| b == b'\t').next().unwrap_or_default();
        let mut fields = head.split(|&b| b == b' ').skip(1);
        let (Some(b"blob"), Some(id)) = (fields.next(), fields.next()) else { return Ok(None) };
        self.blob(&String::from_utf8_lossy(id), path, max).map(Some)
    }

    /// The content of `path` (from the top folder) as it is staged; `None`
    /// when git does not track it, or it is in conflict. An error when it has
    /// more than `max` bytes.
    pub fn staged_file(&self, path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
        let list = self.read().args(["--literal-pathspecs", "ls-files", "--stage", "-z", "--"]).arg(path).run()?;
        // `<mode> <id> <stage>\t<path>`: a submodule has mode 160000.
        for entry in records(&list)? {
            let mut halves = entry.splitn(2, |&b| b == b'\t');
            let (Some(head), Some(name)) = (halves.next(), halves.next()) else { continue };
            let fields: Vec<&[u8]> = head.split(|&b| b == b' ').collect();
            if let [mode, id, b"0"] = fields[..]
                && mode != b"160000"
                && bytes_to_path(name) == path
            {
                return self.blob(&String::from_utf8_lossy(id), path, max).map(Some);
            }
        }
        Ok(None)
    }

    /// The content with the id `id`, which is of the file `path`.
    fn blob(&self, id: &str, path: &Path, max: usize) -> Result<Vec<u8>> {
        let out = self.read_at_most(max).args(["cat-file", "blob", id]).output()?;
        if out.truncated {
            return Err(too_long(path, max));
        }
        out.ok()?;
        Ok(out.stdout)
    }

    /// The content of `path` (from the top folder) in the working tree;
    /// `None` when there is no such file. A path that leaves the working tree,
    /// also through a link, has no file. An error when it has more than `max`
    /// bytes.
    pub fn working_file(&self, path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            return Ok(None);
        }
        let (Ok(root), Ok(full)) = (self.root().canonicalize(), self.root().join(path).canonicalize()) else { return Ok(None) };
        if !full.starts_with(&root) || !full.is_file() {
            return Ok(None);
        }
        let unread = |e: std::io::Error| Error::Other(format!("Could not read {}: {e}", path.display()));
        let mut content = Vec::new();
        std::fs::File::open(&full).map_err(unread)?.take(max as u64 + 1).read_to_end(&mut content).map_err(unread)?;
        if content.len() > max {
            return Err(too_long(path, max));
        }
        Ok(Some(content))
    }

    /// `git diff` between `sides` (one: against the working tree, or for
    /// `--cached` what is staged against HEAD).
    fn whole_diff(&self, sides: &[&str], limits: DiffLimits) -> Result<Diff> {
        let out = self.read_at_most(limits.max_bytes).arg("diff").args(DIFF_OPTIONS).args(sides).arg("--").output()?;
        out.ok()?;
        let mut diff = parse_diff(&out.stdout, limits);
        mark_cut(&mut diff, out.truncated);
        Ok(diff)
    }

    /// The id of the tree with nothing in it, which git knows without it
    /// being stored.
    fn empty_tree(&self) -> Result<String> {
        let out = self.read().args(["hash-object", "-t", "tree", "--stdin"]).stdin(Vec::new()).run()?;
        Ok(String::from_utf8_lossy(line(&out)).into_owned())
    }
}

fn too_long(path: &Path, max: usize) -> Error {
    Error::Other(format!("{} has more than {} KB", path.display(), max >> 10))
}
