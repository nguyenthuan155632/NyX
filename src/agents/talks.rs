//! The conversations phones have open. The thread of the windows says what each
//! pane has ([`Talks::post`]) and never waits for a file. One thread reads the
//! open transcripts and tells what is new; a phone that opens one, or asks for
//! more of it, has it read on the thread of that request.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nyx_agents::Agent;
use nyx_remote::{AgentAsk, AgentChange, AgentGone, AgentInfo, AgentPage, AgentStatus, AgentView, Picture, StepDetail};

use super::convo::Convo;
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

/// What a pane has, as it was last said.
#[derive(Clone, Debug, PartialEq)]
pub struct Posted {
    pub agent: Agent,
    pub transcript: Option<PathBuf>,
    pub status: AgentStatus,
    pub ask: Option<AgentAsk>,
    /// What it runs with, but for what only its transcript says.
    pub info: AgentInfo,
    /// The pane is kept on the Mac.
    pub kept: bool,
}

impl Posted {
    fn told(&self) -> (AgentStatus, Option<AgentAsk>) {
        if self.kept || self.transcript.is_none() {
            return (AgentStatus::Unavailable, self.ask.clone().filter(|_| !self.kept));
        }
        (self.status.clone(), self.ask.clone())
    }

    fn info(&self, convo: Option<&Convo>) -> Option<AgentInfo> {
        if self.kept { None } else { told::info_with(self.info.clone(), convo.map(Convo::info)) }
    }

    fn open(&self) -> Option<Convo> {
        let path = self.transcript.as_ref().filter(|_| !self.kept)?;
        Some(Convo::open(self.agent, path))
    }

    /// Whether `convo` is what a phone sees of it.
    fn is(&self, convo: Option<&Convo>) -> bool {
        let path = self.transcript.as_deref().filter(|_| !self.kept);
        path == convo.map(Convo::path) && convo.is_none_or(|convo| convo.agent() == self.agent)
    }
}

/// Who is told what is new.
pub trait Viewers {
    fn is_open(&self, pane: u64) -> bool;
    fn changed(&self, pane: u64, change: AgentChange);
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
    asked: Instant,
}

#[derive(Default)]
pub struct Talks {
    posted: Mutex<Board>,
    wake: Condvar,
    /// Whoever holds one of these may be reading its file.
    open: Mutex<HashMap<u64, Arc<Mutex<Talk>>>>,
}

#[derive(Default)]
struct Board {
    panes: HashMap<u64, Posted>,
    /// Something was posted since the thread looked.
    news: bool,
    over: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Talks {
    /// What `pane` has now: `None` when there is no agent in it. Has it read at
    /// once, as an agent that did something has most often written it down.
    pub fn post(&self, pane: u64, posted: Option<Posted>) {
        let mut board = lock(&self.posted);
        match posted {
            Some(posted) => drop(board.panes.insert(pane, posted)),
            None => drop(board.panes.remove(&pane)),
        }
        board.news = true;
        drop(board);
        self.wake.notify_all();
    }

    /// Ends the thread that reads.
    pub fn end(&self) {
        lock(&self.posted).over = true;
        self.wake.notify_all();
    }

    fn posted(&self, pane: u64) -> Option<Posted> {
        lock(&self.posted).panes.get(&pane).cloned()
    }

    pub fn view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        let posted = self.posted(pane).ok_or(AgentGone::Closed)?;
        // What the thread is about to tell is told by it.
        let view = self.with_talk(pane, &posted, |talk| {
            let items = talk.convo.as_ref().map(Convo::view).unwrap_or_default();
            let (status, ask) = talk.told.clone();
            AgentView { status, items, ask, info: talk.info.clone() }
        });
        self.wake.notify_all();
        Ok(view)
    }

    /// Does something with the conversation of `pane`, which is read when it was
    /// not. That holds up only who wants the same one.
    fn with_talk<T>(&self, pane: u64, posted: &Posted, does: impl FnOnce(&mut Talk) -> T) -> T {
        loop {
            let new = || Arc::new(Mutex::new(Talk { read: false, convo: None, told: posted.told(), info: None, info_told: None, asked: Instant::now() }));
            let talk = lock(&self.open).entry(pane).or_insert_with(new).clone();
            let mut held = lock(&talk);
            // The thread closed it while this waited.
            if !lock(&self.open).get(&pane).is_some_and(|open| Arc::ptr_eq(open, &talk)) {
                continue;
            }
            held.asked = Instant::now();
            if !std::mem::replace(&mut held.read, true) {
                held.convo = posted.open();
                held.info = posted.info(held.convo.as_ref());
            }
            return does(&mut held);
        }
    }

    fn with<T>(&self, pane: u64, does: impl FnOnce(&mut Convo) -> Result<T, String>) -> Result<T, String> {
        let gone = "this pane has no conversation to read";
        let posted = self.posted(pane).ok_or(gone)?;
        self.with_talk(pane, &posted, |talk| {
            // It may be another one by now, which the thread is about to tell.
            let convo = talk.convo.as_mut().filter(|convo| posted.is(Some(convo))).ok_or(gone)?;
            does(convo)
        })
    }

    pub fn older(&self, pane: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        let (items, more) = self.with(pane, |convo| convo.older(before, count as usize))?;
        Ok(AgentPage { items, more })
    }

    pub fn detail(&self, pane: u64, item: &str) -> Result<StepDetail, String> {
        self.with(pane, |convo| convo.detail(item)).map(told::detail)
    }

    /// It is made smaller once nobody waits for the conversation any more.
    pub fn picture(&self, pane: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        let bytes = self.with(pane, |convo| convo.picture(item, picture))?;
        picture::scaled(&bytes, max)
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
        let talks: Vec<(u64, Arc<Mutex<Talk>>)> = lock(&self.open).iter().map(|(pane, talk)| (*pane, talk.clone())).collect();
        for (pane, talk) in talks {
            let mut talk = lock(&talk);
            if talk.asked.elapsed() > OPENS && !viewers.is_open(pane) {
                lock(&self.open).remove(&pane);
                continue;
            }
            if !talk.read {
                continue;
            }
            let change = talk.news(self.posted(pane));
            // With the lock held: whoever opens it now is told this first.
            if change != AgentChange::default() {
                viewers.changed(pane, change);
            }
        }
    }
}

impl Talk {
    fn news(&mut self, posted: Option<Posted>) -> AgentChange {
        let mut change = AgentChange::default();
        // An agent that is gone leaves what was said, and what it ran with.
        let runs = posted.clone();
        let told = posted.as_ref().map_or((AgentStatus::Stopped { reason: None }, None), Posted::told);
        if let Some(posted) = posted.filter(|posted| !posted.is(self.convo.as_ref())) {
            self.convo = posted.open();
            change.reset = true;
            change.upserts = self.convo.as_ref().map(Convo::view).unwrap_or_default();
        } else if let Some(news) = self.convo.as_mut().and_then(|convo| convo.look().ok()) {
            (change.reset, change.upserts) = (news.reset, news.items);
        }
        if let Some(info) = runs.map(|posted| posted.info(self.convo.as_ref())).filter(|info| *info != self.info)
            // What may not be seen any more is taken back at once.
            && (info.is_none() || self.info_told.is_none_or(|told| told.elapsed() >= INFO_EVERY))
        {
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
        change
    }
}

#[cfg(test)]
mod tests;
