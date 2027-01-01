//! What the phone does with the folders that have the projects of the person.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::request::Request;
use crate::workspaces::Workspaces;

impl Session {
    /// The folders whose projects a new session can begin in.
    pub fn workspaces(&self, timeout: Duration) -> Result<Workspaces, RequestError> {
        self.ask(Request::Workspaces, timeout)
    }

    /// Add the one at `path`, as the person typed it: from `~/` or from `/`.
    pub fn workspace_add(&self, path: &str, timeout: Duration) -> Result<Workspaces, RequestError> {
        self.ask(Request::WorkspaceAdd { path: path.into() }, timeout)
    }

    /// Take out the one with this id, which a phone added.
    pub fn workspace_remove(&self, workspace: &str, timeout: Duration) -> Result<Workspaces, RequestError> {
        self.ask(Request::WorkspaceRemove { workspace: workspace.into() }, timeout)
    }
}
