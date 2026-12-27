//! The items of a conversation, as the lines of a transcript add up to them.
//!
//! A tool call is a step from the line that calls it, pending until the line
//! with its result comes and changes the same step. Files read one after
//! another are one step. Of a result only its place is kept.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use super::picture::{Picture, PictureBytes, PictureSource, read_picture};
use super::subagent::{SubNews, SubWhat};
use super::queue::{From, Queue, QueueNews, Sent};
use super::tail::{Line, read_at};
use super::{DetailRef, Item, Outcome, Row, Step, StepDetail, StepKind, claude, codex, limits, refusal};
use crate::Millis;
use crate::hook::Agent;
use crate::info::Info;
use crate::text::{capped, file_name, one_line};

/// What a line did to the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    /// The item at this place is new: the last one.
    Added(usize),
    /// The item at this place is another than it was.
    Changed(usize),
    /// The item that was at this place is gone, and those after it moved up: the person
    /// took back what the agent had not read. An update after this one counts without it.
    Removed(usize),
}

/// One file of a step that reads.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Member {
    call: String,
    file: String,
    pending: bool,
    failed: bool,
    refused: bool,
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
    /// The calls that give back a picture of a screen.
    screens: HashSet<String>,
    /// What was said of subagents whose step lies before what was read.
    waiting: Vec<(SubNews, DetailRef)>,
    /// What the person said that the agent has not read yet.
    queue: Queue,
    /// It is of a subagent.
    side: bool,
    info: Info,
}

impl Conversation {
    pub fn new(agent: Agent) -> Self {
        Self { agent, items: Vec::new(), calls: HashMap::new(), places: HashMap::new(), reads: HashMap::new(), orphans: HashMap::new(), screens: HashSet::new(), waiting: Vec::new(), queue: Queue::default(), side: false, info: Info::default() }
    }

