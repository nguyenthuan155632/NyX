//! The items of a conversation, as the lines of a transcript add up to them.
//!
//! A tool call is a step from the line that calls it, pending until the line
//! with its result comes and changes the same step. Files read one after
//! another are one step. Of a result only its place is kept.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use super::tail::{Line, read_at};
use super::{DetailRef, Item, Outcome, Row, Step, StepDetail, StepKind, claude, codex, limits};
use crate::hook::Agent;
use crate::text::{capped, file_name, one_line};

/// What a line did to the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// The item at this place is new: the last one.
    Added(usize),
    /// The item at this place is another than it was.
    Changed(usize),
}

/// One file of a step that reads.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    call: String,
    file: String,
    pending: bool,
    failed: bool,
}

/// See the module.
#[derive(Clone, Debug)]
pub struct Conversation {
    agent: Agent,
    items: Vec<Item>,
    /// The item of each tool call.
    calls: HashMap<String, usize>,
    /// Where the result of each call is.
    places: HashMap<String, DetailRef>,
    /// The files of the steps that read, by the place of their item.
    reads: HashMap<usize, Vec<Member>>,
    /// Results whose call lies before what was read.
    orphans: HashMap<String, (Outcome, DetailRef)>,
}

impl Conversation {
    pub fn new(agent: Agent) -> Self {
        Self { agent, items: Vec::new(), calls: HashMap::new(), places: HashMap::new(), reads: HashMap::new(), orphans: HashMap::new() }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Takes in the next line of the transcript. Most lines are no part of the
    /// conversation and change nothing.
    pub fn feed(&mut self, line: &Line) -> Vec<Update> {
        let rows = match self.agent {
            Agent::Claude => claude::rows(&line.text),
            Agent::Codex => codex::rows(&line.text),
        };
        let mut updates = Vec::new();
        for row in rows {
            let update = match row {
                Row::Prompt { id, text } => Some(self.add(Item::Prompt { id, text: capped(&text, limits::TEXT) })),
                Row::Message { id, markdown } => Some(self.add(Item::Message { id, markdown: capped(&markdown, limits::TEXT) })),
                Row::Call { step, file } => Some(self.call(step, file)),
                Row::Outcome { id, outcome } => self.outcome(&id, outcome, line.place()),
                Row::Done { mut step, file, detail } => {
                    if detail {
                        step.detail_ref = Some(line.place());
                        self.places.insert(step.id.clone(), line.place());
                    }
                    Some(self.call(step, file))
                }
            };
            if let Some(update) = update.filter(|update| !updates.contains(update)) {
                updates.push(update);
            }
        }
        updates
    }

    /// Puts lines that lie right before all that was fed in front, as a page
    /// of [`Backward`](super::Backward) has them. A call among them whose
    /// result was fed already gets it.
    pub fn prepend(&mut self, older: &[Line]) {
        let mut before = Conversation::new(self.agent);
        for line in older {
            before.feed(line);
        }
        for (id, (outcome, place)) in std::mem::take(&mut self.orphans) {
            if before.outcome(&id, outcome.clone(), place).is_none() {
                before.orphans.insert(id, (outcome, place));
            }
        }
        // Files read on both sides of where the two meet are one step.
        let shift = before.items.len();
        let seam = shift.checked_sub(1).filter(|last| before.reads.contains_key(last) && self.reads.contains_key(&0));
        if let (Some(last), Some(mut members)) = (seam, self.reads.remove(&0).filter(|_| seam.is_some())) {
            before.reads.entry(last).or_default().append(&mut members);
            self.items.remove(0);
        }
        let moved = |at: usize| at + shift - usize::from(seam.is_some());
        before.items.append(&mut self.items);
        before.calls.extend(self.calls.drain().map(|(id, at)| (id, moved(at))));
        before.reads.extend(self.reads.drain().map(|(at, members)| (moved(at), members)));
        before.places.extend(self.places.drain());
        if let Some(last) = seam {
            before.read_again(last);
        }
        *self = before;
    }

    /// Forgets the oldest items, all but the last `keep`.
    pub fn keep_last(&mut self, keep: usize) {
        let gone = self.items.len().saturating_sub(keep);
        if gone == 0 {
            return;
        }
        self.items.drain(..gone);
        self.calls = self.calls.drain().filter(|(_, at)| *at >= gone).map(|(id, at)| (id, at - gone)).collect();
        self.reads = self.reads.drain().filter(|(at, _)| *at >= gone).map(|(at, members)| (at - gone, members)).collect();
        self.places.retain(|id, _| self.calls.contains_key(id));
    }

    /// Everything is forgotten: the transcript starts again.
    pub fn clear(&mut self) {
        *self = Conversation::new(self.agent);
    }

    /// Where the diff or the output of the step with this id is.
    pub fn place(&self, id: &str) -> Option<DetailRef> {
        self.places.get(id).copied()
    }

    /// The diff or the output of the step with this id, from `line`, which is
    /// the line at its place.
    pub fn detail_in(&self, id: &str, line: &str) -> Option<StepDetail> {
        match self.agent {
            Agent::Claude => claude::detail(line, id),
            Agent::Codex => codex::detail(line, id),
        }
    }

    /// The same, read from the transcript at `path`. `None` for a step that
    /// has none, and when the line is not what it was.
    pub fn detail(&self, path: &Path, id: &str) -> io::Result<Option<StepDetail>> {
        match self.place(id) {
            Some(place) => Ok(self.detail_in(id, &read_at(path, place)?)),
            None => Ok(None),
        }
    }

    fn add(&mut self, item: Item) -> Update {
        self.items.push(item);
        Update::Added(self.items.len() - 1)
    }

    /// A step starts, or is there whole. One that reads a file joins the step
    /// before it when that reads too.
    fn call(&mut self, mut step: Step, file: Option<String>) -> Update {
        if self.calls.contains_key(&step.id) {
            // The same line twice, as when a file is read again from its start.
            return Update::Changed(self.calls[&step.id]);
        }
        if let Some((outcome, place)) = self.orphans.remove(&step.id) {
            if outcome.detail {
                self.places.insert(step.id.clone(), place);
            }
            settle(&mut step, outcome, place);
        }
        let Some(file) = file.filter(|_| step.kind == StepKind::Read) else {
            self.calls.insert(step.id.clone(), self.items.len());
            return self.add(Item::Step(step));
        };
        let member = Member { call: step.id.clone(), file, pending: step.pending, failed: step.failed };
        let last = self.items.len().wrapping_sub(1);
        if let (Some(Item::Step(_)), Some(members)) = (self.items.last(), self.reads.get_mut(&last)) {
            members.push(member);
            self.calls.insert(step.id, last);
            self.read_again(last);
            return Update::Changed(last);
        }
        self.calls.insert(step.id.clone(), self.items.len());
        self.reads.insert(self.items.len(), vec![member]);
        let update = self.add(Item::Step(step));
        self.read_again(self.items.len() - 1);
        update
    }

    /// The result of a call. One whose call was not seen is kept for older
    /// lines.
    fn outcome(&mut self, id: &str, outcome: Outcome, place: DetailRef) -> Option<Update> {
        let Some(&at) = self.calls.get(id) else {
            if self.orphans.len() < limits::ORPHANS {
                self.orphans.insert(id.to_string(), (outcome, place));
            }
            return None;
        };
        if let Some(members) = self.reads.get_mut(&at) {
            if let Some(member) = members.iter_mut().find(|member| member.call == id) {
                (member.pending, member.failed) = (false, outcome.failed);
            }
            self.read_again(at);
        } else if let Some(Item::Step(step)) = self.items.get_mut(at) {
            if outcome.detail {
                self.places.insert(id.to_string(), place);
            }
            settle(step, outcome, place);
        }
        Some(Update::Changed(at))
    }

    /// Says anew what the step at `at` read.
    fn read_again(&mut self, at: usize) {
        let (Some(Item::Step(step)), Some(members)) = (self.items.get_mut(at), self.reads.get(&at)) else {
            return;
        };
        let names: Vec<&str> = members.iter().map(|member| file_name(&member.file)).collect();
        step.title = match names.as_slice() {
            [one] => one_line(&format!("Read {one}"), limits::TITLE),
            many => format!("Read {} files", many.len()),
        };
        step.note = (names.len() > 1).then(|| capped(&names.join(", "), limits::NOTE));
        step.pending = members.iter().any(|member| member.pending);
        step.failed = members.iter().any(|member| member.failed);
    }
}

/// `step` came out as `outcome`, in the line at `place`.
fn settle(step: &mut Step, outcome: Outcome, place: DetailRef) {
    step.pending = false;
    step.failed = outcome.failed;
    step.result = outcome.result.map(|result| capped(&result, limits::NOTE));
    step.excerpt = outcome.excerpt;
    (step.added, step.removed) = (outcome.added, outcome.removed);
    if let Some(title) = outcome.title {
        step.title = one_line(&title, limits::TITLE);
    }
    step.detail_ref = outcome.detail.then_some(place);
}
