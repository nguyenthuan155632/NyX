//! The rules of a Council: two to five coding agents that think about one
//! objective, decide with the person, and build it.
//!
//! Everything that happens is an [`Event`], one line of a log, and everything
//! that is shown is a fold over that list:
//!
//! - [`Council::decide`] has all the rules. What someone wants becomes events,
//!   or a [`Refusal`]; nothing has changed yet when it returns.
//! - [`Council::apply`] has none. It believes the log.
//! - [`Council::wants`] names what has to be done outside afterwards: ring,
//!   show, ask the person, join, land.
//! - [`Council::visible_to`] is the one way to a text. Who writes an answer
//!   gets a [`Visible`], and never the state.
//! - [`Council::at`] is a moment of the past. It can be drawn and nothing else.
//! - [`wire`] is the same as JSON: what an agent sends and gets, and what a
//!   phone does.
//!
//! No file, no clock, no thread and no random number is in here: the time and
//! new names come in as arguments. So every rule is tested without an app.

mod act;
mod actor;
mod again;
mod apply;
mod blind;
mod branch;
mod canon;
mod claim;
mod council;
mod decide;
mod decision;
mod envelope;
mod event;
mod evidence;
mod guard;
mod ids;
mod inbox;
mod joinable;
mod limits;
pub mod log;
pub mod memory;
mod moves;
mod needs;
mod nfc;
mod notice;
mod ops;
mod past;
mod plan;
mod refs;
mod refusal;
mod seat;
mod stance;
mod state;
mod task;
mod turn;
mod visible;
mod wants;
mod what;
mod whose;
pub mod wire;
mod word;
mod work;

pub use act::{Act, Do, Links, Point, Rev, Signature, Start, Whose, Words, named};
pub use actor::{Actor, Speaker};
pub use blind::*;
pub use branch::*;
pub use canon::{FORM, canonical, hash};
pub use claim::*;
pub use council::{Council, Counts, Head};
pub use decision::*;
pub use envelope::*;
pub use event::{Body, Event, VERSION, Wants};
pub use evidence::*;
pub use guard::clean;
pub use ids::*;
pub use inbox::{
    Beside, CancelWhy, Inbox, Item, ItemState, MANY, PAGE, PAGE_CHARS, Page, STILL, What,
};
pub use joinable::{NotReady, joined, may_join};
pub use limits::*;
pub use log::{Log, Unread};
pub use moves::*;
pub use needs::Need;
pub use notice::{Notice, is_path, is_typed};
pub use ops::Answers;
pub use past::*;
pub use plan::{Look, PlanRevision, Standing, above, below, left_out, tasks_in};
pub use refs::*;
pub use refusal::{Code, Refusal};
pub use seat::*;
pub use stance::*;
pub use state::*;
pub use task::*;
pub use turn::*;
pub use visible::{NoteSeen, Reader, Visible};
pub use wants::{Effect, Overdue, Want};
pub use word::*;
pub use work::*;
