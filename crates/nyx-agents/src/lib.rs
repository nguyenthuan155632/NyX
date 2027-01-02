//! What a coding agent in a pane is doing, from what it tells of itself: the
//! events of its hooks, the state they add up to, the answer to what it asks,
//! and its transcript as a conversation. For Claude Code (`claude`) and Codex
//! (`codex`).
//!
//! No window, no socket and no thread is in here, and no process is started.
//! A hook of the agent hands its input to NyX, which reads it with [`hook`] and
//! gives it to the [`AgentState`] of the pane. What the person decides becomes
//! what the hook prints, or the keys to type ([`answer`]). The file the hook
//! named is followed by a [`transcript::Tail`] and read into the items of a
//! [`transcript::Conversation`]. [`setup`] writes the hooks into the settings of
//! both agents, and takes them out again.
//!
//! Nothing here trusts what it reads: a line that is not what it should be is
//! left out, a text that is too long is cut and says so, and no input makes any
//! of it panic.

pub mod answer;
pub mod commands;
pub mod hook;
pub mod info;
pub mod limits;
pub mod offer;
pub mod setup;
pub mod start;
pub mod state;
mod text;
pub mod transcript;

pub use answer::{Decision, Refused, is_current};
pub use hook::{Agent, HookEvent, Kind};
pub use info::Info;
pub use state::{AgentState, Ask, AskKind, Changed, Choice, SessionRef, Shown, Status};

/// A time, in milliseconds since 1970.
pub type Millis = u64;
