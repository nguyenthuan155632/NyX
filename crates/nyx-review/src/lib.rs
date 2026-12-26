//! Reviews that agents publish into NyX while they work: what a finding is,
//! where it points, and who may add to a review.
//!
//! No window, no socket and no thread is in here. An agent's command
//! ([`source`]) reads git where the agent works, ties each location of a
//! finding to the text it is about ([`anchor`]), and sends it as a [`wire`]
//! message. NyX hands the message to its [`Service`], which checks all of it
//! again and keeps it in a [`Store`]. Whoever shows a finding asks
//! [`source::check`] where it is now, and gets that place or none: a location
//! whose text is gone is [`Stale`](Resolution::Stale), never the nearest thing.
//!
//! These reviews are NyX's own, also one of a pull request: which commits that
//! compares is all that is asked of GitHub ([`source::pull`]), and nothing is
//! ever written there, no review, no comment, and no file marked as viewed.

pub mod anchor;
pub mod document;
mod finding;
pub mod filter;
pub mod limits;
mod moved;
pub mod origin;
mod review;
mod service;
mod sides;
pub mod source;
mod store;
pub mod wire;

pub use anchor::{Anchor, Binding, DiffPlace, Place, Resolution};
pub use finding::{Category, Confidence, Finding, Location, Severity, Side, VERSION};
pub use origin::{Origin, Source, Target};
pub use review::{Comparison, Header, Item, Moved, Pane, Publisher, Review, ReviewId, Snapshot, State, Status};
pub use service::{Change, Handled, Service};
pub use store::{NewReview, Published, Refusal, Reviews, Store};
