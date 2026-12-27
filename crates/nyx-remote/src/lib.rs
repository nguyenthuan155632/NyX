//! A phone as a remote for NyX: it shows what runs in the windows on the Mac,
//! answers an agent that waits, and has the terminals of the panes.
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
mod client;
pub mod code;
mod delta;
mod frame;
mod id;
mod incoming;
mod key;
pub mod limits;
mod link;
mod model;
mod noise;
mod outbox;
mod preamble;
mod seal;
mod server;
mod spake;
mod sync;
mod term;
mod timed;
mod timing;
mod views;
mod wire;

#[cfg(test)]
mod tests;

pub use client::{ConnectError, Credentials, Event, PairError, Paired, RequestError, Session, pair};
pub use id::{DeviceId, Key};
pub use key::TermKey;
pub use link::{PairingLink, pairing_link, parse_pairing_link};
pub use model::{Kind, Layout, Pane, State, Tab, Window, Workspace};
pub use server::{Device, Host, Notice, Options, Pairing, Server, TermGone, TermInput};
pub use term::{CloseAnswer, TermColor, TermCursor, TermHistory, TermLine, TermRun, TermScreen, TermShape, TermStatus};
pub use wire::{Reply, Request, Welcome, feature};
