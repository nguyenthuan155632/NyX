//! The conversations phones have open. The thread of the windows says what each
//! pane has ([`Talks::post`]) and never waits for a file. One thread reads the
//! open transcripts and tells what is new; a phone that opens one, or asks for
//! more of it, has it read on the thread of that request.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nyx_agents::{Agent, Info};
use nyx_agents::transcript::Sent;
use nyx_agents::state::Sub;
use nyx_remote::{AgentAsk, AgentChange, AgentGone, AgentInfo, AgentPage, AgentStatus, AgentView, Picture, StepDetail, SubState};

use super::convo::Convo;
use super::subs::Heard;
use super::told;
use crate::picture;

/// How often the open transcripts are looked at. A hook has it done at once.
const EVERY: Duration = Duration::from_millis(400);
/// What an agent runs with is told at most this often: how full its context is
/// changes with every answer.
const INFO_EVERY: Duration = Duration::from_secs(1);
/// A conversation is not closed this soon after it was asked for: the phone is
/// only about to have it open.
const OPENS: Duration = Duration::from_secs(10);

/// So many of the texts that phones sent to a pane are kept, for its conversation to
/// say what waits there (see [`Conversation::sent`](nyx_agents::transcript::Conversation::sent)).
const SENT: usize = 16;

/// What a pane has, as it was last said.
#[derive(Clone, Debug, PartialEq)]
pub struct Posted {
    pub agent: Agent,
    pub transcript: Option<PathBuf>,
    /// It has no transcript because nothing was said yet: the conversation is empty.
    pub new: bool,
    pub status: AgentStatus,
    pub ask: Option<AgentAsk>,
    /// What it runs with, but for what only its transcript says.
    pub info: AgentInfo,
    /// What its hooks said of its subagents, and since when it runs.
    pub subs: Vec<Sub>,
    pub began: Option<u64>,
    /// The pane is kept on the Mac.
    pub kept: bool,
}

impl Posted {
    fn told(&self) -> (AgentStatus, Option<AgentAsk>) {
        if self.kept || self.transcript.is_none() && !self.new {
            return (AgentStatus::Unavailable, self.ask.clone().filter(|_| !self.kept));
        }
        (self.status.clone(), self.ask.clone())
    }

    /// Before its conversation was read.
    fn nothing_yet(&self) -> AgentView {
        let (status, ask) = self.told();
        AgentView { status, ask, ..AgentView::default() }
    }

    fn info(&self, convo: Option<&Convo>) -> Option<AgentInfo> {
        if self.kept { None } else { told::info_with(self.info.clone(), convo.map(Convo::info)) }
    }

    fn heard(&self) -> Heard {
        Heard { subs: self.subs.clone(), began: self.began, over: matches!(self.status, AgentStatus::Stopped { .. }) }
    }

    fn open(&self) -> Option<Convo> {
        let path = self.transcript.as_ref().filter(|_| !self.kept)?;
        Some(Convo::open(self.agent, path, &self.heard()))
    }

    /// Whether `convo` is what a phone sees of it.
    fn is(&self, convo: Option<&Convo>) -> bool {
        let path = self.transcript.as_deref().filter(|_| !self.kept);
        path == convo.map(Convo::path) && convo.is_none_or(|convo| convo.agent() == self.agent)
    }
}

/// The conversation of a pane, or with an item that of the subagent which that
/// step started.
type Whose = (u64, Option<String>);

/// Who is told what is new.
pub trait Viewers {
    /// `sub`: the step that started the subagent, when it is of one.
    fn is_open(&self, pane: u64, sub: Option<&str>) -> bool;
    fn changed(&self, pane: u64, sub: Option<&str>, change: AgentChange);
}

/// One open conversation, and what the phones were told of it.
struct Talk {
    /// It was read once: whoever asks first does that.
    read: bool,
    convo: Option<Convo>,
    told: (AgentStatus, Option<AgentAsk>),
    info: Option<AgentInfo>,
    /// When that was told last.
    info_told: Option<Instant>,
    /// How many subagents work.
    running: u32,
    asked: Instant,
}

