//! What the server of the remote asks of the app, carried to the thread of the
//! windows. The server calls this on threads of its own; the app never waits
//! for one of them here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use nyx_remote::{Host, Notice, Workspace};

use super::front::Front;
use super::route::Way;
use crate::instance::{self, BUSY, QUITTING};
use crate::pilot::destination::Held;

/// For the thread of the windows.
pub enum Event {
    /// A phone is to be shown what there is.
    Workspace(SyncSender<Workspace>),
    /// A phone asks for something. With when that was: see `too_late`.
    NewTab { window: u64, asked: Instant, reply: Reply },
    Answer { pane: u64, text: String, asked: Instant, reply: Reply },
    Notice(Notice),
    /// Who has the terminals of the panes.
    Looked(Vec<(u64, Held, Front)>),
    /// How it is with the way through Tailscale.
    Way(Way),
    /// It is known what became of an answer on its way to an agent.
    Went,
    /// `nyx remote` was run.
    Command(instance::remote::Order, SyncSender<instance::Answer>, Instant),
}

pub type Reply = SyncSender<Result<(), String>>;

/// How long an answer may take to be read by the agent it is for. The other
/// requests have `instance::ANSWER_WAIT`.
pub const TYPING: Duration = Duration::from_secs(6);

/// Whether whoever asked at `asked`, and waits for `limit`, gave up by `now` or
/// is about to: what is done then would be done although it is said to have
/// failed.
pub fn too_late(asked: Instant, limit: Duration, now: Instant) -> bool {
    now.saturating_duration_since(asked) + Duration::from_millis(100) >= limit
}

/// The app, for the server.
pub struct Link {
    send: Box<dyn Fn(Event) -> bool + Send + Sync>,
    over: AtomicBool,
}

/// How often it is seen whether the app is still there to answer.
const LOOKS: Duration = Duration::from_millis(20);

impl Link {
    /// `send` gives an event to the thread of the windows, and says whether it
    /// is still there.
    pub fn new(send: impl Fn(Event) -> bool + Send + Sync + 'static) -> Self {
        Self { send: Box::new(send), over: AtomicBool::new(false) }
    }

    /// Nothing is answered any more: whoever waits hears so at once. Before the
    /// server is stopped, which waits for them.
    pub fn end(&self) {
        self.over.store(true, Ordering::Relaxed);
    }

    fn ask<T>(&self, limit: Duration, event: impl FnOnce(SyncSender<T>) -> Event) -> Result<T, String> {
        let (reply, answer) = mpsc::sync_channel(1);
        let until = Instant::now() + limit;
        if self.over.load(Ordering::Relaxed) || !(self.send)(event(reply)) {
            return Err(QUITTING.into());
        }
        loop {
            match answer.recv_timeout(LOOKS) {
                Ok(answer) => return Ok(answer),
                Err(RecvTimeoutError::Disconnected) => return Err(QUITTING.into()),
                Err(RecvTimeoutError::Timeout) if self.over.load(Ordering::Relaxed) => return Err(QUITTING.into()),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= until => return Err(BUSY.into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl Host for Link {
    fn workspace(&self) -> Result<Workspace, String> {
        self.ask(instance::ANSWER_WAIT, Event::Workspace)
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::NewTab { window, asked, reply })?
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        let (asked, text) = (Instant::now(), text.to_string());
        self.ask(TYPING, |reply| Event::Answer { pane, text, asked, reply })?
    }

    fn notice(&self, what: Notice) {
        (self.send)(Event::Notice(what));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn what_the_app_answers_is_what_the_server_gets() {
        let link = Link::new(|event| {
            match event {
                Event::Workspace(reply) => drop(reply.try_send(Workspace::default())),
                Event::NewTab { window, reply, .. } => drop(reply.try_send(Err(format!("no window {window}")))),
                Event::Answer { pane, text, reply, .. } => drop(reply.try_send(if (pane, &*text) == (3, "yes") { Ok(()) } else { Err("no".into()) })),
                _ => {}
            }
            true
        });
        assert_eq!(link.workspace(), Ok(Workspace::default()));
        assert_eq!(link.new_tab(9), Err("no window 9".into()));
        assert_eq!(link.answer(3, "yes"), Ok(()));
    }

    #[test]
    fn an_app_that_is_gone_or_quits_is_said_to() {
        assert_eq!(Link::new(|_| false).workspace(), Err(QUITTING.into()));
        assert_eq!(Link::new(|_| true).new_tab(1), Err(QUITTING.into()), "the question was dropped");
        // It holds the question and never answers, and then it quits.
        let held = Arc::new(std::sync::Mutex::new(Vec::new()));
        let keep = held.clone();
        let link = Arc::new(Link::new(move |event| {
            keep.lock().unwrap().push(event);
            true
        }));
        let (waits, began) = (link.clone(), Instant::now());
        let waiting = std::thread::spawn(move || waits.answer(1, "x"));
        while held.lock().unwrap().is_empty() {
            std::thread::yield_now();
        }
        link.end();
        assert_eq!(waiting.join().unwrap(), Err(QUITTING.into()));
        assert!(began.elapsed() < TYPING, "without waiting for the time that is left");
        assert_eq!(link.workspace(), Err(QUITTING.into()));
    }

    #[test]
    fn what_was_asked_too_long_ago_is_not_done() {
        let asked = Instant::now();
        let late = |ms| too_late(asked, instance::ANSWER_WAIT, asked + Duration::from_millis(ms));
        assert_eq!((late(0), late(1800), late(1900), late(5000)), (false, false, true, true));
    }
}
