//! One conversation as a phone reads it: the end of a transcript, followed as
//! it grows, and what lies before it a page at a time.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use nyx_agents::{Agent, Info};
use nyx_agents::transcript::{Backward, Conversation, Item, Joined, Sent, StepDetail, Tail, Update, read_picture, subagents_folder};
use nyx_remote::{AgentItem, SubState};
use nyx_remote::limits::MAX_AGENT_ITEMS;

use super::subs::{Heard, Subs};
use super::told;

/// How much of a transcript is read at once. A line that is longer is passed over,
/// and one with a picture in it is long: Claude Code writes that twice.
const PAGE: usize = if cfg!(test) { 1024 * 1024 } else { 16 * 1024 * 1024 };
/// So many pages are read towards the beginning before the items there are have
/// to do. Most of a transcript is no conversation.
const PAGES: usize = 8;
/// Once so many items came while it was open, only the end is kept.
const MOST: usize = 4000;

pub struct Convo {
    agent: Agent,
    path: PathBuf,
    tail: Tail,
    before: Backward,
    items: Conversation,
    /// The place of the oldest item that a phone was given with the end of the
    /// conversation: a change of one before it is not told, as it would be taken
    /// for a new one.
    first: usize,
    /// How many items came at the end since it was opened.
    came: usize,
    /// Items that became a part of one before them, by the ids they had.
    joined: HashMap<String, Part>,
    subs: Subs,
    /// Whether the agent was gone at the last look.
    over: bool,
    /// It is of a subagent.
    side: bool,
}

/// Where an item went that is none any more.
struct Part {
    /// The id of the item that it is a part of.
    into: String,
    /// The id of the one that came after it. What lies between the two is older than
    /// it, for a phone that has it still.
    next: Option<String>,
}

/// What is new since the last look.
#[derive(Debug, Default, PartialEq)]
pub struct News {
    /// It is another conversation: `items` are all there are.
    pub reset: bool,
    pub items: Vec<AgentItem>,
}

impl Convo {
    /// The end of the transcript at `path`, which need not be there yet.
    pub fn open(agent: Agent, path: &Path, heard: &Heard) -> Self {
        Self::of(agent, path, heard, Conversation::new(agent), subagents_folder(path), false)
    }

    /// The same for the transcript of a subagent. All of a session have their files in
    /// one `folder`.
    pub fn open_sub(agent: Agent, path: &Path, folder: &Path, heard: &Heard) -> Self {
        Self::of(agent, path, heard, Conversation::of_subagent(agent), folder.into(), true)
    }

