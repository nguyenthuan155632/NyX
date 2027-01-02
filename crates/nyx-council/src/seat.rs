//! Seats, and who sits in them one after another.

use serde::{Deserialize, Serialize};

use crate::ids::{Millis, SeatId, none};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Claude,
    Codex,
}

impl AgentKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    pub fn company(self) -> Company {
        match self {
            Self::Claude => Company::Anthropic,
            Self::Codex => Company::OpenAi,
        }
    }
}

/// Who gets what an agent reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Company {
    Anthropic,
    OpenAi,
}

/// How sure it is who speaks. The later, the surer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sure {
    /// By its own word only, which anyone can give.
    Typed,
    /// The process at the other end.
    Process,
    /// What the client program itself says.
    #[default]
    Client,
}

impl Sure {
    pub fn is_sure(self) -> bool {
        self != Self::Typed
    }
}

/// What someone knew when it came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Knowledge {
    #[default]
    NewSession,
    TalkedFor {
        minutes: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occupant {
    pub agent: AgentKind,
    /// The only lasting name of it. Of Claude Code it is the session id of the
    /// hooks. Of Codex it is the `threadId`, and never the `sessionId`: a
    /// subagent of Codex has the session id of its parent and a thread of its
    /// own.
    pub session: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub folder: String,
    #[serde(default, skip_serializing_if = "none")]
    pub knew: Knowledge,
    /// Another address is set for its client, so the company is not known.
    #[serde(default, skip_serializing_if = "none")]
    pub elsewhere: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub since: Millis,
}

impl Occupant {
    pub fn company(&self) -> Option<Company> {
        (!self.elsewhere).then(|| self.agent.company())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeatState {
    #[default]
    Invited,
    Present,
    /// Its process or session ended. It may come back.
    Gone,
    /// Detached. What it signed stays as history.
    Left,
}

/// For one seat, one program and ten minutes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub code: String,
    pub until: Millis,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub id: SeatId,
    pub agent: AgentKind,
    #[serde(default)]
    pub state: SeatState,
    /// One after another; the last one sits there.
    #[serde(default, skip_serializing_if = "none")]
    pub occupants: Vec<Occupant>,
    #[serde(default, skip_serializing_if = "none")]
    pub sure: Sure,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<Invitation>,
}

impl Seat {
    pub fn occupant(&self) -> Option<&Occupant> {
        self.occupants.last()
    }

    pub fn is_present(&self) -> bool {
        self.state == SeatState::Present
    }

    /// If it may still be asked something.
    pub fn is_member(&self) -> bool {
        self.state != SeatState::Left
    }

    /// Which of its occupants sits there, from 0.
    pub fn who(&self) -> usize {
        self.occupants.len().saturating_sub(1)
    }
}
