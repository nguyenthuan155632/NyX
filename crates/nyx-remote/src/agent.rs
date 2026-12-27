//! The conversation of an agent, as a phone reads it: what was asked, what the
//! agent said and did, and what it wants to know.
//!
//! As in [`model`](crate::Workspace), the names of the fields are the protocol.
//! What is as usual is left out. A new status, item, detail or ask is not
//! understood by the apps that are installed.

use serde::{Deserialize, Serialize};

/// What the agent is doing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum AgentStatus {
    /// The conversation is being read.
    #[default]
    Loading,
    /// It runs, and nothing was asked of it yet.
    Ready,
    /// `activity` is what it does at this moment, such as "Editing main.rs".
    Working {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activity: Option<String>,
    },
    Waiting,
    Finished,
    /// Its process ended. `reason` is one or two whole sentences.
    Stopped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// There is no connection, and `last` is what it did before. Only the app
    /// on the phone says this, to itself.
    ReadOnly {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last: Option<Box<AgentStatus>>,
    },
    /// No conversation can be read for this pane.
    Unavailable,
}

/// A part of a conversation. It keeps its id when it changes, and no other of
/// the same conversation has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AgentItem {
    /// What the person asked for. The text may be empty when there are pictures.
    Prompt {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pictures: Vec<AgentPicture>,
    },
    /// What the agent says.
    Message { id: String, markdown: String },
    /// Something the agent did.
    Step(AgentStep),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentStep {
    pub id: String,
    pub kind: StepKind,
    /// Such as "Read 3 files".
    pub title: String,
    /// Such as the folder of the files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    /// How a command ended, in a word or two: "1 failed".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub failed: bool,
    /// The few lines of output that matter. They may have colour codes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    /// Never sent with a conversation: a phone asks for it with
    /// [`Request::AgentDetail`](crate::Request::AgentDetail), and keeps it here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<StepDetail>,
    /// What it read, or what its tool gave back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<AgentPicture>,
}

/// That there is a picture. A phone asks for it with
/// [`Request::AgentPicture`](crate::Request::AgentPicture).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPicture {
    /// No other of the same item has it.
    pub id: String,
    /// Such as the name of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub source: PictureSource,
    /// In pixels, when that is known before the picture is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

/// How a picture came into a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureSource {
    /// The person put it into a prompt.
    Prompt,
    /// The agent read a file.
    Read,
    /// A tool gave it back.
    Tool,
    /// The same, and it is of a screen or a page.
    Screenshot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepKind {
    Read,
    Edit,
    Run,
    Search,
    #[default]
    Other,
}

/// All there is to see of a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum StepDetail {
    Diff { lines: Vec<EditLine> },
    /// What a command printed. It may have the colour codes of a terminal.
    Output { text: String },
}

/// One line of an edit. `number` is its line in the new file, or in the old
/// one when it was removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditLine {
    pub kind: EditKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditKind {
    Same,
    Added,
    Removed,
    /// Lines are left out here.
    Gap,
}

/// Something only the person can answer. The `id` names this one, so that an
/// answer never reaches the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AgentAsk {
    /// Whether it may do something.
    Permission(AgentPermission),
    /// Which of some it should take.
    Choice(AgentChoice),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPermission {
    pub id: String,
    pub question: String,
    /// The tool it wants to use, as the agent calls it: "Bash".
    pub tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// What it does cannot be undone.
    #[serde(default, skip_serializing_if = "is_false")]
    pub risky: bool,
    /// When it began to wait, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentChoice {
    pub id: String,
    pub question: String,
    pub options: Vec<AgentOption>,
    /// When it began to wait, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What an agent runs with, as far as the Mac knows it. What is not known is not there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentInfo {
    /// As a person calls it: "Opus 5.6".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How hard it thinks, as the agent calls it: "high".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// How full its context is, from 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_pct: Option<u8>,
    /// What the session cost so far, as it is to be shown: "$0.32".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    /// What it may do unasked: "default", "plan", "accept edits", "bypass permissions".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The folder it works in, with `~` for the home folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// A conversation, at one moment: the newest of its items, the oldest of them
/// first, and what the agent wants now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentView {
    pub status: AgentStatus,
    pub items: Vec<AgentItem>,
    pub ask: Option<AgentAsk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<AgentInfo>,
}

/// Items from before those of a view, the oldest first. `more` when there are
/// others before them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentPage {
    pub items: Vec<AgentItem>,
    pub more: bool,
}

/// What became different in a conversation. What is `None` or empty stayed as
/// it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentChange {
    pub status: Option<AgentStatus>,
    /// `Some(None)` when the agent asks nothing any more.
    pub ask: Option<Option<AgentAsk>>,
    /// All of what it runs with, or `Some(None)` when nothing is known any more.
    pub info: Option<Option<AgentInfo>>,
    /// Items that are new, in their order after all there are, and items that
    /// are different now, all of each. One with an id that is there takes the
    /// place of that one.
    pub upserts: Vec<AgentItem>,
    /// The pane has another conversation now. None of the items from before
    /// are in it, and `upserts` are all there are.
    pub reset: bool,
}

pub(crate) fn is_false(value: &bool) -> bool {
    !value
}
