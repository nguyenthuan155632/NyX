//! The folders whose projects a new session can begin in: each has a folder for every
//! project, and the Mac offers those without one of them being open.

use serde::{Deserialize, Serialize};

use crate::clip;
use crate::limits::{MAX_ID, MAX_LINE, MAX_WORKSPACES};

/// What the replies to `workspaces`, `workspace_add` and `workspace_remove` have: all of
/// them, as they are then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspaces {
    pub parents: Vec<WorkspaceParent>,
}

/// One of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceParent {
    /// What the Mac calls it, for `workspace_remove`.
    pub id: String,
    /// The path, such as `~/workspaces`. Only to be shown.
    pub label: String,
    pub from: WorkspaceFrom,
    /// How many folders it offers. None when it could not be looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<u32>,
    /// Why it offers none, or not all of them, in words for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Who named it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceFrom {
    /// The config file of NyX. Only there it is taken out again.
    Config,
    /// A phone.
    Phone,
}

impl Workspaces {
    pub(crate) fn tidy(mut self) -> Self {
        self.parents.retain_mut(|parent| {
            clip::text(&mut parent.label, MAX_LINE);
            clip::maybe(&mut parent.error, MAX_LINE);
            parent.id.len() <= MAX_ID
        });
        self.parents.truncate(MAX_WORKSPACES);
        self
    }
}
