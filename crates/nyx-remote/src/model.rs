//! What a phone is shown of NyX: the windows, their tabs, and what each pane
//! is doing.
//!
//! The names of the fields are the protocol, and a phone reads them as they
//! are here. A field that is added is passed over by an older phone. A new
//! [`Kind`], [`State`] or form of [`Layout`] is not: it needs a new version of
//! the protocol.

use serde::{Deserialize, Serialize};

use crate::agent::{AgentAsk, AgentInfo};

/// Everything a phone is shown, at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub windows: Vec<Window>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub id: u64,
    /// As the person counts the windows, from 1.
    pub number: u32,
    pub tabs: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub id: u64,
    pub title: String,
    /// It has a name of its own, and `title` is that. Left out when it makes the title itself.
    #[serde(default, skip_serializing_if = "is_not")]
    pub named: bool,
    pub folder: Option<String>,
    pub branch: Option<String>,
    pub layout: Layout,
    /// The panes that `layout` names.
    pub panes: Vec<Pane>,
}

fn is_not(this: &bool) -> bool {
    !this
}

/// How the panes of a tab share its room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Layout {
    /// The pane with this id has all of it.
    Pane { pane: u64 },
    /// Two parts. With `vertical` they are side by side, `first` on the left;
    /// without, `first` is above. `ratio` is the share of `first`, from 0 to 1.
    Split { vertical: bool, ratio: f32, first: Box<Layout>, second: Box<Layout> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    pub state: State,
    /// More on what it does, such as the command that runs.
    pub detail: Option<String>,
    /// When it came to be in this state, in seconds since 1970.
    pub since: Option<u64>,
    /// What an agent asks, while it is [`State::Waiting`].
    pub question: Option<String>,
    /// The same with what can be answered, when that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask: Option<AgentAsk>,
    /// Of an agent: its model and how full its context is. The rest is with its
    /// conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<AgentInfo>,
}

impl Workspace {
    /// The same as it is sent.
    pub(crate) fn tidy(mut self) -> Self {
        for pane in self.windows.iter_mut().flat_map(|window| &mut window.tabs).flat_map(|tab| &mut tab.panes) {
            pane.ask = pane.ask.take().and_then(AgentAsk::tidy);
            pane.info = pane.info.take().map(AgentInfo::tidy);
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Shell,
    Command,
    Agent,
    Web,
    Editor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Idle,
    Running,
    Working,
    /// An agent asks something and goes on once it is answered.
    Waiting,
    Finished,
    Failed,
}
