//! What a phone does with what it looks at, each a request and its reply.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::look::{LookKey, LookNav, LookOffer, LookTarget, Shot};
use crate::look_hand::{LookButton, LookMods, LookPlace};
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`], with words for the person: that
/// NyX may not take pictures of the screen, for one.
impl Session {
    /// What can be looked at now.
    pub fn look_targets(&self, timeout: Duration) -> Result<Vec<LookOffer>, RequestError> {
        self.ask(Request::LookTargets, timeout)
    }

    /// A picture of `target`, with at most `max` pixels on its longest side.
    pub fn look_shot(&self, target: LookTarget, max: u32, timeout: Duration) -> Result<Shot, RequestError> {
        self.ask(Request::LookShot { target, max }, timeout)
    }

    /// Have an [`Event::Look`](crate::Event::Look) with `target` as it is now,
    /// and another when it looks different, at most one in `every`. When no
    /// picture can be taken an [`Event::LookFailed`](crate::Event::LookFailed)
    /// says why, and it is tried again. After an error `target` is not watched.
    pub fn look_watch(&self, target: LookTarget, max: u32, every: Duration, timeout: Duration) -> Result<(), RequestError> {
        let every = every.as_millis().try_into().unwrap_or(u32::MAX);
        self.tell(Request::LookWatch { target, max, every: Some(every) }, timeout)
    }

    /// Hear no more of it, from now on and whatever comes of this.
    pub fn look_unwatch(&self, target: LookTarget, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookUnwatch { target }, timeout)
    }

    /// Click at `x` and `y` of the picture, each from 0 to 1. This and those
    /// after it are for pages, and for a window or a screen whose offer has `acts`.
    pub fn look_tap(&self, target: LookTarget, x: f64, y: f64, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookTap { target, x, y, mods: LookMods::NONE }, timeout)
    }

    /// Scroll on by parts of the picture, or back when they are less than 0.
    pub fn look_scroll(&self, target: LookTarget, dx: f64, dy: f64, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookScroll { target, dx, dy }, timeout)
    }

    pub fn look_text(&self, target: LookTarget, text: &str, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookText { target, text: text.into() }, timeout)
    }

    pub fn look_key(&self, target: LookTarget, key: LookKey, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookKey { target, key, mods: LookMods::NONE }, timeout)
    }

    /// The same with something held down, such as ⌘. Not for a page, as are those
    /// after it.
    pub fn look_key_with(&self, target: LookTarget, key: LookKey, mods: LookMods, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookKey { target, key, mods }, timeout)
    }

    /// Click with a button, from 1 to 3 times in a row.
    pub fn look_press(&self, target: LookTarget, at: LookPlace, button: LookButton, count: u8, mods: LookMods, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookPress { target, x: at.x, y: at.y, button, count, mods }, timeout)
    }

    /// Drag from one place to another. The reply comes when that is done.
    pub fn look_drag(&self, target: LookTarget, from: LookPlace, to: LookPlace, time: Duration, timeout: Duration) -> Result<(), RequestError> {
        let ms = time.as_millis().try_into().unwrap_or(u32::MAX);
        self.tell(Request::LookDrag { target, from, to, ms }, timeout)
    }

    /// Have the pointer there.
    pub fn look_move(&self, target: LookTarget, at: LookPlace, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookMove { target, x: at.x, y: at.y }, timeout)
    }

    pub fn look_nav(&self, target: LookTarget, nav: LookNav, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::LookNav { target, nav }, timeout)
    }
}
