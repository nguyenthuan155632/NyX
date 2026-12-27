//! What a phone does with the notes from the Mac, each a request and its reply.

use std::time::Duration;

use super::error::RequestError;
use super::session::Session;
use crate::look::Shot;
use crate::request::Request;

/// Each of these waits for the reply, for `timeout` at most. When the Mac says
/// no, the error is [`RequestError::Refused`].
impl Session {
    /// Have an [`Event::Note`](crate::Event::Note) for each note that the Mac
    /// still has, the newest last, and for each that comes. Again, those that
    /// it has come again, with the ids they had.
    pub fn notes_watch(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::NotesWatch, timeout)
    }

    /// The picture of the note with the id `note`, with at most `max` pixels on
    /// its longest side. The Mac keeps it for the last few notes only.
    pub fn note_picture(&self, note: u64, max: u32, timeout: Duration) -> Result<Shot, RequestError> {
        self.ask(Request::NotePicture { note, max }, timeout)
    }

    /// Have the Mac forget all notes, for every phone.
    pub fn notes_clear(&self, timeout: Duration) -> Result<(), RequestError> {
        self.tell(Request::NotesClear, timeout)
    }
}