/// What is to be told of a subagent, as its agent has it.
struct SubNow {
    /// `None` when that is not its subagent any more.
    paths: Option<(PathBuf, PathBuf)>,
    told: (AgentStatus, Option<AgentAsk>),
    agent: Agent,
    heard: Heard,
}

#[derive(Default)]
pub struct Talks {
    posted: Mutex<Board>,
    wake: Condvar,
    /// Whoever holds one of these may be reading its file. Nobody holds two.
    open: Mutex<HashMap<Whose, Arc<Mutex<Talk>>>>,
}

#[derive(Default)]
struct Board {
    panes: HashMap<u64, Posted>,
    sent: HashMap<u64, Vec<Sent>>,
    /// Something was posted since the thread looked.
    news: bool,
    over: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const GONE: &str = "this pane has no conversation to read";
const NO_SUB: &str = "nothing is known of what this subagent does";

impl Talks {
    /// What `pane` has now: `None` when there is no agent in it. Has it read at
    /// once, as an agent that did something has most often written it down.
    pub fn post(&self, pane: u64, posted: Option<Posted>) {
        let mut board = lock(&self.posted);
        match posted {
            Some(posted) => drop(board.panes.insert(pane, posted)),
            None => {
                board.panes.remove(&pane);
                board.sent.remove(&pane);
            }
        }
        board.news = true;
        drop(board);
        self.wake.notify_all();
    }

    /// A text from a phone was typed in `pane`, with Return after it.
    pub fn sent(&self, pane: u64, text: String, at: u64) {
        let mut board = lock(&self.posted);
        let sent = board.sent.entry(pane).or_default();
        if sent.len() == SENT {
            sent.remove(0);
        }
        sent.push(Sent { text, at });
        board.news = true;
        drop(board);
        self.wake.notify_all();
    }

    fn sent_to(&self, pane: u64) -> Vec<Sent> {
        lock(&self.posted).sent.get(&pane).cloned().unwrap_or_default()
    }

    /// Ends the thread that reads.
    pub fn end(&self) {
        lock(&self.posted).over = true;
        self.wake.notify_all();
    }

    fn posted(&self, pane: u64) -> Option<Posted> {
        lock(&self.posted).panes.get(&pane).cloned()
    }

    /// What was read of `pane`, unless that is kept by now: reading takes its time.
    fn still<T>(&self, pane: u64, read: T) -> Option<T> {
        let kept = lock(&self.posted).panes.get(&pane).is_some_and(|posted| posted.kept);
        (!kept).then_some(read)
    }

    pub fn view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        let posted = self.posted(pane).ok_or(AgentGone::Closed)?;
        // What the thread is about to tell is told by it, but for what is not to be seen
        // any more: that is gone from now on.
        let view = self.with_talk(pane, &posted, |talk| if posted.is(talk.convo.as_ref()) { talk.view() } else { posted.nothing_yet() });
        self.wake.notify_all();
        Ok(self.still(pane, view).unwrap_or_else(|| Posted { kept: true, ..posted }.nothing_yet()))
    }

    /// What the agent in `pane` runs with, as far as its transcript says it.
    pub fn runs_with(&self, pane: u64) -> Option<Info> {
        let posted = self.posted(pane).filter(|posted| posted.transcript.is_some() && !posted.kept)?;
        let info = self.with_talk(pane, &posted, |talk| talk.convo.as_ref().filter(|_| posted.is(talk.convo.as_ref())).map(|convo| convo.info().clone()));
        self.wake.notify_all();
        info
    }

    /// The same for the subagent that the step `item` started.
    pub fn sub(&self, pane: u64, item: &str) -> Result<AgentView, AgentGone> {
        let posted = self.posted(pane).ok_or(AgentGone::Closed)?;
        let view = self.with_sub(pane, item, &posted, Talk::view).ok_or(AgentGone::Closed)?;
        self.wake.notify_all();
        self.still(pane, view).ok_or(AgentGone::Closed)
    }

