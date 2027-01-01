//! What a phone does with the tabs: a new one with a program of its choice in it, and the
//! menu of one that is there.

use serde::{Deserialize, Serialize};

use crate::clip;
use crate::limits::{MAX_FOLDERS, MAX_ID, MAX_LINE, MAX_LIST_BYTES, MAX_MODELS, MAX_OPTIONS};

/// What the reply to `session_options` has: everything that `new_session` can be asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionOptions {
    pub folders: Vec<SessionFolder>,
    pub programs: Vec<SessionProgram>,
}

/// A folder that a session can begin in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionFolder {
    /// What the Mac calls it. It is no path, and good for nothing else.
    pub id: String,
    /// The path as the workspace shows it, such as `~/work/shop`. Only to be shown.
    pub label: String,
    /// A pane is open there, or in the repository that it is the top of.
    #[serde(default, skip_serializing_if = "is_false")]
    pub open: bool,
    /// When a phone began a session there last, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
}

/// A program that can run in it. A list that is empty is left out: the phone offers
/// nothing there, and sends nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionProgram {
    /// `shell`, `claude` or `codex`.
    pub program: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<SessionModel>,
    /// In the words that the info of an agent has, as are the modes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionModel {
    /// What is sent.
    pub id: String,
    /// What is shown.
    pub name: String,
}

/// What a phone wants in a new tab. All but the texts for an agent is out of
/// [`SessionOptions`], and the host has to see that it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewSession {
    /// The id of the window that gets the tab.
    pub window: u64,
    /// The `id` of a [`SessionFolder`].
    pub folder: String,
    pub program: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// What the agent is told first, once it reads what is typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

/// What came of closing a tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TabCloseAnswer {
    Closed,
    /// It was not closed: something still runs in it.
    Running {
        /// What, as far as its names are known, pane for pane.
        commands: Vec<String>,
        /// How many more there are whose name is not.
        #[serde(default, skip_serializing_if = "is_none")]
        others: u32,
    },
}

fn is_none(count: &u32) -> bool {
    *count == 0
}

fn is_false(is: &bool) -> bool {
    !is
}

impl SessionOptions {
    pub(crate) fn tidy(mut self) -> Self {
        // An id cannot be cut: that would be another.
        self.folders.retain_mut(|folder| {
            clip::text(&mut folder.label, MAX_LINE);
            folder.id.len() <= MAX_ID
        });
        clip::first(&mut self.folders, MAX_FOLDERS, MAX_LIST_BYTES);
        for program in &mut self.programs {
            program.models.retain_mut(|model| {
                clip::text(&mut model.name, MAX_LINE);
                model.id.len() <= MAX_ID
            });
            program.models.truncate(MAX_MODELS);
        }
        self
    }
}

impl TabCloseAnswer {
    pub(crate) fn tidy(mut self) -> Self {
        if let Self::Running { commands, others } = &mut self {
            for command in commands.iter_mut() {
                clip::text(command, MAX_LINE);
            }
            *others += commands.len().saturating_sub(MAX_OPTIONS) as u32;
            commands.truncate(MAX_OPTIONS);
        }
        self
    }
}
