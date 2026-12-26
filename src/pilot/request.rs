//! A request to repair findings of a review, as a part of the draft: the text
//! that Review makes of them (`nyx_review::repair`), for the person to read
//! and change before it goes. It has a place of its own, so it takes none from
//! A and B, and what was typed stays. It is a copy: what becomes of the
//! findings meanwhile changes nothing in it.

use nyx_review::limits::MAX_REQUEST;

use super::payload::{self, Payload};
use super::{Pilot, Slot};

/// A part of the draft whose text can be changed before it is shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Target(Slot),
    Request,
}

impl From<Slot> for Part {
    fn from(slot: Slot) -> Part {
        Part::Target(slot)
    }
}

/// See the module.
#[derive(Clone, PartialEq)]
pub struct Request {
    /// What it is about, in a few words.
    label: String,
    pub(super) text: String,
    /// The text as it was made, once it is another one.
    made: Option<String>,
}

/// How long it is and no more, as for all that is shared.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Request({} bytes)", self.text.len())
    }
}

impl Request {
    pub fn new(label: &str, text: &str) -> Request {
        Request { label: payload::line(label), text: payload::clean(text), made: None }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the person changed it.
    pub fn changed(&self) -> bool {
        self.made.is_some()
    }

    fn made(&self) -> &str {
        self.made.as_deref().unwrap_or(&self.text)
    }

    pub(super) fn rewrite(&mut self, text: &str) {
        if text != self.text {
            let was = std::mem::replace(&mut self.text, text.into());
            let made = self.made.take().unwrap_or(was);
            self.made = Some(made).filter(|made| *made != self.text);
        }
    }

    pub(super) fn restore(&mut self) {
        if let Some(made) = self.made.take() {
            self.text = made;
        }
    }

    /// Its text as it is shared: no longer than Review makes one.
    pub fn shared(&self) -> String {
        payload::whole(&self.text, MAX_REQUEST)
    }
}

impl Pilot {
    pub fn request(&self) -> Option<&Request> {
        self.request.as_ref()
    }

    /// The draft asks for `request` too, in place of the one it has. The same
    /// one again changes nothing: what the person made of it stays. False when
    /// the draft is on its way or with an agent already.
    pub fn ask_for(&mut self, request: Request) -> bool {
        if self.goes() || !self.picks() {
            return false;
        }
        // It ends a change of the text that is there.
        self.written();
        if self.request.as_ref().is_none_or(|r| r.made() != request.made()) {
            self.request = Some(request);
        }
        true
    }

    /// Takes it out again.
    pub fn drop_request(&mut self) {
        if !self.goes() && self.picks() {
            self.written();
            self.request = None;
        }
    }
}

/// The draft as a whole.
impl Pilot {
    /// All of it as it is copied: without a reference.
    pub fn payload(&self) -> Payload {
        self.composed(&[None, None])
    }

    /// All of it for an agent, which can point back with `refs`.
    pub(super) fn composed(&self, refs: &[Option<super::words::Ref>; 2]) -> Payload {
        let request = self.request.as_ref().map(Request::shared).unwrap_or_default();
        payload::compose_all(&self.asks(), &request, self.targets(), refs)
    }
}

#[cfg(test)]
mod tests;