    /// Does something with the conversation of `pane`, which is read when it was
    /// not. That holds up only who wants the same one.
    fn with_talk<T>(&self, pane: u64, posted: &Posted, does: impl FnOnce(&mut Talk) -> T) -> T {
        let read = |talk: &mut Talk| {
            talk.convo = posted.open();
            talk.told = posted.told();
            talk.info = posted.info(talk.convo.as_ref());
        };
        self.hold((pane, None), read, does)
    }

    /// The same for the subagent that the step `item` started. `None` when there is
    /// nothing of it.
    fn with_sub<T>(&self, pane: u64, item: &str, posted: &Posted, does: impl FnOnce(&mut Talk) -> T) -> Option<T> {
        // Its agent knows which it is, and stays open for as long as this is.
        let now = self.with_talk(pane, posted, |talk| talk.of_sub(item, posted));
        let (path, folder) = now.paths.as_ref()?;
        let read = |talk: &mut Talk| {
            talk.convo = Some(Convo::open_sub(now.agent, path, folder, &now.heard));
            talk.told = now.told.clone();
            talk.info = talk.sub_info();
        };
        Some(self.hold((pane, Some(item.into())), read, does))
    }

    fn hold<T>(&self, whose: Whose, read: impl FnOnce(&mut Talk), does: impl FnOnce(&mut Talk) -> T) -> T {
        loop {
            let new = || Arc::new(Mutex::new(Talk { read: false, convo: None, told: Default::default(), info: None, info_told: None, running: 0, asked: Instant::now() }));
            let talk = lock(&self.open).entry(whose.clone()).or_insert_with(new).clone();
            let mut held = lock(&talk);
            // The thread closed it while this waited.
            if !lock(&self.open).get(&whose).is_some_and(|open| Arc::ptr_eq(open, &talk)) {
                continue;
            }
            held.asked = Instant::now();
            if !std::mem::replace(&mut held.read, true) {
                read(&mut held);
                held.running = held.convo.as_ref().map_or(0, Convo::running);
            }
            return does(&mut held);
        }
    }

    fn with<T>(&self, pane: u64, sub: Option<&str>, does: impl FnOnce(&mut Convo) -> Result<T, String>) -> Result<T, String> {
        let posted = self.posted(pane).ok_or(GONE)?;
        // It may be another one by now, which the thread is about to tell.
        let read = match sub {
            None => self.with_talk(pane, &posted, |talk| does(talk.convo.as_mut().filter(|convo| posted.is(Some(convo))).ok_or(GONE)?)),
            Some(item) => self.with_sub(pane, item, &posted, |talk| does(talk.convo.as_mut().ok_or(NO_SUB)?)).ok_or(NO_SUB)?,
        };
        self.still(pane, read).ok_or(GONE)?
    }

    pub fn older(&self, pane: u64, sub: Option<&str>, before: &str, count: u32) -> Result<AgentPage, String> {
        let (items, more) = self.with(pane, sub, |convo| convo.older(before, count as usize))?;
        Ok(AgentPage { items, more })
    }

    pub fn detail(&self, pane: u64, sub: Option<&str>, item: &str) -> Result<StepDetail, String> {
        self.with(pane, sub, |convo| convo.detail(item)).map(told::detail)
    }

    /// It is made smaller once nobody waits for the conversation any more.
    pub fn picture(&self, pane: u64, sub: Option<&str>, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        let bytes = self.with(pane, sub, |convo| convo.picture(item, picture))?;
        self.still(pane, picture::scaled(&bytes, max)).ok_or(GONE)?
    }

    /// Tells `viewers` what is new until [`end`](Self::end), or until they are
    /// gone.
    pub fn run<V: Viewers>(&self, viewers: impl Fn() -> Option<V>) {
        loop {
            let mut board = lock(&self.posted);
            // Whoever asks for a view wakes this too, and may do so all the time.
            let next = Instant::now() + EVERY;
            while !board.over && !board.news {
                // Without one open there is nothing to look at.
                if lock(&self.open).is_empty() {
                    board = self.wake.wait(board).unwrap_or_else(PoisonError::into_inner);
                    // One was opened, perhaps.
                    break;
                }
                let (back, waited) = self.wake.wait_timeout(board, next.saturating_duration_since(Instant::now())).unwrap_or_else(PoisonError::into_inner);
                board = back;
                if waited.timed_out() || Instant::now() >= next {
                    break;
                }
            }
            if board.over {
                return;
            }
            board.news = false;
            drop(board);
            let Some(viewers) = viewers() else { return };
            self.look(&viewers);
        }
    }

