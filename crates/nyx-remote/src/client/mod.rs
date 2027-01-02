//! The side of the phone: [`pair`] once, then a [`Session`] whenever the app
//! is open.
//!
//! What goes to the app and comes from it (what [`pair`] gives, credentials,
//! events, replies and errors) can be written as JSON.

mod agent;
mod council;
mod dial;
mod error;
mod events;
mod findings;
mod git;
mod held;
mod look;
mod note;
mod pairing;
mod reader;
mod session;
mod tabs;
mod talks;
mod terminal;
mod upload;
mod usage;
mod workspaces;

pub use error::{ConnectError, PairError, RequestError};
pub use events::Event;
pub use pairing::{Paired, pair};
#[cfg(test)]
pub(crate) use events::Events;
#[cfg(test)]
pub(crate) use held::{Held, Outcome};
#[cfg(test)]
pub(crate) use session::connect_with;
pub use session::{Credentials, Pending, Session};
