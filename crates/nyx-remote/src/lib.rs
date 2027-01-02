//! A phone as a remote for NyX: it shows what runs in the windows on the Mac,
//! answers an agent that waits, and has the terminals of the panes, the
//! conversations of the agents, the repositories, the reviews and pictures of
//! what is on the Mac.
//!
//! Both ends are in here. NyX has the [`Server`] and is its [`Host`]; the
//! phone calls [`pair`] once, keeps what it gets, and opens a [`Session`] with
//! it from then on. What they say to each other is in [`wire`](Request) and
//! [`model`](Workspace), and `docs/remote.md` has all of it for whoever writes
//! another client.
//!
//! Four rules hold everywhere:
//!
//! - Nothing but the preamble and one status byte is ever sent in the clear,
//!   and neither has a secret in it.
//! - A peer from a public address is dropped before a byte of it is read.
//! - The key of a device is sent once, as it is paired, inside the channel
//!   that the code made.
//! - No phone holds up NyX or another phone: each has threads of its own and a
//!   queue with an end.
//!
//! There is no async runtime, only threads, and nothing here is for one
//! system: it is the same code on the Mac and on Android.

mod address;
mod agent;
mod agent_command;
mod agent_news;
mod agent_notes;
mod agent_tidy;
mod base64;
mod client;
mod clip;
mod closing;
pub mod code;
mod council;
mod council_steps;
mod council_taps;
mod delta;
mod file_name;
mod findings;
mod frame;
mod git;
mod id;
mod incoming;
mod key;
mod latest;
pub mod limits;
mod link;
mod loaded;
mod look;
mod measure;
mod model;
mod noise;
mod note;
mod outbox;
mod picture;
mod preamble;
mod request;
mod seal;
mod server;
mod spake;
mod sync;
mod tabs;
mod term;
mod term_picture;
mod timed;
mod timing;
mod topic;
mod upload;
mod upload_limits;
mod usage;
mod views;
mod whose;
mod wire;
mod workspaces;

#[cfg(test)]
mod tests;

pub use agent::{
    AgentAsk, AgentChange, AgentChoice, AgentFile, AgentInfo, AgentItem, AgentNotice, AgentNoticeKind, AgentOption, AgentPage, AgentPermission, AgentPicture, AgentStarted, AgentStatus, AgentStep, AgentView, AskedBy, EditKind, EditLine,
    PictureSource, StepDetail, StepKind, SubAgent, SubState,
};
pub use agent_command::{AgentCommand, AgentCommands, CommandOpens, CommandSource};
pub use client::{ConnectError, Credentials, Event, PairError, Paired, Pending, RequestError, Session, pair};
pub use closing::Closing;
pub use council::CouncilAnswer;
pub use council_steps::{CouncilStep, CouncilStepped};
pub use council_taps::{CouncilTap, CouncilTaps, TapState};
pub use findings::{AgentTarget, Finding, FindingCheck, FindingLines, FindingRepair, FindingSide, FindingStatus, Review, ReviewState, Severity};
pub use git::{ChangeKind, ChangedFile, CommitAnswer, CommitDone, DiffLine, DiscardKind, FileDiff, GitDiscarded, GitRefusal, GitStatus, Hunk, LineKind, Repo};
pub use id::{DeviceId, Key};
pub use key::TermKey;
pub use link::{PairingLink, pairing_link, parse_pairing_link};
pub use loaded::Loaded;
pub use look::{LookAct, LookKey, LookKind, LookNav, LookOffer, LookTarget, Shot};
pub use model::{Kind, Layout, Pane, State, Tab, Window, Workspace};
pub use note::{Note, PhoneNote};
pub use picture::{Mime, Picture, Size};
pub use request::Request;
pub use server::{AgentAnswer, AgentGone, Device, FindingMark, Host, Notice, Options, Pairing, Server, TermGone, TermInput, Upload, UploadIs};
pub use tabs::{NewSession, SessionFolder, SessionModel, SessionOptions, SessionProgram, TabCloseAnswer};
pub use term::{CloseAnswer, TermColor, TermCursor, TermHistory, TermLine, TermRun, TermScreen, TermShape, TermStatus};
pub use term_picture::{TermClip, TermLeftOut, TermPicture};
pub use upload::{UploadBegun, UploadKind, Uploaded};
pub use upload_limits::UploadLimits;
pub use usage::{ProgramUsage, Usage, UsageFrom, UsageWindow};
pub use wire::{Reply, Welcome, feature};
pub use workspaces::{WorkspaceFrom, WorkspaceParent, Workspaces};