    fn look(&self, viewers: &impl Viewers) {
        let mut talks: Vec<(Whose, Arc<Mutex<Talk>>)> = lock(&self.open).iter().map(|(whose, talk)| (whose.clone(), talk.clone())).collect();
        // An agent right before its subagents.
        talks.sort_by(|(one, _), (other, _)| one.cmp(other));
        let mut subs: HashMap<Whose, SubNow> = HashMap::new();
        for (whose, talk) in &talks {
            let (pane, sub) = (whose.0, whose.1.as_deref());
            let mut talk = lock(talk);
            let needed = sub.is_none() && talks.iter().any(|((other, sub), _)| *other == pane && sub.is_some());
            if talk.asked.elapsed() > OPENS && !needed && !viewers.is_open(pane, sub) {
                lock(&self.open).remove(whose);
                continue;
            }
            if !talk.read {
                continue;
            }
            let mut change = match sub {
                None => {
                    let posted = self.posted(pane);
                    let change = talk.news(posted.as_ref(), &self.sent_to(pane));
                    for ((_, item), _) in talks.iter().filter(|((other, _), _)| *other == pane) {
                        if let Some(item) = item {
                            let now = match &posted {
                                Some(posted) => talk.of_sub(item, posted),
                                None => talk.of_sub_left(item),
                            };
                            subs.insert((pane, Some(item.clone())), now);
                        }
                    }
                    change
                }
                Some(_) => subs.remove(whose).map(|now| talk.sub_news(now)).unwrap_or_default(),
            };
            // It was kept while this was read.
            if let Some(posted) = self.posted(pane).filter(|posted| posted.kept) {
                let more = match sub {
                    None => talk.news(Some(&posted), &[]),
                    Some(_) => talk.sub_news(SubNow { paths: None, told: (AgentStatus::Unavailable, None), agent: posted.agent, heard: posted.heard() }),
                };
                change = then(change, more);
            }
            // With the lock held: whoever opens it now is told this first.
            if change != AgentChange::default() {
                viewers.changed(pane, sub, change);
            }
        }
    }
}

/// `first` and then `more` of the same conversation, as one.
fn then(first: AgentChange, more: AgentChange) -> AgentChange {
    let mut upserts = if more.reset { Vec::new() } else { first.upserts };
    upserts.extend(more.upserts);
    AgentChange {
        status: more.status.or(first.status),
        ask: more.ask.or(first.ask),
        info: more.info.or(first.info),
        agents_running: more.agents_running.or(first.agents_running),
        upserts,
        reset: first.reset || more.reset,
    }
}

impl Talk {
    fn view(&mut self) -> AgentView {
        let items = self.convo.as_mut().map(Convo::view).unwrap_or_default();
        let (status, ask) = self.told.clone();
        AgentView { status, items, ask, info: self.info.clone(), agents_running: self.running }
    }

    fn news(&mut self, posted: Option<&Posted>, sent: &[Sent]) -> AgentChange {
        let mut change = AgentChange::default();
        // An agent that is gone leaves what was said, and what it ran with.
        let told = posted.map_or((AgentStatus::Stopped { reason: None }, None), Posted::told);
        if let Some(convo) = &mut self.convo {
            convo.hear(&posted.map_or(Heard { over: true, ..Heard::default() }, Posted::heard));
        }
        if let Some(posted) = posted.filter(|posted| !posted.is(self.convo.as_ref())) {
            self.convo = posted.open();
            change.reset = true;
            change.upserts = self.convo.as_mut().map(Convo::view).unwrap_or_default();
        } else {
            self.read_on(&mut change, sent);
        }
        let info = posted.map_or_else(|| self.info.clone(), |posted| posted.info(self.convo.as_ref()));
        self.tell(&mut change, told, info);
        change
    }

