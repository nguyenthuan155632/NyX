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
//! A review may have several [`Reviewer`]s. What each found stays theirs;
//! those that are probably one issue are only shown together ([`alike`]), and
//! what is made of a finding is kept beside it ([`standing`]). [`repair`]
//! writes the text that asks for the code to be mended.
//!
//! These reviews are NyX's own, also one of a pull request: which commits that
//! compares is all that is asked of GitHub ([`source::pull`]), and nothing is
//! ever written there, no review, no comment, and no file marked as viewed.

pub mod alike;
pub mod anchor;
pub mod attempt;
pub mod changes;
pub mod document;
mod finding;
pub mod filter;
mod item;
pub mod limits;
mod lines;
mod moved;
pub mod origin;
pub mod proof;
pub mod repair;
pub mod report;
mod review;
mod reviewer;
mod service;
mod sides;
pub mod source;
pub mod standing;
mod store;
pub mod swarm;
pub mod wire;

pub use alike::Groups;
pub use attempt::{Attempt, AttemptId, Outcome};
pub use anchor::{Anchor, Binding, DiffPlace, Place, Resolution};
pub use finding::{Category, Confidence, Finding, Location, Severity, Side, VERSION};
pub use item::{Item, Moved};
pub use origin::{Origin, Source, Target};
pub use review::{Comparison, Header, Pane, Review, ReviewId, Snapshot, State};
pub use reviewer::{By, FindingId, PERSON, Reviewer, Sender, Token};
pub use service::{Caller, Change, Handled, Service};
pub use standing::{Standing, Status, Verification};
pub use store::{NewReview, Published, Refusal, Reviews, Store};
