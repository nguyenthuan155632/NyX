//! Trees and the index compared entry by entry, by mode and id. Nothing here
//! reads a file of the working tree.

use std::path::PathBuf;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{broke_off, bytes_to_path, check_rev, records, text};
use crate::scratch::Scratch;

/// The most bytes read of such a list: about a million files.
const MAX_ENTRIES: usize = 128 << 20;

/// How long making a commit may take.
const SIGNING: Duration = Duration::from_secs(300);

/// What a tree or the index has at a path: git's mode, such as `100644`, and
/// the id.
pub(crate) type Entry = (String, String);

/// A path that two sides have differently. `None` where a side has nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub path: PathBuf,
    pub old: Option<Entry>,
    pub new: Option<Entry>,
    /// The index has the path in conflict; then `new` says nothing.
    pub unmerged: bool,
}

/// Parses `--raw -z --no-abbrev --no-renames`: `:mode mode id id status NUL
/// path NUL`. An error when any part is missing.
pub(crate) fn parse_changes(bytes: &[u8]) -> Result<Vec<Change>> {
    let mut parts = records(bytes)?;
    let mut all = Vec::new();
    while let Some(part) = parts.next() {
        let head = String::from_utf8_lossy(part.strip_prefix(b":").ok_or_else(broke_off)?).into_owned();
        let fields: Vec<&str> = head.split(' ').collect();
        let [old_mode, new_mode, old, new, status] = fields[..] else { return Err(broke_off()) };
        let path = parts.next().filter(|path| !path.is_empty()).ok_or_else(broke_off)?;
        let entry = |mode: &str, id: &str| (mode != "000000").then(|| (mode.to_string(), id.to_string()));
        all.push(Change { path: bytes_to_path(path), old: entry(old_mode, old), new: entry(new_mode, new), unmerged: status.starts_with('U') });
    }
    Ok(all)
}

/// Parses `ls-tree -z`: `mode type id TAB path NUL`.
pub(crate) fn parse_tree(bytes: &[u8]) -> Result<Vec<(PathBuf, Entry)>> {
    let entry = |record: &[u8]| {
        let tab = record.iter().position(|&b| b == b'\t').ok_or_else(broke_off)?;
        let head = String::from_utf8_lossy(&record[..tab]).into_owned();
        let mut fields = head.split(' ');
        let (Some(mode), Some(_), Some(id)) = (fields.next(), fields.next(), fields.next()) else { return Err(broke_off()) };
        Ok((bytes_to_path(&record[tab + 1..]), (mode.to_string(), id.to_string())))
    };
    records(bytes)?.map(entry).collect()
}

const RAW: [&str; 7] = ["--raw", "-z", "--no-abbrev", "--no-renames", "--no-ext-diff", "--no-relative", "--ignore-submodules=none"];

impl Repo {
    /// What differs from commit or tree `from` to `to`. A rename is both its
    /// names.
    pub(crate) fn tree_changes(&self, from: &str, to: &str) -> Result<Vec<Change>> {
        check_rev(from)?;
        check_rev(to)?;
        parse_changes(&self.read_at_most(MAX_ENTRIES).arg("diff").args(RAW).args([from, to, "--"]).run()?)
    }

    /// What is staged, against `from` or HEAD. A path that was only announced
    /// (`git add --intent-to-add`) has nothing staged, and is not in it.
    pub(crate) fn index_changes(&self, from: Option<&str>) -> Result<Vec<Change>> {
        if let Some(from) = from {
            check_rev(from)?;
        }
        parse_changes(&self.read_at_most(MAX_ENTRIES).args(["diff", "--cached"]).args(RAW).args(from).arg("--").run()?)
    }

    /// The files of the folder that are not as in the index of `scratch`, without
    /// those that are not there.
    pub(crate) fn unstaged_in(&self, scratch: &Scratch) -> Result<Vec<PathBuf>> {
        let git = self.read_at_most(MAX_ENTRIES).env("GIT_INDEX_FILE", scratch.index()).arg("diff");
        Ok(parse_changes(&git.args(RAW).args(["--diff-filter=d", "--"]).run()?)?.into_iter().map(|change| change.path).collect())
    }

    /// The commit that a full ref name such as `refs/heads/main` is at; `None`
    /// when there is no such ref.
    pub(crate) fn tip(&self, name: &str) -> Result<Option<String>> {
        check_rev(name)?;
        self.read().args(["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{name}^{{commit}}")]).output()?.line_if_any()
    }

    /// Makes a commit of a tree, with the identity of the person, and signed
    /// where commits are. Git's refusal is in what it printed.
    pub(crate) fn commit_tree(&self, tree: &str, parents: &[&str], message: &str) -> Result<crate::run::Output> {
        // `commit-tree` does not look at this setting by itself.
        let signs = self.read().args(["config", "--type=bool", "--get", "commit.gpgSign"]).output()?.line_if_any()?.as_deref() == Some("true");
        let mut git = self.quiet().arg("commit-tree").args(signs.then_some("-S"));
        for parent in parents {
            git = git.args(["-p", parent]);
        }
        // A window may ask for a passphrase: as long as somebody may take.
        git.arg(tree).stdin(message.as_bytes().to_vec()).timeout(SIGNING).output().map_err(|e| match e {
            Error::TimedOut => Error::Other("Signing the commit took too long and was stopped".into()),
            e => e,
        })
    }

    /// A message as `git commit` keeps it: without blank lines around it and
    /// spaces at the ends of its lines. Lines that begin with `#` stay.
    pub(crate) fn tidy(&self, message: &str) -> Result<String> {
        let out = self.read().arg("stripspace").stdin(message.as_bytes().to_vec()).run()?;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// The id of the tree of a commit.
    pub(crate) fn tree_of(&self, commit: &str) -> Result<String> {
        check_rev(commit)?;
        Ok(text(&self.read().args(["rev-parse", "--verify", "--end-of-options", &format!("{commit}^{{tree}}")]).run()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_whole_or_an_error() {
        let out = b":100644 000000 aa 00 D\0gone file\0:000000 100755 00 bb A\0n\xff\0:100644 000000 aa 00 U\0both\0";
        let changes = parse_changes(out).unwrap();
        assert_eq!(changes.len(), 3);
        assert_eq!((changes[0].old.clone(), changes[0].new.clone()), (Some(("100644".into(), "aa".into())), None));
        assert_eq!(changes[1].new, Some(("100755".into(), "bb".into())));
        assert!(changes[2].unmerged && !changes[1].unmerged);
        for cut in [&out[..out.len() - 1], &b":100644 000000 aa 00 D\0"[..], b"100644\0x\0", b":1 2 3\0x\0"] {
            assert!(parse_changes(cut).is_err());
        }
        assert_eq!(parse_tree(b"100644 blob aa\ta b\0").unwrap(), [(PathBuf::from("a b"), ("100644".into(), "aa".into()))]);
        assert!(parse_tree(b"100644 blob\0").is_err() && parse_tree(b"100644 blob aa\ta").is_err());
    }
}
