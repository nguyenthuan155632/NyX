//! What the server of the remote asks of the app, carried to the thread of the
//! windows. The server calls this on threads of its own; the app never waits
//! for one of them here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::time::{Duration, Instant};

use nyx_remote::{AgentAnswer, AgentGone, AgentPage, AgentView, CloseAnswer, Host, Notice, Picture, StepDetail, TermGone, TermHistory, TermInput, TermScreen, Workspace, feature};

use super::front::Look;
use super::route::Way;
use crate::agents::talks::Talks;
use super::screen::Screens;
use crate::instance::{self, BUSY, QUITTING};

/// For the thread of the windows.
pub enum Event {
    /// A phone is to be shown what there is.
    Workspace(SyncSender<Workspace>),
    /// A phone asks for something. With when that was: see `too_late`.
    NewTab { window: u64, asked: Instant, reply: Reply },
    Answer { pane: u64, text: String, asked: Instant, reply: Reply },
    AgentAnswer { pane: u64, ask: String, answer: AgentAnswer, asked: Instant, reply: Reply },
    AgentReply { pane: u64, text: String, asked: Instant, reply: Reply },
    Input { pane: u64, input: TermInput, asked: Instant, reply: Reply },
    Split { pane: u64, right: bool, asked: Instant, reply: Reply },
    Close { pane: u64, force: bool, asked: Instant, reply: SyncSender<Result<CloseAnswer, String>> },
    Notice(Notice),
    /// Who has the terminals of the panes.
    Looked(Vec<Look>),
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
    /// What the panes show, which needs no answer of the app.
    pub screens: Screens,
    /// What the agents and the person say to each other.
    pub talks: Talks,
}

/// How often it is seen whether the app is still there to answer.
const LOOKS: Duration = Duration::from_millis(20);

impl Link {
    /// `send` gives an event to the thread of the windows, and says whether it
    /// is still there.
    pub fn new(send: impl Fn(Event) -> bool + Send + Sync + 'static) -> Self {
        Self { send: Box::new(send), over: AtomicBool::new(false), screens: Screens::default(), talks: Talks::default() }
    }

    /// Nothing is answered any more: whoever waits hears so at once. Before the
    /// server is stopped, which waits for them.
    pub fn end(&self) {
        self.over.store(true, Ordering::Relaxed);
        self.talks.end();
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

    fn features(&self) -> &'static [&'static str] {
        &[feature::TERM, feature::AGENT]
    }

    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        self.screens.screen(pane)
    }

    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        self.screens.history(pane, before, count)
    }

    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::Input { pane, input, asked, reply })?
    }

    /// The pane has one size, and a window on the Mac that it fills.
    fn term_resize(&self, _pane: u64, _cols: u32, _rows: u32) -> Result<(), String> {
        Err("The pane keeps the size it has on the Mac".into())
    }

    fn pane_split(&self, pane: u64, right: bool) -> Result<(), String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::Split { pane, right, asked, reply })?
    }

    fn pane_close(&self, pane: u64, force: bool) -> Result<CloseAnswer, String> {
        let asked = Instant::now();
        self.ask(instance::ANSWER_WAIT, |reply| Event::Close { pane, force, asked, reply })?
    }

    fn agent_view(&self, pane: u64) -> Result<AgentView, AgentGone> {
        self.talks.view(pane)
    }

    fn agent_older(&self, pane: u64, before: &str, count: u32) -> Result<AgentPage, String> {
        self.talks.older(pane, before, count)
    }

    fn agent_detail(&self, pane: u64, item: &str) -> Result<StepDetail, String> {
        self.talks.detail(pane, item)
    }

    fn agent_picture(&self, pane: u64, item: &str, picture: &str, max: u32) -> Result<Picture, String> {
        self.talks.picture(pane, item, picture, max)
    }

    fn agent_reply(&self, pane: u64, text: &str) -> Result<(), String> {
        let (asked, text) = (Instant::now(), text.to_string());
        self.ask(TYPING, |reply| Event::AgentReply { pane, text, asked, reply })?
    }

    fn agent_answer(&self, pane: u64, ask: &str, answer: AgentAnswer) -> Result<(), String> {
        let (asked, ask) = (Instant::now(), ask.to_string());
        self.ask(TYPING, |reply| Event::AgentAnswer { pane, ask, answer, asked, reply })?
    }

    /// How it was started is not known here.
    fn agent_restart(&self, _pane: u64) -> Result<(), String> {
        Err("NyX cannot start an agent again: start it in the terminal".into())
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
                Event::Input { pane, input, reply, .. } => drop(reply.try_send(if (pane, input) == (3, TermInput::Type("ls".into())) { Ok(()) } else { Err("no".into()) })),
                Event::Split { pane, right, reply, .. } => drop(reply.try_send(if (pane, right) == (3, true) { Ok(()) } else { Err("no".into()) })),
                Event::Close { force, reply, .. } => drop(reply.try_send(Ok(if force { CloseAnswer::Closed } else { CloseAnswer::Running { command: None } }))),
                _ => {}
            }
            true
        });
        assert_eq!(link.term_input(3, TermInput::Type("ls".into())), Ok(()));
        assert_eq!((link.pane_split(3, true), link.pane_split(3, false)), (Ok(()), Err("no".into())));
        assert_eq!((link.pane_close(3, true), link.pane_close(3, false)), (Ok(CloseAnswer::Closed), Ok(CloseAnswer::Running { command: None })));
        assert_eq!(link.term_screen(3), Err(TermGone::Closed), "no pane was named");
        assert!(link.term_history(3, 9, 9).is_err() && link.term_resize(3, 80, 24).is_err());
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