    /// The conversation that a subagent has with the agent that started it, from the
    /// transcript of its own.
    pub fn of_subagent(agent: Agent) -> Self {
        Self { side: true, ..Self::new(agent) }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// What the agent runs with, as the newest lines say it.
    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Takes in the next line of the transcript. Most lines are no part of the
    /// conversation and change nothing.
    pub fn feed(&mut self, line: &Line) -> Vec<Update> {
        let rows = match self.agent {
            Agent::Claude => claude::rows(&line.text, self.side),
            Agent::Codex => codex::rows(&line.text),
        };
        let mut updates = Vec::new();
        for row in rows {
            let update = match row {
                Row::Runs(info) => {
                    self.info = info.over(std::mem::take(&mut self.info));
                    None
                }
                Row::Prompt { id, text, mut pictures, from, at } => {
                    pictures.iter_mut().for_each(|picture| picture.shift(line.offset));
                    updates.append(&mut self.prompt(id, capped(&text, limits::TEXT), pictures, from, at));
                    None
                }
                Row::Queue(news) => self.queued(news, line.offset),
                Row::Message { id, markdown } => Some(self.add(Item::Message { id, markdown: capped(&markdown, limits::TEXT) })),
                Row::Call { step, file, screen } => {
                    if screen {
                        self.screens.insert(step.id.clone());
                    }
                    Some(self.call(step, file))
                }
                Row::Outcome { id, mut outcome } => {
                    outcome.pictures.iter_mut().for_each(|picture| picture.shift(line.offset));
                    self.outcome(&id, outcome, line.place())
                }
                Row::Subagent(news) => self.hear(news, line.place()),
                Row::Done { mut step, file, detail } => {
                    if detail {
                        step.detail_ref = Some(line.place());
                        self.places.insert(step.id.clone(), line.place());
                    }
                    Some(self.call(step, file))
                }
            };
            // A place is not the same item any more once one before it is gone.
            if let Some(update) = update.filter(|update| matches!(update, Update::Removed(_)) || !updates.contains(update)) {
                updates.push(update);
            }
        }
        updates
    }

    /// Puts lines that lie right before all that was fed in front, as a page
    /// of [`Backward`](super::Backward) has them. A call among them whose
    /// result was fed already gets it.
    pub fn prepend(&mut self, older: &[Line]) {
        let mut before = Conversation { side: self.side, ..Conversation::new(self.agent) };
        for line in older {
            before.feed(line);
        }
        for (id, (outcome, place)) in std::mem::take(&mut self.orphans) {
            if before.outcome(&id, outcome.clone(), place).is_none() {
                before.orphans.insert(id, (outcome, place));
            }
        }
        for (news, place) in std::mem::take(&mut self.waiting) {
            before.hear(news, place);
        }
        let (gone, settled) = self.queue.follows(std::mem::take(&mut before.queue));
        for id in &settled {
            before.settle_prompt(id);
        }
        for id in &gone {
            before.remove(id);
        }
        // Files read on both sides of where the two meet are one step.
        let shift = before.items.len();
        let seam = shift.checked_sub(1).filter(|last| before.reads.contains_key(last) && self.reads.contains_key(&0));
        if let (Some(last), Some(mut members)) = (seam, seam.and_then(|_| self.reads.remove(&0))) {
            before.reads.entry(last).or_default().append(&mut members);
            if let (Item::Step(mut joined), Some(Item::Step(step))) = (self.items.remove(0), before.items.get_mut(last)) {
                step.pictures.append(&mut joined.pictures);
            }
        }
        let moved = |at: usize| at + shift - usize::from(seam.is_some());
        before.items.append(&mut self.items);
        before.calls.extend(self.calls.drain().map(|(id, at)| (id, moved(at))));
        before.reads.extend(self.reads.drain().map(|(at, members)| (moved(at), members)));
        before.places.extend(self.places.drain());
        before.screens.extend(self.screens.drain());
        before.info = std::mem::take(&mut self.info).over(before.info);
        before.queue = std::mem::take(&mut self.queue);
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
        self.screens.retain(|id| self.calls.contains_key(id));
    }

    /// Everything is forgotten: the transcript starts again.
    pub fn clear(&mut self) {
        *self = Conversation { side: self.side, ..Conversation::new(self.agent) };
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

    /// The picture with this id, of whichever item.
    pub fn find_picture(&self, id: &str) -> Option<&Picture> {
        self.items.iter().rev().flat_map(Item::pictures).find(|picture| picture.id == id)
    }

    /// The bytes of the picture with this id, read from the transcript at
    /// `path` or from the file that it names. An error when there is none with
    /// this id, when it is larger than [`limits::PICTURE`], and when what is in
    /// its place is no picture any more.
    pub fn picture(&self, path: &Path, id: &str) -> io::Result<PictureBytes> {
        let picture = self.find_picture(id).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there is no such picture in the conversation"))?;
        read_picture(path, picture)
    }

    /// Where the pictures come from that the call `id` gives back.
    fn source(&self, id: &str, reads: bool) -> PictureSource {
        match (reads, self.screens.contains(id)) {
            (true, _) => PictureSource::Read,
            (false, true) => PictureSource::Screenshot,
            (false, false) => PictureSource::Tool,
        }
    }

    /// Takes in what was `sent` to the agent from a phone, the newest last. All of it is
    /// given each time. It is shown only where the transcript says that something waits
    /// and not what, so never when the agent did not get it.
    pub fn sent(&mut self, sent: &[Sent]) -> Vec<Update> {
        let new = self.queue.guess(sent);
        new.into_iter().map(|(id, text)| self.add(Item::Prompt { id, text, pictures: Vec::new(), queued: true })).collect()
    }

    /// The person said something, or the agent read what waited. That keeps the place it
    /// was sent at, and its id.
    fn prompt(&mut self, id: String, text: String, pictures: Vec<Picture>, from: From, at: Option<Millis>) -> Vec<Update> {
        let time = at.unwrap_or(0);
        let place = self.queue.takes(&text, from, time).and_then(|item| self.place_of(&item));
        if let Some(at) = place {
            let id = self.items[at].id().to_string();
            self.items[at] = Item::Prompt { id, text, pictures, queued: false };
            return vec![Update::Changed(at)];
        }
        if from != From::Typed {
            self.queue.is_loose(&text);
        }
        let mut updates = Vec::new();
        if let Some(at) = at.filter(|_| from == From::Typed) {
            let (never, got) = self.queue.begins(at);
            updates.extend(got.iter().filter_map(|id| self.settle_prompt(id)));
            updates.extend(never.iter().filter_map(|id| self.remove(id)));
        }
        updates.push(self.add(Item::Prompt { id, text, pictures, queued: false }));
        updates
    }

    fn queued(&mut self, news: QueueNews, offset: u64) -> Option<Update> {
        match news {
            QueueNews::Waits { text, at } => {
                let (id, text) = self.queue.waits(text.map(|text| capped(&text, limits::TEXT)), at.unwrap_or(0), offset)?;
                Some(self.add(Item::Prompt { id, text, pictures: Vec::new(), queued: true }))
            }
            QueueNews::Taken => {
                self.queue.taken();
                None
            }
            QueueNews::Settled { .. } => self.queue.ends(news).and_then(|id| self.settle_prompt(&id)),
            QueueNews::Gone { .. } => self.queue.ends(news).and_then(|id| self.remove(&id)),
        }
    }

    fn place_of(&self, id: &str) -> Option<usize> {
        self.items.iter().rposition(|item| item.id() == id)
    }

    /// The prompt `id` does not wait any more.
    fn settle_prompt(&mut self, id: &str) -> Option<Update> {
        let at = self.place_of(id)?;
        let Item::Prompt { queued, .. } = &mut self.items[at] else { return None };
        std::mem::replace(queued, false).then_some(Update::Changed(at))
    }

    fn remove(&mut self, id: &str) -> Option<Update> {
        let at = self.place_of(id)?;
        self.items.remove(at);
        let moved = |is: usize| is - usize::from(is > at);
        self.calls.values_mut().for_each(|is| *is = moved(*is));
        self.reads = self.reads.drain().map(|(is, members)| (moved(is), members)).collect();
        Some(Update::Removed(at))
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
        let mut refused = false;
        if let Some((mut outcome, place)) = self.orphans.remove(&step.id) {
            if outcome.detail {
                self.places.insert(step.id.clone(), place);
            }
            refused = outcome.refused;
            let source = self.source(&step.id, step.kind == StepKind::Read);
            let pictures = named(std::mem::take(&mut outcome.pictures), source, file.as_deref());
            settle(&mut step, Outcome { pictures, ..outcome }, place);
        }
        let Some(file) = file.filter(|_| step.kind == StepKind::Read) else {
            self.calls.insert(step.id.clone(), self.items.len());
            return self.add(Item::Step(step));
        };
        let member = Member { call: step.id.clone(), file, pending: step.pending, failed: step.failed, refused };
        let last = self.items.len().wrapping_sub(1);
        if let (Some(Item::Step(before)), Some(members)) = (self.items.last_mut(), self.reads.get_mut(&last)) {
            before.pictures.append(&mut step.pictures);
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
        let mut file = None;
        if let Some(member) = self.reads.get_mut(&at).and_then(|members| members.iter_mut().find(|member| member.call == id)) {
            (member.pending, member.failed, member.refused) = (false, outcome.failed, outcome.refused);
            file = Some(member.file.clone());
        }
        let source = self.source(id, file.is_some());
        let pictures = named(outcome.pictures, source, file.as_deref());
        let Some(Item::Step(step)) = self.items.get_mut(at) else { return None };
        if self.reads.contains_key(&at) {
            // Of each file of the step. The same line may come twice.
            let new = pictures.into_iter().filter(|new| step.pictures.iter().all(|old| old.id != new.id)).collect::<Vec<_>>();
            step.pictures.extend(new);
            self.read_again(at);
        } else {
            if outcome.detail {
                self.places.insert(id.to_string(), place);
            }
            settle(step, Outcome { pictures, ..outcome }, place);
        }
        Some(Update::Changed(at))
    }

    /// What became of a subagent, in the line at `place`. It is told by its step.
    fn hear(&mut self, news: SubNews, place: DetailRef) -> Option<Update> {
        let is = |item: &Item| matches!(item, Item::Step(Step { agent: Some(agent), .. }) if agent.id.as_deref() == Some(&news.agent));
        let Some(at) = self.items.iter().rposition(is) else {
            if self.waiting.len() == limits::ORPHANS {
                self.waiting.remove(0);
            }
            self.waiting.push((news, place));
            return None;
        };
        let Some(Item::Step(step)) = self.items.get_mut(at) else { return None };
        if !step.agent.as_mut().is_some_and(|agent| agent.hear(&news)) {
            return None;
        }
        let (failed, result, report) = match news.what {
            SubWhat::Resumed => (false, None, false),
            SubWhat::Ended { failed, result, report, .. } => (failed, result, report),
        };
        (step.pending, step.failed, step.result, step.detail_ref) = (false, failed, result, report.then_some(place));
        match step.detail_ref {
            Some(place) => drop(self.places.insert(step.id.clone(), place)),
            None => drop(self.places.remove(&step.id)),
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
        let refused = members.iter().all(|member| member.refused);
        if refused {
            step.title = refusal::settled(&step.title, true);
        }
        step.result = refused.then(|| refusal::result(step.kind));
        step.note = (names.len() > 1).then(|| capped(&names.join(", "), limits::NOTE));
        step.pending = members.iter().any(|member| member.pending);
        step.failed = members.iter().any(|member| member.failed);
    }
}

/// `step` came out as `outcome`, in the line at `place`.
fn settle(step: &mut Step, outcome: Outcome, place: DetailRef) {
    step.pending = false;
    if let Some(agent) = &mut step.agent {
        agent.came_out(&outcome);
    }
    step.failed = outcome.failed;
    step.result = if outcome.refused { Some(refusal::result(step.kind)) } else { outcome.result.map(|result| capped(&result, limits::NOTE)) };
    step.excerpt = outcome.excerpt;
    (step.added, step.removed) = (outcome.added, outcome.removed);
    step.title = one_line(&outcome.title.unwrap_or_else(|| refusal::settled(&step.title, outcome.refused)), limits::TITLE);
    step.detail_ref = outcome.detail.then_some(place);
    step.pictures = outcome.pictures;
}

/// `pictures` as those of a call that reads `file`, or does something else.
fn named(mut pictures: Vec<Picture>, source: PictureSource, file: Option<&str>) -> Vec<Picture> {
    for picture in &mut pictures {
        picture.source = source;
        picture.title = file.map(|file| one_line(file_name(file), limits::TITLE));
    }
    pictures
}
