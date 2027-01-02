//! Which Council a request is about: the index of all of them, those that are open, and
//! the requests that wait until one was read.

use nyx_council::{Code, CouncilId, Refusal};

use super::held::{self, Held};
use super::store::{Entry, EntryState};
use super::world::Now;
use super::writer::Job;
use super::{Councils, Index};
use crate::instance::council::{Ask, Line};

/// Which Council is meant.
pub(super) enum Pick {
    One(CouncilId),
    /// It has to be read first.
    Opens(CouncilId),
    None(Refusal),
}

impl Councils {
    pub(super) fn index_is_read(&self) -> bool {
        matches!(self.index, Index::Read(_))
    }

    pub(super) fn index(&self) -> &[Entry] {
        match &self.index {
            Index::Read(all) => all,
            _ => &[],
        }
    }

    /// Holds a request until the index was read.
    pub(super) fn later(&mut self, ask: Box<Ask>, line: Line) {
        self.later.push((None, ask, line));
        if matches!(self.index, Index::Unread) {
            self.index = Index::Asked;
            if !self.write(Job::Look) {
                self.index = Index::Unread;
                self.later.drain(..).for_each(|(_, _, line)| line.answer(&held::cannot_save()));
            }
        }
    }

    /// Holds a request until Council `id` was read.
    pub(super) fn opens(&mut self, id: CouncilId, ask: Box<Ask>, line: Line) {
        let first = !self.later.iter().any(|(of, ..)| of.as_ref() == Some(&id));
        self.later.push((Some(id.clone()), ask, line));
        if first && !self.write(Job::Open(id.clone())) {
            self.later.retain(|(of, ..)| of.as_ref() != Some(&id));
        }
    }

    /// The Council that `named` is, or the only one that is open. With `acts` a closed one
    /// is no answer.
    pub(super) fn pick(&self, named: Option<&str>, acts: bool) -> Pick {
        let known = |id: &CouncilId| if self.open.contains_key(id) { Pick::One(id.clone()) } else { Pick::Opens(id.clone()) };
        if let Some(name) = named {
            let id = CouncilId::from(name);
            return if self.open.contains_key(&id) || self.index().iter().any(|entry| entry.id == id) { known(&id) } else { Pick::None(Refusal::new(Code::Unknown, "There is no such Council. `nyx council list` names them.")) };
        }
        let mut open: Vec<&CouncilId> = self.index().iter().filter(|entry| entry.state != EntryState::Closed).map(|entry| &entry.id).collect();
        open.extend(self.open.iter().filter(|(_, held)| !held.now.closed).map(|(id, _)| id));
        open.sort();
        open.dedup();
        match open[..] {
            [] if acts => Pick::None(Refusal::new(Code::Unknown, "No Council is open. Begin one with `nyx council new`.")),
            [] => match self.index() {
                [one, ..] => known(&one.id),
                [] => Pick::None(Refusal::new(Code::Unknown, "There is no Council yet. Begin one with `nyx council new`.")),
            },
            [one] => known(one),
            _ => Pick::None(Refusal::new(Code::WrongUse, "Several are open. Name one with `--council`; `nyx council list` has them.")),
        }
    }

    /// Writes the index, if what it says of `id` is not so any more.
    pub(super) fn save_index(&mut self, id: &CouncilId, now: Now) {
        /// The time of the last change may be so late.
        const LATE: u64 = 5 * 60 * 1000;
        let Some(entry) = self.open.get(id).and_then(Held::entry) else { return };
        let Index::Read(all) = &mut self.index else { return };
        let new = match all.iter_mut().find(|old| old.id == *id) {
            Some(old) => {
                let same = (&old.title, old.state) == (&entry.title, entry.state) && old.at + LATE > now.millis;
                if !same {
                    *old = entry;
                }
                !same
            }
            None => {
                all.insert(0, entry);
                true
            }
        };
        if new {
            let all = all.clone();
            self.write(Job::Index(all));
        }
    }
}
