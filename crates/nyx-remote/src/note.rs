//! Notes that something on the Mac sends to the phones, most often with a
//! picture: an agent that shows how far it is, or a script.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::picture::Size;

/// What [`Server::show`](crate::Server::show) sends.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Note {
    /// A line that says what it is.
    pub title: String,
    pub text: Option<String>,
    /// The pane it comes from.
    pub pane: Option<u64>,
    /// A file that is a PNG, JPEG, WebP or GIF, at most
    /// [`MAX_NOTE_PICTURE`](crate::limits::MAX_NOTE_PICTURE) bytes.
    pub picture: Option<Vec<u8>>,
}

/// A note as a phone gets it, without the bytes of its picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneNote {
    /// Higher for a later one, also after NyX was started again.
    pub id: u64,
    pub title: String,
    pub text: Option<String>,
    pub pane: Option<u64>,
    /// When it was sent, in seconds since 1970.
    pub at: u64,
    /// How large its picture is. A phone asks for that with
    /// [`Request::NotePicture`](crate::Request::NotePicture).
    pub picture: Option<Size>,
}

/// All notes there are at one moment, the oldest first.
#[derive(Debug, Default)]
pub(crate) struct Board {
    /// Higher for a later one.
    pub revision: u64,
    pub notes: Vec<PhoneNote>,
}

/// What a phone has of them. As there is only the board, no line of notes
/// waits for one that is slow: those that are dropped meanwhile it never gets.
pub(crate) struct Reading {
    board: Arc<Board>,
    /// The id of the last one that was sent.
    sent: u64,
}

impl Reading {
    /// From the first note on.
    pub(crate) fn new(board: Arc<Board>) -> Self {
        Self { board, sent: 0 }
    }

    pub(crate) fn show(&mut self, board: &Arc<Board>) {
        if board.revision > self.board.revision {
            self.board = board.clone();
        }
    }

    /// The next to send. It counts as sent.
    pub(crate) fn next(&mut self) -> Option<PhoneNote> {
        let note = self.board.notes.iter().find(|note| note.id > self.sent)?;
        self.sent = note.id;
        Some(note.clone())
    }
}
