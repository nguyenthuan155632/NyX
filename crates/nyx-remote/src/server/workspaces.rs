//! The folders with the projects of the person, checked before the host is asked.

use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip::check;
use crate::limits::{MAX_ID, MAX_WORKSPACE_PATH};
use crate::workspaces::Workspaces;

pub(crate) const NO_WORKSPACES: &str = "this NyX has no folders with projects to choose";

fn told(all: Result<Workspaces, String>) -> Outcome {
    value(all?.tidy())
}

pub(crate) fn list(shared: &Shared) -> Outcome {
    told(shared.host.workspaces())
}

/// Whether the path is one that may be added is for the host to say: only it has the disk.
pub(crate) fn add(shared: &Shared, path: &str) -> Outcome {
    check("path", path, MAX_WORKSPACE_PATH)?;
    told(shared.host.workspace_add(path))
}

pub(crate) fn remove(shared: &Shared, workspace: &str) -> Outcome {
    check("name of the folder", workspace, MAX_ID)?;
    told(shared.host.workspace_remove(workspace))
}
