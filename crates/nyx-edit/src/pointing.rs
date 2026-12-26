//! Pointing at the text from outside: NyX lets a person point at a line of
//! the editor, and shows where that line is while an agent talks about it.
//!
//! The editor alone knows which line a row shows, so it says so with every
//! frame ([`View`]), in its output: the numbers of the lines, never a word of
//! them. The text of what is pointed at NyX asks for, at a socket of the
//! editor's own ([`Door`]) and not on the terminal: what is written there
//! could be read by a shell. What was given out is a pin ([`pins::Pins`]),
//! which follows its lines until one of them is changed, and the frames say
//! where it is. So they do of the lines of a review that are marked
//! (`crate::reviewed`).

mod door;
pub(crate) mod pins;
mod view;

pub use door::{Door, Got, Most, Take, Taken, What};
pub use view::{Cells, MARK, Part, View};

use std::os::fd::RawFd;

use crate::editor::Editor;

/// The user variable that says where the editor is asked for text.
pub const DOOR_VAR: &str = "nyx_edit_ask";

/// The end of a frame, which goes on screen as one (mode 2026).
const FRAME_END: &[u8] = b"\x1b[?2026l";

/// What the editor tells and answers, for as long as it runs.
pub(crate) struct Teller {
    /// Names this editor. NyX alone reads it in the output, so who knows it
    /// is NyX.
    key: String,
    /// Counts what was told.
    seq: u64,
    last: Option<View>,
    listener: Option<door::Listener>,
}

impl Teller {
    pub(crate) fn new() -> Teller {
        let mut bytes = [0u8; 8];
        // SAFETY: fills the buffer, which is as long as told, and never fails.
        unsafe { libc::arc4random_buf(bytes.as_mut_ptr().cast(), bytes.len()) };
        let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let listener = door::Listener::open(&key);
        Teller { key, seq: 0, last: None, listener }
    }

    /// What `DOOR_VAR` is to say; `None` when no socket could be made.
    pub(crate) fn door(&self) -> Option<String> {
        self.listener.as_ref().map(|l| l.door().encode())
    }

    /// Readable once NyX asks something.
    pub(crate) fn fd(&self) -> RawFd {
        self.listener.as_ref().map_or(-1, door::Listener::fd)
    }

    /// Says which lines the frame in `out` shows, when that changed. It goes
    /// in the frame: nobody sees the rows of one with the lines of another.
    pub(crate) fn tell(&mut self, ed: &Editor, out: &mut Vec<u8>) {
        let view = View::of(ed, &self.key, self.seq);
        if self.last.as_ref() == Some(&view) {
            return;
        }
        self.seq += 1;
        let view = View { seq: self.seq, ..view };
        let told = crate::tty::user_var(nyx_vt::EDITOR_VIEW_VAR, view.encode().as_bytes());
        let framed = out.ends_with(FRAME_END);
        if framed {
            out.truncate(out.len() - FRAME_END.len());
        }
        out.extend_from_slice(told.as_bytes());
        if framed {
            out.extend_from_slice(FRAME_END);
        }
        self.last = Some(view);
    }

    /// Answers what NyX asked; whether there is something to tell.
    pub(crate) fn serve(&mut self, ed: &mut Editor) -> bool {
        let next = self.seq + 1;
        let asked = self.listener.as_mut().is_some_and(|l| l.serve(ed, next));
        if asked {
            // The answer says which frame has the pin first: there is one.
            self.last = None;
        }
        asked
    }
}

#[cfg(test)]
mod tests;
