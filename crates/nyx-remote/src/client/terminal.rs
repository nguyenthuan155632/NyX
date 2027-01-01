//! What a phone does with the terminals of the Mac, each a request and its
//! reply. Whether the Mac has them at all is in its [`Welcome`](crate::Welcome).

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::error::RequestError;
use super::session::Session;
use crate::closing::Closing;
use crate::key::TermKey;
use crate::picture::Picture;
use crate::term::{CloseAnswer, TermHistory, TermScreen};
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`]. What is typed in comes in order
/// when one thread asks for it.
impl Session {
    /// Open `pane`: its screen now, and an [`Event::Term`](crate::Event) with
    /// this one and with each after it. When it is open already, all of it is
    /// sent again.
    ///
    /// Without a reply in time the pane may be open all the same, until
    /// [`term_close`](Self::term_close).
    pub fn term_open(&self, pane: u64, timeout: Duration) -> Result<TermScreen, RequestError> {
        self.ask(Request::TermOpen { pane }, timeout)
    }

    /// Hear no more of `pane`, from now on and whatever comes of this.
    pub fn term_close(&self, pane: u64, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermClose { pane }, timeout)
    }

    /// Up to `count` lines that end just above line number `before`, the oldest
    /// first. There are never more than
    /// [`MAX_HISTORY`](crate::limits::MAX_HISTORY) at once.
    pub fn term_history(&self, pane: u64, before: u64, count: u32, timeout: Duration) -> Result<TermHistory, RequestError> {
        self.ask(Request::TermHistory { pane, before, count }, timeout)
    }

    /// The picture that a screen or the history of `pane` calls `picture`, with `max`
    /// pixels on its longest side. It counts among what takes long, as
    /// [`agent_picture`](Self::agent_picture) does.
    pub fn term_picture(&self, pane: u64, picture: &str, max: u32, timeout: Duration) -> Result<Picture, RequestError> {
        self.ask(Request::TermPicture { pane, picture: picture.into(), max }, timeout)
    }

    pub fn term_type(&self, pane: u64, text: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermType { pane, text: text.into() }, timeout)
    }

    pub fn term_key(&self, pane: u64, key: TermKey, ctrl: bool, alt: bool, shift: bool, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermKey { pane, key, ctrl, alt, shift }, timeout)
    }

    pub fn term_paste(&self, pane: u64, text: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermPaste { pane, text: text.into() }, timeout)
    }

    pub fn term_resize(&self, pane: u64, cols: u32, rows: u32, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::TermResize { pane, cols, rows }, timeout)
    }

    /// Open a pane to the right of `pane`, or below it. The workspace has it
    /// then.
    pub fn pane_split(&self, pane: u64, right: bool, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::PaneSplit { pane, right }, timeout)
    }

    /// Close `pane`. Without `force`, not when something runs in it.
    pub fn pane_close(&self, pane: u64, force: bool, timeout: Duration) -> Result<CloseAnswer, RequestError> {
        self.ask(Request::PaneClose { pane, force, listed: None }, timeout)
    }

    /// The same as [`close_tab_listed`](Self::close_tab_listed) for a pane.
    pub fn pane_close_listed(&self, pane: u64, listed: Option<&str>, timeout: Duration) -> Result<Closing<CloseAnswer>, RequestError> {
        self.ask(Request::PaneClose { pane, force: listed.is_some(), listed: listed.map(Into::into) }, timeout)
    }

    fn outcome(&self, request: Request, timeout: Duration) -> Result<Value, RequestError> {
        self.request(request, timeout)?.outcome().map_err(RequestError::Refused)
    }

    pub(super) fn tell(&self, request: Request, timeout: Duration) -> Result<(), RequestError> {
        self.outcome(request, timeout).map(|_| ())
    }

    pub(super) fn ask<T: DeserializeOwned>(&self, request: Request, timeout: Duration) -> Result<T, RequestError> {
        let result = self.outcome(request, timeout)?;
        serde_json::from_value(result).map_err(|error| RequestError::Refused(format!("the Mac answered something else: {error}")))
    }
}
