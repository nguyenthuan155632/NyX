//! One open Council: as it is on the disk, and what is on its way there.
//!
//! An act is decided on the state that comes of all before it, and waits in line until it
//! is written. Only then it is applied and answered, and what it wants done is done. So an
//! answer never tells of something that a crash could take back.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use nyx_council::wire::{Kept, Reply};
use nyx_council::{Act, Actor, Answers, Code, Council, Event, Hash, Millis, OpId, Refusal, SeatId};
use serde_json::{Value, json};

use super::binding::Binding;
use super::desk::{Desk, Key};
use super::log;
use super::ring::Ring;
use super::store::{self, EntryState, MOST};
use super::writer::Job;
use crate::instance::council::{Ask, Line};

/// An act that is not on the disk after so long is answered with `pending`.
pub const PENDING: Duration = Duration::from_millis(1500);
/// So many events after the last `state.json` a new one is written.
const STATE_EVERY: u64 = 200;

pub struct Held {
    /// As it is on the disk.
    pub now: Council,
    /// The same with all that is on its way.
    ahead: Council,
    line: VecDeque<Flight>,
    pub answers: Answers,
    pub desks: BTreeMap<Key, Desk>,
    /// Why nothing can be added.
    pub read_only: Option<String>,
    /// Texts that an event names and that are gone.
    pub missing: Vec<Hash>,
    /// Where it was started.
    pub folder: String,
    pub size: u64,
    /// The disk refused something. Nobody goes on until the person does.
    pub stuck: bool,
    state_at: u64,
}

/// An act in line. Without events it only reads, and is answered when its turn comes.
struct Flight {
    ticket: u64,
    began: Instant,
    told: bool,
    events: Vec<Event>,
    after: Council,
    then: Then,
}

/// What follows once it is written, in this order: who sits where, the answer, the bell.
#[derive(Default)]
pub struct Then {
    pub binds: Option<(Key, Binding)>,
    /// Where seats are invited.
    pub places: Vec<(Key, Place)>,
    /// This seat has what there is.
    pub fetched: Option<Key>,
    pub answer: Option<Answer>,
    /// Ask this again: it had to wait for something.
    pub again: Option<(Box<Ask>, Line)>,
    pub ring: Option<Ring>,
}

/// Where the agent for a seat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// It runs in this pane.
    Pane(u64),
    /// It is started, in a pane of its own.
    New,
}

pub struct Answer {
    /// Several, if the same was asked again meanwhile.
    pub lines: Vec<Line>,
    pub value: Value,
    pub keep: Option<(OpId, Hash)>,
}

impl Answer {
    pub fn to(line: Line, value: Value) -> Self {
        Self { lines: vec![line], value, keep: None }
    }
}

/// What came of an act.
pub struct Landed {
    pub events: Vec<Event>,
    pub then: Then,
}

pub fn cannot_save() -> Value {
    Refusal::new(Code::CannotSave, "The disk did not take it, so it did not happen. The Council waits for the person.").json()
}

impl Held {
    /// A new one, whose first events are about to be written.
    pub fn new(folder: String) -> Self {
        Self::of(Council::new(), folder)
    }

    pub fn of(council: Council, folder: String) -> Self {
        Self {
            ahead: council.clone(),
            state_at: council.seq,
            now: council,
            line: VecDeque::new(),
            answers: Answers::default(),
            desks: BTreeMap::new(),
            read_only: None,
            missing: Vec::new(),
            folder,
            size: 0,
            stuck: false,
        }
    }

    pub fn ahead(&self) -> &Council {
        &self.ahead
    }

    /// Why nothing can be written now.
    pub fn is_shut(&self) -> Option<Refusal> {
        if let Some(why) = &self.read_only {
            let mut refusal = Refusal::new(Code::CannotSave, format!("This Council can only be read. {why}"));
            refusal.retry = false;
            return Some(refusal);
        }
        self.stuck.then(|| Refusal::new(Code::CannotSave, "The disk did not take the last act. The person has to go on first."))
    }

    /// Decides `act` of NyX or of the person. Nothing is written yet.
    pub fn decide(&self, who: Actor, act: Act, at: Millis, ids: &mut dyn FnMut() -> u64) -> Result<Reply, Refusal> {
        let mut after = self.ahead.clone();
        let events = after.decide(who, act, at, &mut &mut *ids)?;
        events.iter().for_each(|event| after.apply(event));
        Ok(Reply { answer: Value::Null, bodies: Vec::new(), events, after, keep: None })
    }

    /// Puts an act in line. What the writer has to do for it, if anything.
    pub fn submit(&mut self, reply: Reply, then: Then, ticket: u64, now: Instant) -> Option<Job> {
        let Reply { bodies, events, after, .. } = reply;
        let new = self.ahead.seq == 0;
        self.ahead = after.clone();
        let job = (!events.is_empty()).then(|| Job::Save { id: after.id.clone(), ticket, new, bodies, events: events.clone() });
        self.line.push_back(Flight { ticket, began: now, told: false, events, after, then });
        job
    }

