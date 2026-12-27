//! One conversation as a phone reads it: the end of a transcript, followed as
//! it grows, and what lies before it a page at a time.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use nyx_agents::{Agent, Info};
use nyx_agents::transcript::{Backward, Conversation, Item, Sent, StepDetail, Tail, Update, read_picture, subagents_folder};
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
    /// Items that became a part of the one before them, and which that is.
    joined: HashMap<String, String>,
    subs: Subs,
    /// Whether the agent was gone at the last look.
    over: bool,
    /// It is of a subagent.
    side: bool,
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
        let _ = self.back_to(|convo| convo.items.items().len() >= MAX_AGENT_ITEMS);
        self.first = self.items.items().len().saturating_sub(MAX_AGENT_ITEMS);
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
            }
            if !batch.more {
                break;
            }
        }
        for update in self.items.sent(sent) {
            self.takes(update, &mut places);
        }
        if news.reset {
            self.first = self.items.items().len().saturating_sub(MAX_AGENT_ITEMS);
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
        let id = self.joined.get(id).map_or(id, |joined| joined);
        self.items.items().iter().position(|item| item.id() == id)
    }

    /// Reads pages towards the beginning until `enough`, or there are no more.
    fn back_to(&mut self, enough: impl Fn(&Self) -> bool) -> io::Result<()> {
        for _ in 0..PAGES {
            if self.before.done() || enough(self) {
                break;
            }
            let lines = self.before.page(PAGE)?;
            let first = self.items.items().first().map(|item| item.id().to_string());
            let had = self.items.items().len();
            self.items.prepend(&lines);
            let more = self.items.items().len() - had;
            self.first += more;
            // Files read on both sides of where the two meet are one item now.
            if let (Some(old), Some(item)) = (first, self.items.items().get(more))
                && item.id() != old
            {
                let id = item.id().to_string();
                self.joined.values_mut().filter(|joined| **joined == old).for_each(|joined| joined.clone_from(&id));
                self.joined.insert(old, id);
                if self.first == more {
                    self.first += 1;
                }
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
        let end = if self.joined.contains_key(before) { at + 1 } else { at };
        let start = end.saturating_sub(count);
        let items = self.items.items()[start..end].iter().map(|item| told::item(item, &self.subs)).collect();
        Ok((items, start > 0 || !self.before.done()))
    }

    /// What the step with this id did.
    pub fn detail(&self, id: &str) -> Result<StepDetail, String> {
        self.items.detail(&self.path, id).map_err(|error| cannot(&error))?.ok_or_else(|| "nothing more is known of this step".into())
    }

    /// The bytes of a picture of the item with the id `item`.
    pub fn picture(&self, item: &str, picture: &str) -> Result<Vec<u8>, String> {
        let gone = "this picture is not there any more";
        let at = self.place(item).ok_or(gone)?;
        let picture = self.items.items()[at].pictures().iter().find(|is| is.id == picture).ok_or(gone)?;
        read_picture(&self.path, picture).map(|read| read.bytes).map_err(|error| format!("the picture cannot be read: {error}"))
    }

    pub fn agent(&self) -> Agent {
        self.agent
    }
}

fn cannot(error: &io::Error) -> String {
    format!("the conversation cannot be read: {error}")
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::io::Write as _;

    use nyx_remote::{AgentStep, PictureSource};

    use super::*;

    pub(super) fn said(n: usize) -> String {
        format!(r#"{{"type":"assistant","uuid":"m{n}","message":{{"role":"assistant","content":[{{"type":"text","text":"Message {n}"}}]}}}}"#) + "\n"
    }

    fn reads(n: usize) -> String {
        format!(r#"{{"type":"assistant","uuid":"u{n}","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"r{n}","name":"Read","input":{{"file_path":"/w/f{n}.rs"}}}}]}}}}"#) + "\n"
    }

    fn done(n: usize) -> String {
        format!(r#"{{"type":"user","uuid":"d{n}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"r{n}","content":"x"}}]}}}}"#) + "\n"
    }

    struct File(PathBuf);

    impl File {
        fn new(name: &str, text: &str) -> Self {
            let path = std::env::temp_dir().join(format!("nyx-convo-{}-{name}.jsonl", std::process::id()));
            std::fs::write(&path, text).unwrap();
            Self(path)
        }

        fn add(&self, text: &str) {
            std::fs::OpenOptions::new().append(true).create(true).open(&self.0).unwrap().write_all(text.as_bytes()).unwrap();
        }

        fn open(&self) -> Convo {
            Convo::open(Agent::Claude, &self.0, &Heard::default())
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn many(range: std::ops::Range<usize>) -> String {
        range.fold(String::new(), |mut text, n| {
            let _ = write!(text, "{}", said(n));
            text
        })
    }

    fn ids(items: &[AgentItem]) -> Vec<&str> {
        items.iter().map(AgentItem::id).collect()
    }

    #[test]
    fn the_end_is_shown_and_then_what_comes() {
        let file = File::new("end", &many(0..500));
        let mut convo = file.open();
        let view = convo.view();
        assert_eq!((view.len(), view.last().map(AgentItem::id)), (MAX_AGENT_ITEMS, convo.view().last().map(AgentItem::id)));
        assert_eq!(convo.look(&[]).unwrap(), News::default());
        file.add(&(said(500) + &reads(1)));
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, news.items.len()), (false, 2));
        let pending = |item: &AgentItem| matches!(item, AgentItem::Step(step) if step.pending);
        assert_eq!(news.items.iter().map(pending).collect::<Vec<_>>(), [false, true]);
        file.add(&done(1));
        let items = convo.look(&[]).unwrap().items;
        assert_eq!(ids(&items), ["r1"], "the same step, with its result");
        assert!(!pending(&items[0]));
    }

    fn waits(operation: &str, text: &str) -> String {
        format!(r#"{{"type":"queue-operation","operation":"{operation}","timestamp":"2026-12-27T15:20:01.000Z","content":"{text}"}}"#) + "\n"
    }

    fn queued(items: &[AgentItem]) -> Vec<(&str, bool)> {
        items.iter().filter_map(|item| if let AgentItem::Prompt { text, queued, .. } = item { Some((&**text, *queued)) } else { None }).collect()
    }

    #[test]
    fn what_waits_is_told_and_what_is_taken_back_goes() {
        let file = File::new("waits", &many(0..500));
        let mut convo = file.open();
        convo.view();
        file.add(&(waits("enqueue", "one") + &waits("enqueue", "two") + &said(500)));
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, news.items.len(), queued(&news.items)), (false, 3, vec![("one", true), ("two", true)]));
        let id = news.items[1].id().to_string();
        // Read by the agent: only that item is told, and it is the same one.
        file.add(&(r#"{"type":"attachment","uuid":"a","timestamp":"2026-12-27T15:20:01.000Z","attachment":{"type":"queued_command","prompt":"two","commandMode":"prompt","origin":{"kind":"human"}}}"#.to_string() + "\n"));
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, ids(&news.items), queued(&news.items)), (false, vec![&*id], vec![("two", false)]));
        // Taken back, with something said in the same look: all is told anew.
        file.add(&(said(501) + &waits("popAll", "one") + &said(502)));
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, news.items.len(), queued(&news.items)), (true, MAX_AGENT_ITEMS, vec![("two", false)]));
        assert_eq!(ids(&news.items)[MAX_AGENT_ITEMS - 4..], [&*id, "m500", "m501", "m502"]);
        assert_eq!(convo.view(), news.items);
        assert_eq!(convo.look(&[]).unwrap(), News::default());
    }

    #[test]
    fn what_was_not_done_goes_with_the_agent() {
        let file = File::new("gone", &(said(1) + &reads(1)));
        let mut convo = file.open();
        convo.view();
        let is = |item: &AgentItem| if let AgentItem::Step(step) = item { (step.pending, step.failed, step.result.clone()) } else { panic!("{item:?}") };
        convo.hear(&Heard { over: true, ..Heard::default() });
        let items = convo.look(&[]).unwrap().items;
        assert_eq!((ids(&items), is(&items[0])), (vec!["r1"], (false, true, Some("stopped".into()))));
        assert_eq!(convo.look(&[]).unwrap(), News::default(), "it is told once");
        assert_eq!(is(&convo.view()[1]), (false, true, Some("stopped".into())));
    }

    /// Every phone waits for its conversation meanwhile.
    #[test]
    fn a_long_file_that_is_another_one_is_read_in_a_moment() {
        let file = File::new("replaced", &many(0..10));
        let mut convo = file.open();
        let other = file.0.with_extension("other");
        std::fs::write(&other, many(0..60_000)).unwrap();
        std::fs::rename(&other, &file.0).unwrap();
        let began = std::time::Instant::now();
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, news.items.len(), news.items.last().map(AgentItem::id)), (true, MAX_AGENT_ITEMS, Some("m59999")));
        assert!(began.elapsed() < std::time::Duration::from_secs(4), "{:?}", began.elapsed());
    }

    #[test]
    fn a_file_with_nothing_to_show_in_its_end_is_no_panic() {
        let mut convo = File::new("nothing", &"{\"type\":\"noise\"}\n".repeat(9)).open();
        convo.forget();
        assert_eq!(convo.view(), []);
    }

    #[test]
    fn what_lies_before_is_read_page_by_page() {
        // More than one page of the file, most of which says nothing.
        let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(20_000)) + "\n";
        let text: String = (0..500).map(|n| said(n) + &noise).collect();
        let file = File::new("older", &text);
        let mut convo = file.open();
        let view = convo.view();
        let mut all: Vec<AgentItem> = view.clone();
        loop {
            let (mut items, more) = convo.older(all[0].id(), 70).unwrap();
            assert!(items.len() <= 70);
            items.append(&mut all);
            all = items;
            if !more {
                break;
            }
        }
        assert_eq!(all.len(), 500);
        let texts: Vec<String> = all.iter().map(|item| if let AgentItem::Message { markdown, .. } = item { markdown.clone() } else { String::new() }).collect();
        assert_eq!(texts, (0..500).map(|n| format!("Message {n}")).collect::<Vec<_>>());
        assert_eq!(convo.view(), view, "what a phone has first is as it was");
        assert!(convo.older("no such", 5).is_err());
    }

    #[test]
    fn an_older_item_that_changes_is_not_told_as_new() {
        // Its result comes when 200 others were said since.
        let file = File::new("late", &(reads(1) + &many(0..300)));
        let mut convo = file.open();
        file.add(&done(1));
        assert_eq!(convo.look(&[]).unwrap(), News::default());
        let first = convo.view()[0].id().to_string();
        let (items, more) = convo.older(&first, 200).unwrap();
        assert_eq!((items.len(), items[0].id(), more), (101, "r1", false));
    }

    #[test]
    fn a_file_that_starts_again_is_another_conversation() {
        let file = File::new("again", &many(0..9));
        let mut convo = file.open();
        std::fs::write(&file.0, said(77)).unwrap();
        let news = convo.look(&[]).unwrap();
        assert_eq!((news.reset, news.items.len()), (true, 1));
        assert_eq!(convo.view(), news.items);
    }

    #[test]
    fn a_picture_is_read_when_it_is_asked_for_and_only_of_its_item() {
        let recorded = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/nyx-agents/tests/fixtures/transcripts/pictures.jsonl");
        let file = File::new("pictures", &(many(0..3) + &std::fs::read_to_string(recorded).unwrap()));
        let mut convo = file.open();
        let mut seen = Vec::new();
        for item in convo.view() {
            let (AgentItem::Prompt { id, pictures, .. } | AgentItem::Step(AgentStep { id, pictures, .. })) = item else { continue };
            for picture in pictures {
                assert!(convo.picture(&id, &picture.id).unwrap().starts_with(b"\x89PNG"), "{picture:?}");
                assert!(convo.picture("m1", &picture.id).is_err() && convo.picture(&id, "no such").is_err());
                seen.push(picture.source);
            }
        }
        assert_eq!(seen, [PictureSource::Prompt, PictureSource::Read, PictureSource::Screenshot, PictureSource::Tool, PictureSource::Tool, PictureSource::Prompt]);
    }

    #[test]
    fn a_transcript_that_is_not_there_yet_is_waited_for() {
        let file = File::new("later", "");
        std::fs::remove_file(&file.0).unwrap();
        let mut convo = file.open();
        assert!(convo.look(&[]).is_err() && convo.view().is_empty());
        file.add(&said(1));
        assert_eq!(convo.look(&[]).unwrap().items.len(), 1);
    }

    #[test]
    fn a_long_one_is_kept_only_at_its_end() {
        let file = File::new("long", &many(0..10));
        let mut convo = file.open();
        let first = convo.view()[0].clone();
        let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(2_000_000)) + "\n";
        file.add(&(many(10..MOST) + &noise + &many(MOST..MOST + 100 + MAX_AGENT_ITEMS)));
        assert_eq!(convo.look(&[]).unwrap().items.len(), MOST + 90 + MAX_AGENT_ITEMS);
        assert!(convo.items.items().len() < MOST);
        file.add(&said(9_999));
        assert_eq!(convo.look(&[]).unwrap().items.len(), 1);
        // What is not kept is read again.
        let newest = convo.view().last().unwrap().id().to_string();
        let (items, _) = convo.older(&newest, 2 * MOST).unwrap();
        assert_eq!(items[0], first);
    }

    #[test]
    fn files_read_across_two_pages_are_one_item() {
        let noise = format!(r#"{{"type":"noise","text":"{}"}}"#, "x".repeat(600_000)) + "\n";
        // Two pages, with a read on both sides of where they meet.
        let file = File::new("seam", &(said(0) + &reads(1) + &done(1) + &noise + &noise + &reads(2) + &done(2) + &many(1..MAX_AGENT_ITEMS)));
        let mut convo = file.open();
        assert_eq!(convo.view()[0].id(), "r2");
        let (items, more) = convo.older("r2", 50).unwrap();
        assert_eq!((ids(&items).last(), items.len(), more), (Some(&"r1"), 2, false));
        assert_eq!(convo.older("r2", 50).unwrap().0, items, "it is still known by the id it had");
    }
}
