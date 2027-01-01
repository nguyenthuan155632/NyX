//! What a phone does with the terminals: each request about one, and the words
//! in which the host is asked.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::pump::{self, fits};
use super::shared::Shared;
use super::terms::Viewer;
use crate::clip::{self, check};
use crate::key::TermKey;
use crate::limits::{MAX_HISTORY, MAX_ID, MAX_PASTED, MAX_PICTURE_ID, MAX_SIDE, MAX_TERMS, MAX_TYPED};
use crate::outbox::Outbox;
use crate::picture;
use crate::term::TermStatus;

/// Why there is no screen of a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermGone {
    /// This NyX does not show terminals to a phone.
    Unsupported,
    /// There is no such pane, or no terminal in it.
    Closed,
    /// There is nothing to show, and why.
    Failed(String),
}

/// What a phone puts into a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermInput {
    /// Text as it was typed, at most [`MAX_TYPED`](crate::limits::MAX_TYPED)
    /// bytes.
    Type(String),
    Key { key: TermKey, ctrl: bool, alt: bool, shift: bool },
    /// Text from elsewhere, which the program may be told is one piece, at
    /// most [`MAX_PASTED`](crate::limits::MAX_PASTED) bytes.
    Paste(String),
}

pub(crate) const UNSUPPORTED: &str = "this NyX does not show terminals";
pub(crate) const NO_PICTURES: &str = "this NyX does not show the pictures in a terminal";

impl std::fmt::Display for TermGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            TermGone::Unsupported => UNSUPPORTED,
            TermGone::Closed => "there is no such pane",
            TermGone::Failed(why) => why,
        })
    }
}

impl std::error::Error for TermGone {}

/// For a phone that had it open.
impl From<TermGone> for TermStatus {
    fn from(gone: TermGone) -> Self {
        match gone {
            TermGone::Closed => TermStatus::Closed,
            other => TermStatus::Failed { message: other.to_string() },
        }
    }
}

pub(crate) type Outcome = Result<Value, String>;

pub(crate) fn value(result: impl Serialize) -> Outcome {
    serde_json::to_value(result).map_err(|error| error.to_string())
}

/// Look at `pane`. It is open only once the reply with this screen is on its
/// way: see [`begin`].
pub(crate) fn open(visit: &Visit, outbox: &Outbox, pane: u64) -> (Outcome, Then) {
    if !outbox.has_room(pane) {
        return (Err(format!("only {MAX_TERMS} panes can be open at once")), Then::Nothing);
    }
    match pump::screen(&visit.shared, pane) {
        Ok(screen) => (value(&*screen), Then::View { pane, screen }),
        // Also when it was open: after an error it is not.
        Err(gone) => {
            let _ = close(visit, outbox, pane);
            (Err(gone.to_string()), Then::Nothing)
        }
    }
}

/// The phone was sent the screen with the revision `number`, and sees from now
/// on what changes.
pub(crate) fn begin(visit: &Visit, outbox: &Arc<Outbox>, pane: u64, number: u64) {
    visit.shared.terms.open(pane, Viewer { peer: visit.id, number, outbox: outbox.clone() });
}

pub(crate) fn close(visit: &Visit, outbox: &Outbox, pane: u64) -> Outcome {
    visit.shared.terms.close(pane, visit.id);
    outbox.close_term(pane);
    Ok(Value::Null)
}

/// Never more than was asked for, and of lines so long that they do not fit
/// into a reply only the last ones.
pub(crate) fn history(shared: &Shared, pane: u64, before: u64, count: u32) -> Outcome {
    let count = count.min(MAX_HISTORY);
    let mut history = shared.host.term_history(pane, before, count)?;
    let mut drop = history.lines.len().saturating_sub(count as usize);
    loop {
        history = history.without(drop);
        if fits(&history.lines, &history.pictures, &history) {
            return value(history);
        }
        drop = history.lines.len().div_ceil(2);
    }
}

/// The host makes it as small as was asked for. What is still too large is not
/// sent.
pub(crate) fn picture(shared: &Shared, pane: u64, id: &str, max: u32) -> Outcome {
    clip::check("id", id, MAX_PICTURE_ID)?;
    picture::side(max)?;
    let read = shared.host.term_picture(pane, id, max)?;
    picture::fits(read.data.len())?;
    value(read)
}

/// `text` is checked before anything is done with it.
fn text(shared: &Shared, pane: u64, text: String, most: usize, input: fn(String) -> TermInput) -> Outcome {
    clip::check("text", &text, most)?;
    shared.host.term_input(pane, input(text)).map(Value::from)
}

pub(crate) fn typed(shared: &Shared, pane: u64, typed: String) -> Outcome {
    text(shared, pane, typed, MAX_TYPED, TermInput::Type)
}

pub(crate) fn pasted(shared: &Shared, pane: u64, pasted: String) -> Outcome {
    text(shared, pane, pasted, MAX_PASTED, TermInput::Paste)
}

pub(crate) fn resize(shared: &Shared, pane: u64, cols: u32, rows: u32) -> Outcome {
    if !(1..=MAX_SIDE).contains(&cols) || !(1..=MAX_SIDE).contains(&rows) {
        return Err(format!("a terminal has from 1 to {MAX_SIDE} columns and rows, not {cols} and {rows}"));
    }
    shared.host.term_resize(pane, cols, rows).map(Value::from)
}

pub(crate) fn close_pane(shared: &Shared, pane: u64, force: bool, listed: Option<&str>) -> Outcome {
    listed.map_or(Ok(()), |listed| check("listed", listed, MAX_ID))?;
    shared.host.pane_close(pane, force, listed).and_then(value)
}
