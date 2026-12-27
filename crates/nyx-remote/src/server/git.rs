//! What a phone does with the repositories, checked before the host is asked.

use serde_json::Value;

use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::{self, check};
use crate::git::{GitRefusal, tidy_repos};
use crate::limits::{MAX_FILES, MAX_LINE, MAX_PATH, MAX_REPLY, MAX_WORDS};
use crate::topic::Topic;

pub(crate) const NO_GIT: &str = "this NyX does not show repositories";

pub(crate) fn repos(shared: &Shared) -> Outcome {
    shared.host.git_repos().map(tidy_repos).and_then(value)
}

pub(crate) fn status(shared: &Shared, repo: &str) -> Outcome {
    known(repo)?;
    value(shared.host.git_status(repo)?.tidy())
}

pub(crate) fn known(repo: &str) -> Result<(), String> {
    check("name of the repository", repo, MAX_PATH)
}

/// Those who watch it are sent what is different before anybody says that it is.
pub(crate) fn refresh(shared: &Shared, repo: &str) -> Outcome {
    known(repo)?;
    shared.host.git_refresh(repo)?;
    changed(shared, repo);
    Ok(Value::Null)
}

/// `repo` may be different, and so may what the list says of it.
pub(crate) fn changed(shared: &Shared, repo: &str) {
    shared.git.changed(&Topic::GitStatus(repo.into()));
    shared.git.changed(&Topic::GitRepos);
}

pub(crate) fn diff(shared: &Shared, repo: &str, path: &str, staged: bool) -> Outcome {
    known(repo)?;
    check("path", path, MAX_PATH)?;
    value(shared.host.git_diff(repo, path, staged)?.tidy())
}

/// Stage these, or take them back.
pub(crate) fn stage(shared: &Shared, repo: &str, paths: &[String], staged: bool) -> Outcome {
    known(repo)?;
    if paths.is_empty() || paths.len() > MAX_FILES {
        return Err(format!("from 1 to {MAX_FILES} files can be named at once, not {}", paths.len()));
    }
    paths.iter().try_for_each(|path| check("path", path, MAX_PATH))?;
    let host = &shared.host;
    if staged { host.git_stage(repo, paths) } else { host.git_unstage(repo, paths) }.map(Value::from)
}

pub(crate) fn commit(shared: &Shared, repo: &str, message: &str) -> Outcome {
    known(repo)?;
    check("message", message, MAX_REPLY)?;
    value(shared.host.git_commit(repo, message)?.tidy())
}

pub(crate) fn write_message(shared: &Shared, repo: &str, gone: &dyn Fn() -> bool) -> Outcome {
    known(repo)?;
    let mut message = shared.host.git_write_message(repo, gone)?;
    clip::text(&mut message, MAX_REPLY);
    value(message)
}

pub(crate) fn ask_to_mend(shared: &Shared, repo: &str, refusal: &GitRefusal) -> Outcome {
    known(repo)?;
    check("refusal", &refusal.what, MAX_LINE)?;
    check("refusal", &refusal.words, MAX_WORDS)?;
    shared.host.git_ask_to_mend(repo, refusal).map(Value::from)
}
