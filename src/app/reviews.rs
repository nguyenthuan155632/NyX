//! What agents publish with `nyx review`: `nyx_review::Service` decides what a
//! message does, and here the event loop hands it over and answers.

use std::time::Instant;

use nyx_review::wire::Message;

use super::*;

impl App {
    /// Do what `message` asks, which was sent at `asked`.
    pub(super) fn review_request(&mut self, message: Message, asked: Instant) -> instance::Answer {
        // As for `nyx web`: its sender was told that NyX is busy.
        if instance::too_late(asked, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        self.reviews.handle(message.pane, message.request).answer
    }
}
