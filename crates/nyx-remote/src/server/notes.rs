//! The last notes that were sent to the phones, with their pictures. They are
//! in memory only, and there are only so many of them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use serde_json::Value;

use super::connection::Visit;
use super::dispatch::Then;
use super::look::supported;
use super::peers::PeerId;
use super::shared::Shared;
use super::terminal::{Outcome, value};
use crate::clip;
use crate::limits::{MAX_LINE, MAX_NOTE_BYTES, MAX_NOTE_PICTURE, MAX_NOTES, MAX_SAID};
use crate::look::Shot;
use crate::measure;
use crate::note::{Board, Note, PhoneNote};
use crate::outbox::Outbox;
use crate::picture::{self, Mime, Size};
use crate::sync::lock;

#[derive(Default)]
pub(crate) struct Notes(Mutex<State>);

#[derive(Default)]
struct State {
    board: Arc<Board>,
    /// The pictures of the notes on the board, by the ids of those.
    pictures: VecDeque<(u64, Original)>,
    watchers: Vec<(PeerId, Arc<Outbox>)>,
    /// The id of the last note there was.
    last: u64,
}

/// A picture as it was given.
#[derive(Clone)]
struct Original {
    mime: Mime,
    size: Size,
    data: Arc<[u8]>,
    /// In milliseconds since 1970.
    at: u64,
}

impl State {
    /// Put up these notes, and forget the pictures of all others. Who has to
    /// be shown.
    fn put_up(&mut self, notes: Vec<PhoneNote>) -> (Arc<Board>, Vec<Arc<Outbox>>) {
        self.pictures.retain(|(id, _)| notes.iter().any(|note| note.id == *id));
        self.board = Arc::new(Board { revision: self.board.revision + 1, notes });
        (self.board.clone(), self.watchers.iter().map(|(_, outbox)| outbox.clone()).collect())
    }

    fn bytes(&self) -> usize {
        self.pictures.iter().map(|(_, picture)| picture.data.len()).sum()
    }
}

impl Notes {
    /// Change the notes, and show them to all who watch.
    fn change<T>(&self, with: impl FnOnce(&mut State) -> (T, Vec<PhoneNote>)) -> T {
        let (result, (board, outboxes)) = {
            let mut state = lock(&self.0);
            let (result, notes) = with(&mut state);
            (result, state.put_up(notes))
        };
        outboxes.iter().for_each(|outbox| outbox.show_notes(&board));
        result
    }

    /// Send `note` at the time `now`. Its id, or why it is not sent.
    pub(crate) fn add(&self, note: Note, now: SystemTime) -> Result<u64, String> {
        let Note { mut title, mut text, pane, picture } = note;
        if title.trim().is_empty() {
            return Err("a note needs a title".into());
        }
        clip::text(&mut title, MAX_LINE);
        clip::maybe(&mut text, MAX_SAID);
        let at = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let picture = picture.map(|data| original(data, at)).transpose()?;
        Ok(self.change(|state| {
            // By the clock, so that no id comes again when NyX starts again.
            state.last = at.max(state.last + 1);
            let id = state.last;
            let mut notes = state.board.notes.clone();
            notes.push(PhoneNote { id, title, text, pane, at: at / 1000, picture: picture.as_ref().map(|picture| picture.size) });
            state.pictures.extend(picture.map(|picture| (id, picture)));
            let many = notes.len().saturating_sub(MAX_NOTES);
            notes.drain(..many);
            while state.bytes() > MAX_NOTE_BYTES && notes.len() > 1 {
                let gone = notes.remove(0).id;
                state.pictures.retain(|(id, _)| *id != gone);
            }
            (id, notes)
        }))
    }

    /// Forget the notes that are from `pane`.
    pub(crate) fn forget(&self, pane: u64) {
        self.change(|state| ((), state.board.notes.iter().filter(|note| note.pane != Some(pane)).cloned().collect()));
    }

    pub(crate) fn board(&self) -> Arc<Board> {
        lock(&self.0).board.clone()
    }

    fn watch(&self, peer: PeerId, outbox: &Arc<Outbox>) {
        let watchers = &mut lock(&self.0).watchers;
        watchers.retain(|(other, _)| *other != peer);
        watchers.push((peer, outbox.clone()));
    }

    /// The connection `peer` ended.
    pub(crate) fn leave(&self, peer: PeerId) {
        lock(&self.0).watchers.retain(|(other, _)| *other != peer);
    }

    fn original(&self, note: u64) -> Option<Original> {
        lock(&self.0).pictures.iter().find(|(id, _)| *id == note).map(|(_, picture)| picture.clone())
    }
}

fn original(data: Vec<u8>, at: u64) -> Result<Original, String> {
    if data.len() > MAX_NOTE_PICTURE {
        return Err(format!("the picture is too large for a note: {} bytes, and {MAX_NOTE_PICTURE} at most", data.len()));
    }
    let (mime, size) = measure::read(&data).ok_or("this is no PNG, JPEG, WebP or GIF picture")?;
    Ok(Original { mime, size, data: data.into(), at })
}

/// All notes there are follow the reply, and then those that come.
pub(crate) fn watch(visit: &Visit, outbox: &Arc<Outbox>) -> (Outcome, Then) {
    match supported(&visit.shared) {
        Ok(()) => {
            visit.shared.notes.watch(visit.id, outbox);
            (Ok(Value::Null), Then::Notes)
        }
        Err(error) => (Err(error), Then::Nothing),
    }
}

/// The host makes it as small as was asked for, with no lock held.
pub(crate) fn picture(shared: &Shared, note: u64, max: u32) -> Outcome {
    supported(shared)?;
    picture::side(max)?;
    let Original { mime, size, data, at } = shared.notes.original(note).ok_or("this picture is not kept any more")?;
    let shot = shared.host.scale(&data, mime, max)?;
    picture::fits(shot.data.len())?;
    value(Shot { taken: at, of: size, ..shot })
}

pub(crate) fn clear(shared: &Shared) -> Outcome {
    supported(shared)?;
    shared.notes.change(|_| ((), Vec::new()));
    Ok(Value::Null)
}
