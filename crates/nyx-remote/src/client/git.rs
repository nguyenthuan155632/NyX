//! What a phone does with the repositories, each a request and its reply.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::git::{CommitAnswer, FileDiff, GitDiscarded, GitRefusal, GitStatus, Repo};
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`]. `repo` is the id of a
/// repository.
impl Session {
    /// The repositories of the open tabs.
    pub fn git_repos(&self, timeout: Duration) -> Result<Vec<Repo>, RequestError> {
        self.ask(Request::GitRepos, timeout)
    }

    /// What changed in `repo`.
    pub fn git_status(&self, repo: &str, timeout: Duration) -> Result<GitStatus, RequestError> {
        self.ask(Request::GitStatus { repo: repo.into() }, timeout)
    }

    /// Have the Mac read it again, and wait until it has. Who watches `repo` is
    /// sent what is different, and nothing when it is the same.
    pub fn git_refresh(&self, repo: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitRefresh { repo: repo.into() }, timeout)
    }

    /// What changed in the file at `path`: what is staged of it, or what is not.
    pub fn git_diff(&self, repo: &str, path: &str, staged: bool, timeout: Duration) -> Result<FileDiff, RequestError> {
        self.ask(Request::GitDiff { repo: repo.into(), path: path.into(), staged }, timeout)
    }

    pub fn git_stage(&self, repo: &str, paths: &[String], timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitStage { repo: repo.into(), paths: paths.into() }, timeout)
    }

    pub fn git_unstage(&self, repo: &str, paths: &[String], timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitUnstage { repo: repo.into(), paths: paths.into() }, timeout)
    }

    /// Discard what is not staged of these files, and remove those that are new.
    /// All of them or none.
    pub fn git_discard(&self, repo: &str, paths: &[String], timeout: Duration) -> Result<GitDiscarded, RequestError> {
        self.ask(Request::GitDiscard { repo: repo.into(), paths: paths.into() }, timeout)
    }

    /// Take a discard back, with the `undo` of its reply.
    pub fn git_undo_discard(&self, repo: &str, undo: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitUndoDiscard { repo: repo.into(), undo: undo.into() }, timeout)
    }

    /// Commit what is staged. That git or a hook refuses is no error but a
    /// [`CommitAnswer::Refused`]. With hooks it may take minutes; without a
    /// reply in time the Mac goes on with it.
    pub fn git_commit(&self, repo: &str, message: &str, timeout: Duration) -> Result<CommitAnswer, RequestError> {
        self.ask(Request::GitCommit { repo: repo.into(), message: message.into() }, timeout)
    }

    /// Have the agent there write a message for what is staged. It may take as
    /// long as an agent does.
    pub fn git_write_message(&self, repo: &str, timeout: Duration) -> Result<String, RequestError> {
        self.ask(Request::GitWriteMessage { repo: repo.into() }, timeout)
    }

    /// Hand `refusal` to the agent there, to mend it.
    pub fn git_ask_to_mend(&self, repo: &str, refusal: &GitRefusal, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitAskToMend { repo: repo.into(), refusal: refusal.clone() }, timeout)
    }

    /// Hear of `repo` now and whenever it changes, with an
    /// [`Event::GitStatus`](crate::Event::GitStatus), or without one of the
    /// repositories there are, with an
    /// [`Event::GitRepos`](crate::Event::GitRepos). After an error it is not
    /// watched.
    pub fn git_watch(&self, repo: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitWatch { repo: repo.map(Into::into) }, timeout)
    }

    /// Hear no more of it, from now on and whatever comes of this.
    pub fn git_unwatch(&self, repo: Option<&str>, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::GitUnwatch { repo: repo.map(Into::into) }, timeout)
    }
}