    /// If the same operation is still on its way, its answer goes to `line` as well.
    pub fn joins(&mut self, op: &OpId, digest: &Hash, line: Line) -> Result<(), Line> {
        let same = |flight: &&mut Flight| flight.then.answer.as_ref().is_some_and(|answer| answer.keep.as_ref().is_some_and(|(o, d)| o == op && d == digest));
        match self.line.iter_mut().find(same) {
            Some(Flight { then: Then { answer: Some(answer), .. }, began, told, .. }) => {
                answer.lines.push(line);
                (*began, *told) = (Instant::now(), false);
                Ok(())
            }
            _ => Err(line),
        }
    }

    /// The writer is done with `ticket`. All that is in force now because of it, in order.
    pub fn written(&mut self, ticket: u64, size: Result<u64, String>) -> Vec<Landed> {
        // One that failed before took this one with it.
        if self.line.front().is_none_or(|first| first.ticket != ticket) {
            return Vec::new();
        }
        match size {
            Ok(size) => self.size = size,
            Err(why) => {
                eprintln!("nyx: a Council could not be written: {why}");
                self.fail();
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        out.extend(self.line.pop_front());
        out.extend(self.read());
        for flight in &out {
            self.now = flight.after.clone();
        }
        out.into_iter().map(|flight| Landed { events: flight.events, then: flight.then }).collect()
    }

    /// Those at the front that have nothing to write.
    fn read(&mut self) -> Vec<Flight> {
        let n = self.line.iter().take_while(|flight| flight.events.is_empty()).count();
        self.line.drain(..n).collect()
    }

    /// What only reads and has nothing before it.
    pub fn at_once(&mut self) -> Vec<Landed> {
        self.read().into_iter().map(|flight| Landed { events: flight.events, then: flight.then }).collect()
    }

    /// Nothing that is in line comes to be.
    fn fail(&mut self) {
        self.stuck = true;
        self.ahead = self.now.clone();
        for flight in self.line.drain(..) {
            let value = if flight.events.is_empty() { crate::instance::council::busy() } else { cannot_save() };
            if let Some(answer) = flight.then.answer {
                answer.lines.into_iter().for_each(|line| line.answer(&value));
            }
            if let Some((_, line)) = flight.then.again {
                line.answer(&value);
            }
            if let Some(ring) = flight.then.ring {
                if let Some(desk) = self.desks.get_mut(&ring.key) {
                    desk.bell = super::desk::Bell::Rests;
                }
                ring.nobody();
            }
        }
    }

    /// Tells those who wait too long that it is on its way. When to look again.
    pub fn pending(&mut self, now: Instant) -> Option<Instant> {
        let mut next = None;
        for flight in self.line.iter_mut().filter(|flight| !flight.told) {
            let Some(answer) = &mut flight.then.answer else { continue };
            let until = flight.began + PENDING;
            if until > now {
                next = Some(next.map_or(until, |next: Instant| next.min(until)));
                continue;
            }
            flight.told = true;
            let op = answer.keep.as_ref().map(|(op, _)| op);
            let value = json!({ "ok": false, "pending": true, "op": op, "say": "It is taken, and not on the disk yet. Send the same again, with the same `op`.", "retry": true });
            answer.lines.drain(..).for_each(|line| line.answer(&value));
        }
        next
    }

    pub fn is_idle(&self) -> bool {
        self.line.is_empty()
    }

    /// If `more` bytes have room.
    pub fn has_room(&self, more: usize) -> bool {
        self.size.saturating_add(more as u64) <= MOST
    }

    /// What writes the state down, if it is time to, or with `now` in any case.
    pub fn state(&mut self, now: bool) -> Option<Job> {
        let since = self.now.seq.saturating_sub(self.state_at);
        if since == 0 || !(now || since >= STATE_EVERY) || self.read_only.is_some() {
            return None;
        }
        self.state_at = self.now.seq;
        let sum = log::sum(self.now.log().get(self.now.seq)?);
        Some(Job::State(Box::new(self.now.clone()), sum))
    }

    pub fn entry(&self) -> Option<store::Entry> {
        let mut entry = store::entry(&self.now, self.folder.clone())?;
        if self.stuck && entry.state == EntryState::Open {
            entry.state = EntryState::Paused;
        }
        Some(entry)
    }

    /// The desk at which the session of `seat` in `branch` sits.
    pub fn root(&self, branch: &nyx_council::BranchId, seat: SeatId) -> Key {
        let mut at = branch.clone();
        while let Some(here) = self.now.branch(&at).filter(|here| !here.id.is_main() && here.who.shares(seat)) {
            at = here.parent.clone();
        }
        (at, seat)
    }
}

/// The events and texts of `reply`, as bytes that it will take.
pub fn weight(reply: &Reply) -> usize {
    let bodies = reply.bodies.iter().map(|body| match body {
        Kept::Evidence(_, text) => text.len(),
        Kept::Sealed(_, answer) => serde_json::to_string(answer).map_or(0, |text| text.len()),
    });
    bodies.sum::<usize>() + reply.events.len() * 512
}