    fn read_on(&mut self, change: &mut AgentChange, sent: &[Sent]) {
        if let Some(news) = self.convo.as_mut().and_then(|convo| convo.look(sent).ok()) {
            (change.reset, change.upserts) = (news.reset, news.items);
        }
    }

    /// Adds what stands beside the items, where it is different.
    fn tell(&mut self, change: &mut AgentChange, told: (AgentStatus, Option<AgentAsk>), info: Option<AgentInfo>) {
        // What may not be seen any more is taken back at once.
        if info != self.info && (info.is_none() || self.info_told.is_none_or(|told| told.elapsed() >= INFO_EVERY)) {
            (self.info, self.info_told) = (info.clone(), Some(Instant::now()));
            change.info = Some(info);
        }
        if told.0 != self.told.0 {
            change.status = Some(told.0.clone());
        }
        if told.1 != self.told.1 {
            change.ask = Some(told.1.clone());
        }
        self.told = told;
        let running = self.convo.as_ref().map_or(0, Convo::running);
        if std::mem::replace(&mut self.running, running) != running {
            change.agents_running = Some(running);
        }
    }

    /// What this agent knows of its subagent that the step `item` started: nothing when
    /// the pane has another conversation by now, or is kept.
    fn of_sub(&mut self, item: &str, posted: &Posted) -> SubNow {
        if !posted.is(self.convo.as_ref()) {
            return SubNow { paths: None, told: (AgentStatus::Unavailable, None), agent: posted.agent, heard: posted.heard() };
        }
        let asks = |ask: &AgentAsk| {
            let by = match ask {
                AgentAsk::Permission(ask) => &ask.agent,
                AgentAsk::Choice(ask) => &ask.agent,
            };
            by.as_ref().is_some_and(|by| by.item.as_deref() == Some(item))
        };
        let ask = posted.told().1.filter(asks);
        self.sub_now(item, posted.agent, posted.heard(), ask)
    }

    /// The same once the agent is gone.
    fn of_sub_left(&mut self, item: &str) -> SubNow {
        let agent = self.convo.as_ref().map_or(Agent::Claude, Convo::agent);
        self.sub_now(item, agent, Heard { over: true, ..Heard::default() }, None)
    }

    fn sub_now(&mut self, item: &str, agent: Agent, heard: Heard, ask: Option<AgentAsk>) -> SubNow {
        let paths = self.convo.as_mut().and_then(|convo| convo.sub(item));
        let status = match self.convo.as_ref().filter(|_| paths.is_some()).map(|convo| convo.sub_state(item)) {
            None => AgentStatus::Unavailable,
            Some(SubState::Running) if ask.is_some() => AgentStatus::Waiting,
            Some(SubState::Running) => AgentStatus::Working { activity: None },
            Some(SubState::Done) => AgentStatus::Finished,
            Some(SubState::Failed) => AgentStatus::Stopped { reason: None },
        };
        SubNow { paths, told: (status, ask), agent, heard }
    }

    /// What a subagent runs with is only in its transcript.
    fn sub_info(&self) -> Option<AgentInfo> {
        told::info_with(AgentInfo::default(), self.convo.as_ref().map(Convo::info))
    }

    fn sub_news(&mut self, now: SubNow) -> AgentChange {
        let mut change = AgentChange::default();
        // The session goes on in another file.
        let moved = |convo: &Convo| now.paths.as_ref().is_some_and(|(path, _)| path != convo.path());
        self.convo.take_if(|convo| moved(convo));
        match (&now.paths, &mut self.convo) {
            (Some(_), Some(convo)) => {
                convo.hear(&now.heard);
                self.read_on(&mut change, &[]);
            }
            // The pane is kept on the Mac, or has another conversation.
            (None, Some(_)) => (self.convo, change.reset) = (None, true),
            // It is there again.
            (Some((path, folder)), None) => {
                let convo = self.convo.insert(Convo::open_sub(now.agent, path, folder, &now.heard));
                (change.reset, change.upserts) = (true, convo.view());
            }
            (None, None) => {}
        }
        let info = self.sub_info();
        self.tell(&mut change, now.told, info);
        change
    }
}

#[cfg(test)]
mod tests;
