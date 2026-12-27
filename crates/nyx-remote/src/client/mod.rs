//! The side of the phone: [`pair`] once, then a [`Session`] whenever the app
//! is open.
//!
//! What goes to the app and comes from it (what [`pair`] gives, credentials,
//! events, replies and errors) can be written as JSON.

mod dial;
mod error;
mod events;
mod pairing;
mod session;

pub use error::{ConnectError, PairError, RequestError};
pub use events::Event;
pub use pairing::{Paired, pair};
#[cfg(test)]
pub(crate) use session::connect_with;
pub use session::{Credentials, Session};
