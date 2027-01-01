//! What the phone does with the tabs.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::agent::AgentStarted;
use crate::closing::Closing;
use crate::request::Request;
use crate::tabs::{NewSession, SessionOptions, TabCloseAnswer};

impl Session {
    /// What [`new_session`](Self::new_session) can be asked for now.
    pub fn session_options(&self, timeout: Duration) -> Result<SessionOptions, RequestError> {
        self.ask(Request::SessionOptions, timeout)
    }

    /// Open a tab with a program in it. The pane of it, which may be a shell for a moment
    /// before the program is there.
    pub fn new_session(&self, new: NewSession, timeout: Duration) -> Result<AgentStarted, RequestError> {
        self.ask(Request::NewSession(new), timeout)
    }

    /// Give a tab a name. With an empty one it has the title again that it makes itself.
    pub fn rename_tab(&self, tab: u64, name: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::RenameTab { tab, name: name.into() }, timeout)
    }

    /// Close a tab with all its panes. Without `force`, not when something runs in one.
    pub fn close_tab(&self, tab: u64, force: bool, timeout: Duration) -> Result<TabCloseAnswer, RequestError> {
        self.ask(Request::CloseTab { tab, force, listed: None }, timeout)
    }

    /// The same for a person who confirms what they were told. Without `listed`, not when
    /// something runs; with the one of that answer, not when something else does by now.
    pub fn close_tab_listed(&self, tab: u64, listed: Option<&str>, timeout: Duration) -> Result<Closing<TabCloseAnswer>, RequestError> {
        self.ask(Request::CloseTab { tab, force: listed.is_some(), listed: listed.map(Into::into) }, timeout)
    }
}