    fn of(agent: Agent, path: &Path, heard: &Heard, items: Conversation, folder: PathBuf, side: bool) -> Self {
        let mut subs = Subs::new(folder);
        subs.hear(heard);
        let tail = Tail::from_end(path).unwrap_or_else(|_| Tail::from_start(path));
        let mut convo = Self { agent, path: path.into(), before: tail.backward(), tail, items, first: 0, came: 0, joined: HashMap::new(), subs, over: false, side };
        convo.fill();
        convo
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads back until there are as many items as a phone is shown at first.
    fn fill(&mut self) {
        let _ = self.back_to(|convo| convo.items.items().iter().filter(|item| !item.is_note()).nth(MAX_AGENT_ITEMS - 1).is_some());
        self.first = self.newest();
    }

    /// The place from which on there are as many items as a phone is shown at first. The
    /// notes are not counted: a phone that does not know them has as many.
    fn newest(&self) -> usize {
        let mut rest = self.items.items().iter().enumerate().rev().filter(|(_, item)| !item.is_note());
        rest.nth(MAX_AGENT_ITEMS - 1).map_or(0, |(at, _)| at)
    }

    /// The newest items.
    pub fn view(&mut self) -> Vec<AgentItem> {
        self.over = self.subs.is_over();
        let items = &self.items.items()[self.first..];
        self.subs.show(items);
        items.iter().map(|item| told::item(item, &self.subs)).collect()
    }

    /// What is known of its subagents beside what the transcript says.
    pub fn hear(&mut self, heard: &Heard) {
        self.subs.hear(heard);
    }

    /// How many subagents work now. Of a subagent only its own are known.
    pub fn running(&self) -> u32 {
        self.subs.running(self.items.items(), !self.side)
    }

    /// Where the subagent writes that the step `item` started, and all others do.
    pub fn sub(&mut self, item: &str) -> Option<(PathBuf, PathBuf)> {
        let path = self.subs.transcript(self.items.items(), item)?;
        Some((path, self.subs.folder().into()))
    }

    pub fn sub_state(&self, item: &str) -> SubState {
        self.subs.state_of(self.items.items(), item)
    }

    /// What the agent runs with, as far as its transcript says it.
    pub fn info(&self) -> &Info {
        self.items.info()
    }

    /// Reads on, with what was `sent` to the agent from a phone. An error is one of the
    /// file, which may not be there yet.
    pub fn look(&mut self, sent: &[Sent]) -> io::Result<News> {
        let mut news = News::default();
        let mut places: Vec<usize> = Vec::new();
        loop {
            let batch = match self.tail.poll(PAGE) {
                Ok(batch) => batch,
                // What was read before is told all the same, and the rest next time.
                Err(_) if news.reset || !places.is_empty() => break,
                Err(error) => return Err(error),
            };
            if batch.restarted {
                self.items.clear();
                self.joined.clear();
                places.clear();
                (self.first, self.before, news.reset) = (0, self.tail.backward(), true);
            }
            for line in &batch.lines {
                for update in self.items.feed(line) {
                    news.reset |= self.takes(update, &mut places);
                }
                for joined in self.items.take_joined() {
                    self.joins(joined);
                }
            }
            if !batch.more {
                break;
            }
        }
        for update in self.items.sent(sent) {
            self.takes(update, &mut places);
        }
        if news.reset {
            self.first = self.newest();
            places = (self.first..self.items.items().len()).collect();
        }
        let shown = &self.items.items()[self.first..];
        places.extend(self.subs.look(shown).into_iter().map(|at| at + self.first));
        // What was not done yet went with the agent.
        if std::mem::replace(&mut self.over, self.subs.is_over()) != self.over {
            places.extend((self.first..self.items.items().len()).filter(|&at| matches!(&self.items.items()[at], Item::Step(step) if step.pending)));
        }
        places.sort_unstable();
        places.dedup();
        news.items = places.iter().map(|&at| told::item(&self.items.items()[at], &self.subs)).collect();
        if self.came > MOST {
            self.forget();
        }
        Ok(news)
    }

    /// Notes in `places` what an update did. Whether all is to be told anew: a phone has
    /// no word for one item that goes.
    fn takes(&mut self, update: Update, places: &mut Vec<usize>) -> bool {
        let (Update::Added(at) | Update::Changed(at) | Update::Removed(at)) = update;
        self.came += usize::from(matches!(update, Update::Added(_)));
        if matches!(update, Update::Removed(_)) {
            places.retain(|place| *place != at);
            places.iter_mut().filter(|place| **place > at).for_each(|place| *place -= 1);
            self.follows_on(at);
            if at < self.first {
                self.first -= 1;
                return false;
            }
            return true;
        }
        if at >= self.first && places.last() != Some(&at) {
            places.push(at);
        }
        false
    }

    /// An item is a part of another one now, for who still knows it by the id it had.
    fn joins(&mut self, joined: Joined) {
        self.joined.values_mut().filter(|part| part.into == joined.id).for_each(|part| part.into.clone_from(&joined.into));
        self.joined.insert(joined.id, Part { into: joined.into, next: joined.next });
    }

    /// The item that was at `at` is gone: what came before it comes before the next one now.
    fn follows_on(&mut self, at: usize) {
        let items = self.items.items();
        let there = |id: &String| items.iter().any(|item| item.id() == id);
        for part in self.joined.values_mut().filter(|part| part.next.as_ref().is_some_and(|next| !there(next))) {
            part.next = items.get(at).map(|item| item.id().to_string());
        }
    }

    /// Keeps only the end, as if it was opened now.
    fn forget(&mut self) {
        let first = self.items.items().get(self.first).map(|item| item.id().to_string());
        self.came = 0;
        self.items.clear();
        self.joined.clear();
        self.before = Backward::new(&self.path, self.tail.offset());
        self.fill();
        // The first one may be a part of what it was.
        self.first = first.and_then(|id| self.place(&id)).unwrap_or(0).max(1).min(self.items.items().len());
    }

    fn place(&self, id: &str) -> Option<usize> {
        let id = self.joined.get(id).map_or(id, |part| &part.into);
        self.items.items().iter().position(|item| item.id() == id)
    }

    /// Reads pages towards the beginning until `enough`, or there are no more.
    fn back_to(&mut self, enough: impl Fn(&Self) -> bool) -> io::Result<()> {
        for _ in 0..PAGES {
            if self.before.done() || enough(self) {
                break;
            }
            let lines = self.before.page(PAGE)?;
            let had = self.items.items().len();
            let joined = self.items.prepend(&lines);
            let more = self.items.items().len() + usize::from(joined.is_some()) - had;
            self.first += more;
            // Files read on both sides of where the two meet are one item now.
            if let Some(joined) = joined {
                self.first -= usize::from(more + joined.at < self.first);
                self.joins(joined);
            }
        }
        Ok(())
    }

    /// The up to `count` items before the one with the id `before`, and whether
    /// there are others before them.
    pub fn older(&mut self, before: &str, count: usize) -> Result<(Vec<AgentItem>, bool), String> {
        let gone = "this part of the conversation is not there any more";
        self.back_to(|convo| convo.place(before).is_some_and(|at| at >= count)).map_err(|error| cannot(&error))?;
        let at = self.place(before).ok_or(gone)?;
        // One that became a part of another is shown with that.
        let end = self.joined.get(before).map_or(at, |part| part.next.as_deref().and_then(|next| self.place(next)).unwrap_or(at + 1));
        let start = end.saturating_sub(count);
        let items = self.items.items()[start..end].iter().map(|item| told::item(item, &self.subs)).collect();
        Ok((items, start > 0 || !self.before.done()))
    }

    /// What the step with this id did.
    pub fn detail(&self, id: &str) -> Result<StepDetail, String> {
        self.items.detail(&self.path, id).map_err(|error| cannot(&error))?.ok_or_else(|| "nothing more is known of this step".into())
    }

    /// The bytes of a picture of the item with the id `item`. The app on the phone knows by
    /// these words that one is gone, and does not offer to try again.
    pub fn picture(&self, item: &str, picture: &str) -> Result<Vec<u8>, String> {
        let gone = "this picture is not there any more";
        let at = self.place(item).ok_or(gone)?;
        let picture = self.items.items()[at].pictures().iter().find(|is| is.id == picture).ok_or(gone)?;
        read_picture(&self.path, picture).map(|read| read.bytes).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => gone.into(),
            _ => format!("the picture cannot be read: {error}"),
        })
    }

    pub fn agent(&self) -> Agent {
        self.agent
    }
}

fn cannot(error: &io::Error) -> String {
    format!("the conversation cannot be read: {error}")
}

#[cfg(test)]
mod tests;
