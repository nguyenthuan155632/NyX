//! A commit whose refusal is told in full: in which of the ways that a person
//! can do something about, and what git or a hook printed.
//! [`Repo::commit`](crate::Repo::commit) has only the short message of an
//! [`Error`].

use std::os::unix::fs::PermissionsExt;

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::Output;
use crate::turns;

/// What came of a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Committed {
    /// Its SHA.
    Done(String),
    Refused(CommitRefusal),
}

/// Why there is no commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRefusal {
    pub why: NotCommitted,
    /// All that was printed, as it was.
    pub words: String,
}

/// The kinds of a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCommitted {
    NothingStaged,
    /// Git does not know whose commit it is.
    NoIdentity,
    /// Files have conflicts that are not resolved.
    Conflicts,
    /// A hook ended with an error.
    Hook,
    /// Git did, for another reason.
    Other,
}

/// The hooks that can refuse a commit.
const HOOKS: [&str; 3] = ["pre-commit", "prepare-commit-msg", "commit-msg"];

impl Repo {
    /// Commits what is staged, as [`commit`](Repo::commit) does. That git or a
    /// hook refuses is no error, but told with all that it printed.
    pub fn try_commit(&self, message: &str) -> Result<Committed> {
        if message.trim().is_empty() {
            return Err(Error::Other("The commit message is empty".into()));
        }
        let turn = turns::commit(self.git_dir());
        let out = self.write().args(["commit", "--quiet", "--cleanup=whitespace", "--file=-"]).stdin(message.as_bytes().to_vec()).output()?;
        drop(turn);
        if !out.status.success() {
            return Ok(Committed::Refused(CommitRefusal { why: why(&out, || self.has_commit_hook()), words: words(&out) }));
        }
        let sha = self.read().args(["rev-parse", "--verify", "HEAD"]).run()?;
        Ok(Committed::Done(String::from_utf8_lossy(&sha).trim_end().to_string()))
    }

    fn has_commit_hook(&self) -> bool {
        let runs = |hook: &str| {
            let path = self.read().args(["rev-parse", "--git-path", &format!("hooks/{hook}")]).run().ok()?;
            let path = self.root().join(String::from_utf8_lossy(&path).trim_end_matches('\n'));
            Some(std::fs::metadata(path).ok()?.permissions().mode() & 0o111 != 0)
        };
        HOOKS.into_iter().any(|hook| runs(hook) == Some(true))
    }
}

fn why(out: &Output, has_hook: impl Fn() -> bool) -> NotCommitted {
    // Git says this one on stdout, where hooks print nothing: git gives them
    // stderr for both.
    let has = |bytes: &[u8], needles: &[&str]| needles.iter().any(|n| String::from_utf8_lossy(bytes).contains(n));
    if has(&out.stdout, &["nothing to commit", "no changes added to commit", "nothing added to commit"]) {
        NotCommitted::NothingStaged
    } else if out.status.code() == Some(1) && has_hook() {
        // What fails in git itself ends with 128.
        NotCommitted::Hook
    } else if has(&out.stderr, &["Please tell me who you are", "unable to auto-detect email address", "empty ident name", "no email was given", "no name was given"]) {
        NotCommitted::NoIdentity
    } else if has(&out.stderr, &["unmerged files", "unresolved conflict"]) {
        NotCommitted::Conflicts
    } else {
        NotCommitted::Other
    }
}

pub(crate) fn words(out: &Output) -> String {
    let texts = [&out.stdout, &out.stderr].map(|bytes| String::from_utf8_lossy(bytes).trim_end().to_string());
    texts.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n")
}
