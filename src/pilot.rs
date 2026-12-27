//! NyX Pilot: point at something in a pane, and say what about it. This is
//! what Pilot holds and the rules it keeps, without a window, a GPU or an
//! agent: `app::pilot` gives it keys, presses and what it points into, and
//! `ui::pilotbar` draws it.
//!
//! What it holds is in memory only: it is never saved or logged, and goes to
//! an agent or the clipboard only when the person says so (see `steps`).

mod asked;
mod clean;
pub mod destination;
pub mod kinds;
pub mod diff;
pub mod editor;
mod keys;
pub mod marking;
pub mod payload;
pub mod reply;
mod request;
mod routing;
#[cfg(test)]
pub(crate) mod stand_in;
mod steps;
mod target;
pub mod terminal;
mod unseen;
mod voice;
pub mod web;
pub mod words;
#[cfg(test)]
mod tests;

use std::time::Instant;

use winit::event::Ime;

pub use asked::{Asked, Question};
pub use destination::{Agent, AgentKind, Dest, Refused, To};
pub use keys::{Edit, KeyUse, Keys, Lends, key_use, lends};
pub use payload::Payload;
pub use request::{Part, Request};
pub use routing::{Press, motion, press};
pub use steps::{Next, TextUse, Way};
pub use target::{Look, Place, Slot, Source, Target};
#[cfg(test)]
pub use target::{Excerpt, Withheld};
pub use voice::{Heard, Mic};

use crate::tabs::Rename;

/// Longest an instruction gets, in characters as seen.
const MAX_DRAFT: usize = 2000;

/// The draft of one window: what is asked, and what about.
pub struct Pilot {
    /// The instruction.
    draft: Rename,
    /// A and B. Taking one out leaves the other as it is.
    pins: [Option<Target>; 2],
    /// Picked while both were taken: it waits for the slot it is to have.
    third: Option<Target>,
    /// The findings it asks to have repaired.
    request: Option<Request>,
    /// Picked, and not known yet what it is.
    turns: asked::Turns,
    keys: Keys,
    step: steps::Step,
    /// The agents that ran when they were looked for last, and when that was.
    live: Vec<Dest>,
    looked: Option<Instant>,
    /// The number of the look for them that is on its way, and since when.
    look: Option<(u64, Instant)>,
    looks: u64,
    /// The agent the draft is for: the person chose it, or was shown it with
    /// the text.
    chosen: Option<Dest>,
    /// The agent that has a part of the draft in its prompt, and why not all of it,
    /// when the review that said so is over without the person ending it.
    left: Option<(Agent, Refused)>,
    /// What is being said into the instruction.
    voice: voice::Dictation,
}

/// What a pick did.
#[derive(Debug, PartialEq)]
pub enum Picked {
    /// There is no text.
    Nothing,
    /// The target in this slot is just that already.
    Already(Slot),
    At(Slot),
    /// Both slots are taken: which one is it to replace? With the pick that
    /// waited for this before, which is dropped.
    Asks(Option<Box<Target>>),
    /// It is not there yet: this has to be asked first, or what was picked
    /// before it is.
    Waits(Option<Asked>),
    /// What is there cannot be picked, and why that is.
    Cannot(&'static str),
}

impl Pilot {
    pub fn new() -> Self {
        Self {
            draft: Rename::new("", true).holding(MAX_DRAFT),
            pins: [None, None],
            third: None,
            request: None,
            turns: asked::Turns::default(),
            keys: Keys::Held,
            step: steps::Step::default(),
            live: Vec::new(),
            looked: None,
            look: None,
            looks: 0,
            chosen: None,
            left: None,
            voice: voice::Dictation::default(),
        }
    }

    /// The instruction, as a field.
    pub fn draft(&self) -> &Rename {
        &self.draft
    }

    pub fn target(&self, slot: Slot) -> Option<&Target> {
        self.pins[slot.index()].as_ref()
    }

    pub fn target_mut(&mut self, slot: Slot) -> Option<&mut Target> {
        if self.goes() {
            return None;
        }
        self.written();
        self.pins[slot.index()].as_mut()
    }

    /// What is pinned, A first.
    pub fn targets(&self) -> impl Iterator<Item = (Slot, &Target)> {
        Slot::ALL.into_iter().filter_map(|slot| Some((slot, self.target(slot)?)))
    }

    /// All it points at, with the pick that waits for a slot.
    pub fn pointed(&self) -> impl Iterator<Item = &Target> {
        self.pins.iter().flatten().chain(&self.third)
    }

    /// The pick that waits for a slot.
    pub fn third(&self) -> Option<&Target> {
        self.third.as_ref()
    }

    /// A press on the terminal of pane `pane` at `at`: what is there goes in
    /// the first slot that is free. The keys come back to the instruction.
    pub fn pick(&mut self, pane: u64, term: &mut nyx_vt::Terminal, at: nyx_vt::Point) -> Picked {
        if self.goes() {
            return Picked::Nothing;
        }
        let Some(found) = terminal::find(term, at) else {
            return Picked::Nothing;
        };
        self.keys = Keys::Held;
        if let Some(slot) = self.already(|t| terminal::is_on(term, pane, t, &found)) {
            return Picked::Already(slot);
        }
        if self.turns.targets().any(|t| terminal::is_on(term, pane, t, &found)) {
            return Picked::Waits(None);
        }
        match terminal::take(term, pane, &found) {
            Some(target) => self.pin(target),
            None => Picked::Nothing,
        }
    }

    /// The slot of the target that `is` what was found.
    fn already(&self, is: impl Fn(&Target) -> bool) -> Option<Slot> {
        self.targets().find(|(_, t)| is(t)).map(|(slot, _)| slot)
    }

    /// Pins `target`, wherever it is from, after what was picked before it.
    pub fn pin(&mut self, target: Target) -> Picked {
        if self.goes() {
            return Picked::Nothing;
        }
        self.written();
        if self.waits() {
            self.turns.queue(target);
            return Picked::Waits(None);
        }
        self.seat(target)
    }

    /// `target` goes in the first slot that is free. It may have been picked a
    /// while ago, so a text that is being changed since stays open.
    fn seat(&mut self, target: Target) -> Picked {
        self.joined();
        match Slot::ALL.into_iter().find(|slot| self.target(*slot).is_none()) {
            Some(slot) => {
                self.pins[slot.index()] = Some(target);
                Picked::At(slot)
            }
            None => Picked::Asks(self.third.replace(target).map(Box::new)),
        }
    }

    /// The pick that waits goes in `slot`; gives what was there. Nothing
    /// happens while none waits.
    pub fn replace(&mut self, slot: Slot) -> Option<Target> {
        let third = self.third.take()?;
        self.written();
        self.pins[slot.index()].replace(third)
    }

    /// Takes the target in `slot` out. The other one keeps its letter, and a
    /// pick that waited for a slot gets this one.
    pub fn remove(&mut self, slot: Slot) -> Option<Target> {
        if self.goes() {
            return None;
        }
        self.written();
        let third = self.third.take();
        std::mem::replace(&mut self.pins[slot.index()], third)
    }

    /// Esc: a pick that waits for a slot is dropped, and the draft stays.
    /// `None` when none waits: then all of it is to go.
    pub fn back(&mut self) -> Option<Target> {
        self.third.take()
    }

    /// Everything it points at, to let go of.
    pub fn into_targets(self) -> impl Iterator<Item = Target> {
        self.pins.into_iter().flatten().chain(self.third).chain(self.turns.into_targets())
    }

    /// What is pointed at may be elsewhere now: `says` has the label of a
    /// target say so, and tells whether it did. What was shown of the draft
    /// is not it any more then.
    pub fn follow(&mut self, says: impl FnMut(&mut Target) -> bool) {
        let news = self.pins.iter_mut().flatten().chain(&mut self.third).map(says).fold(false, |news, one| news | one);
        if news {
            self.moved();
        }
    }

    pub fn edit(&mut self, edit: Edit) {
        if self.goes() {
            return;
        }
        self.written();
        if edit == Edit::Backspace && self.said_at_caret() {
            return;
        }
        let (was, ahead) = (self.draft.clone(), edit == Edit::Delete);
        let d = &mut self.draft;
        match edit {
            Edit::Insert(text) => d.insert(&one_line(&payload::clean(&text))),
            Edit::Left => d.left(),
            Edit::Right => d.right(),
            Edit::Home => d.home(),
            Edit::End => d.end(),
            Edit::Backspace => d.backspace(),
            Edit::Delete => d.delete(),
            Edit::DeleteToStart => d.delete_to_start(),
            Edit::SelectAll => d.select_all(),
        }
        self.voice.follow(&was, &self.draft, ahead);
    }

    /// What an input method composes or has composed; whether it changed
    /// anything.
    pub fn ime(&mut self, ime: &Ime) -> bool {
        if self.goes() {
            return false;
        }
        if self.changing().is_some() {
            match ime {
                Ime::Preedit(text, _) => self.with_text(|field| field.preedit.clone_from(text)),
                Ime::Commit(text) => {
                    self.with_text(|field| field.preedit.clear());
                    self.insert_text(text);
                }
                Ime::Disabled => return self.end_composition(),
                Ime::Enabled => return false,
            }
            return true;
        }
        match ime {
            Ime::Preedit(text, _) => {
                if !text.is_empty() {
                    self.written();
                }
                self.draft.preedit.clone_from(text);
            }
            Ime::Commit(text) => {
                self.draft.preedit.clear();
                self.edit(Edit::Insert(text.clone()));
            }
            Ime::Disabled => return self.end_composition(),
            Ime::Enabled => return false,
        }
        true
    }

    /// Drops what is being composed; whether there was something.
    pub fn end_composition(&mut self) -> bool {
        let composing = self.composing();
        self.with_text(|field| field.preedit.clear());
        self.draft.preedit.clear();
        composing
    }

    /// Whether what is typed goes to the instruction. `beside` tells whether
    /// the search field, the sidebar or the Git panel would have the keys
    /// without Pilot.
    pub fn has_keys(&self, beside: bool) -> bool {
        if self.given().is_some() {
            return false;
        }
        match self.keys {
            Keys::Held => true,
            Keys::Beside => !beside,
            Keys::Pane => false,
        }
    }

    pub fn set_keys(&mut self, keys: Keys) {
        self.keys = keys;
    }
}

/// `text` for a field of one line: its line breaks are spaces.
fn one_line(text: &str) -> String {
    text.trim_end_matches(['\r', '\n']).replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
}
