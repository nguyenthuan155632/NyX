//! Browser Swarm: an agent in one terminal hands its browser testing out to
//! several helpers, each with a page of its own. A run is what the agent
//! started, with its tasks; a session is one attempt at a task, and has one
//! page. Plain state, so it can be tested without a window: the pages are the
//! app's (see `app::swarm`).
//!
//! Helpers of one agent share its terminal, so the terminal does not tell them
//! apart. A handle does (see `handle`), and nothing here takes a name or a
//! terminal's number in its place.

mod command;
mod engines;
mod handle;
mod replies;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

use crate::browsing::Engine;

pub use command::{Command, Order, parse, wants_json};
pub use engines::Able;
pub use handle::Token;
use handle::{RunHandle, SessionHandle, run_name, session_name};
pub use replies::{Look, Reply};

/// How many tasks of a run go on at once unless it says so.
pub const JOBS: usize = 2;
/// Most runs a terminal has open.
pub const MOST_RUNS: usize = 8;
/// Most sessions a run has open: each can have a page, which is a process of
/// its own.
pub const MOST_OPEN: usize = 16;
/// Most sessions a run makes in all.
pub const MOST_MADE: usize = 256;
/// Closed runs that are still known, so that a handle of one is told what
/// became of it. The oldest are forgotten first.
const REMEMBERED: usize = 32;

/// A run, by its number, which no other run of this NyX gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RunId(u64);

/// A session. A task that is tried again has another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(u64);

/// What a page has to know of the session it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub run: RunId,
    pub session: SessionId,
    pub task: String,
    /// Counted from 1.
    pub attempt: usize,
}

/// Who else has the cookies, logins and site data of a session. Never the
/// person, nor another run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    /// Nobody.
    #[default]
    Isolated,
    /// The sessions of its run that asked for it too, and are in its engine.
    SharedAuth,
}

/// What a session is made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub engine: Engine,
    pub storage: Storage,
}

/// All runs since NyX started.
#[derive(Debug, Default)]
pub struct Swarm {
    last_run: u64,
    last_session: u64,
    runs: BTreeMap<RunId, Run>,
}

#[derive(Debug)]
struct Run {
    /// The terminal pane whose program started it: only from there can it be
    /// used.
    parent: u64,
    name: String,
    /// How many of its tasks may go on at once. Only kept, so far.
    jobs: usize,
    token: Token,
    open: bool,
    tasks: Vec<Task>,
}

#[derive(Debug)]
struct Task {
    name: String,
    /// The last one is the one that counts.
    attempts: Vec<Session>,
}

#[derive(Debug)]
struct Session {
    id: SessionId,
    token: Token,
    setup: Setup,
    state: State,
    /// The web pane of its page, from its first `open`.
    page: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    Open,
    /// What it is to be made with cannot be had, as this says. It never gets a
    /// page: nothing else is put in the place of what was asked for.
    Blocked(String),
    Closed,
}

/// Why a handle is not taken, in words for who sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    NoRunHandle,
    NoSessionHandle,
    UnknownRun,
    UnknownSession,
    /// What it names is of another terminal.
    WrongTerminal(String),
    RunClosed(RunId),
    /// The task has a newer session.
    Stale(String),
    SessionClosed(String),
    /// And why.
    Blocked(String, String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Refused::NoRunHandle => f.write_str("not a handle of a run: it starts with run_ and comes from nyx web swarm start"),
            Refused::NoSessionHandle => f.write_str("not a handle of a session: it starts with s_ and comes from nyx web session create"),
            Refused::UnknownRun => f.write_str("unknown run: none has this handle"),
            Refused::UnknownSession => f.write_str("unknown session: none has this handle"),
            Refused::WrongTerminal(what) => write!(f, "wrong terminal: {what} was made in another one, and is used only there"),
            Refused::RunClosed(run) => write!(f, "run closed: {run} and its sessions take no more commands"),
            Refused::Stale(session) => write!(f, "stale attempt: {session} was made again, and only the newer session takes commands"),
            Refused::SessionClosed(session) => write!(f, "session closed: {session} takes no more commands"),
            Refused::Blocked(session, why) => write!(f, "session blocked: {session} has no page, as {why}"),
        }
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&run_name(self.0))
    }
}

/// `s_login`: how it is called where its handle is not to be seen.
impl fmt::Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&session_name(&self.task))
    }
}

impl Swarm {
    /// A run for the program in terminal pane `parent`, and its handle.
    pub fn start(&mut self, parent: u64, name: &str, jobs: usize) -> Result<(RunId, String), String> {
        if self.runs.values().filter(|r| r.open && r.parent == parent).count() >= MOST_RUNS {
            return Err(format!("this terminal has {MOST_RUNS} runs open, and no more go: close one with nyx web swarm close"));
        }
        let token = Token::fresh()?;
        self.last_run += 1;
        let id = RunId(self.last_run);
        let told = RunHandle { number: id.0, token: token.clone() }.told();
        self.runs.insert(id, Run { parent, name: name.into(), jobs, token, open: true, tasks: Vec::new() });
        self.forget_old();
        Ok((id, told))
    }

    /// A session for the task `name` of `run`, and its handle. A task whose
    /// session is closed or blocked is tried again: the handle before is no good
    /// then. `can`: whether there can be a page with this `setup`; the session is
    /// blocked when not.
    pub fn create(&mut self, run: RunId, name: &str, setup: Setup, can: Result<(), String>) -> Result<(Member, String), String> {
        let Some(r) = self.runs.get_mut(&run).filter(|r| r.open) else {
            return Err(Refused::RunClosed(run).to_string());
        };
        let made = r.tasks.iter().map(|t| t.attempts.len()).sum::<usize>();
        let open = r.tasks.iter().filter(|t| t.open()).count();
        if r.tasks.iter().any(|t| t.name == name && t.open()) {
            return Err(format!("{run} has a session {} already: take another name, or close that one first", session_name(name)));
        }
        if open >= MOST_OPEN {
            return Err(format!("{run} has {MOST_OPEN} sessions open, and no more go: close one with nyx web session close"));
        }
        if made >= MOST_MADE {
            return Err(format!("{run} has made {MOST_MADE} sessions, and no more go: start another run"));
        }
        let token = Token::fresh()?;
        self.last_session += 1;
        let session = Session { id: SessionId(self.last_session), token: token.clone(), setup, state: can.map_or_else(State::Blocked, |()| State::Open), page: None };
        let id = session.id;
        let at = r.tasks.iter().position(|t| t.name == name).unwrap_or_else(|| {
            r.tasks.push(Task { name: name.into(), attempts: Vec::new() });
            r.tasks.len() - 1
        });
        r.tasks[at].attempts.push(session);
        let member = Member { run, session: id, task: name.into(), attempt: r.tasks[at].attempts.len() };
        Ok((member, SessionHandle { name: name.into(), token }.told()))
    }

    // Handles

    /// The run that `handle` names, for a request from terminal pane
    /// `terminal`; also a closed one.
    pub fn run(&self, handle: &str, terminal: u64) -> Result<RunId, Refused> {
        let handle = RunHandle::parse(handle).ok_or(Refused::NoRunHandle)?;
        let id = RunId(handle.number);
        let run = self.runs.get(&id).filter(|r| r.token.is(&handle.token)).ok_or(Refused::UnknownRun)?;
        if run.parent == terminal { Ok(id) } else { Err(Refused::WrongTerminal(id.to_string())) }
    }

    /// The same of one that is still open.
    pub fn open_run(&self, handle: &str, terminal: u64) -> Result<RunId, Refused> {
        let id = self.run(handle, terminal)?;
        if self.runs.get(&id).is_some_and(|r| r.open) { Ok(id) } else { Err(Refused::RunClosed(id)) }
    }

    /// The session that `handle` names, for a request from terminal pane
    /// `terminal`; also a closed one, which can still be told what became of a
    /// command. For a command, see `live`.
    pub fn session(&self, handle: &str, terminal: u64) -> Result<SessionId, Refused> {
        let handle = SessionHandle::parse(handle).ok_or(Refused::NoSessionHandle)?;
        let mut found = None;
        // Two runs can have a task of one name. All are looked at, whichever
        // it is.
        for run in self.runs.values() {
            for task in run.tasks.iter().filter(|t| t.name == handle.name) {
                for session in task.attempts.iter().filter(|s| s.token.is(&handle.token)) {
                    found = Some((run.parent, session.id));
                }
            }
        }
        match found {
            None => Err(Refused::UnknownSession),
            Some((parent, _)) if parent != terminal => Err(Refused::WrongTerminal(session_name(&handle.name))),
            Some((_, id)) => Ok(id),
        }
    }

    /// Whether `session` takes a command for its page now.
    pub fn live(&self, session: SessionId) -> Result<Member, Refused> {
        let member = self.current(session)?;
        match self.found(session).map(|s| &s.state) {
            Some(State::Blocked(why)) => Err(Refused::Blocked(member.to_string(), why.clone())),
            _ => Ok(member),
        }
    }

    /// Whether `session` is the one that counts for its task, and not closed:
    /// it takes commands or is blocked.
    pub fn current(&self, session: SessionId) -> Result<Member, Refused> {
        let (id, run, task, at) = self.find(session).ok_or(Refused::UnknownSession)?;
        let bare = || session_name(&task.name);
        if !run.open {
            Err(Refused::RunClosed(id))
        } else if at + 1 < task.attempts.len() {
            Err(Refused::Stale(bare()))
        } else if task.attempts[at].state == State::Closed {
            Err(Refused::SessionClosed(bare()))
        } else {
            Ok(Member { run: id, session, task: task.name.clone(), attempt: at + 1 })
        }
    }

    /// The session that counts for task `name` of `run` (see `current`).
    pub fn task(&self, run: RunId, name: &str) -> Result<Member, String> {
        let tasks = self.runs.get(&run).map(|r| &r.tasks);
        let session = tasks.and_then(|tasks| tasks.iter().find(|t| t.name == name)?.attempts.last());
        match session {
            None => Err(format!("no such task: {run} has none called {name}")),
            Some(session) => self.current(session.id).map_err(|refused| refused.to_string()),
        }
    }

    fn find(&self, session: SessionId) -> Option<(RunId, &Run, &Task, usize)> {
        self.runs.iter().find_map(|(&id, run)| {
            run.tasks.iter().find_map(|task| Some((id, run, task, task.attempts.iter().position(|s| s.id == session)?)))
        })
    }

    fn found(&self, session: SessionId) -> Option<&Session> {
        self.find(session).map(|(_, _, task, at)| &task.attempts[at])
    }

    fn session_mut(&mut self, session: SessionId) -> Option<&mut Session> {
        self.sessions_mut().find(|s| s.id == session)
    }

    fn sessions_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        self.runs.values_mut().flat_map(|r| &mut r.tasks).flat_map(|t| &mut t.attempts)
    }

    // Pages

    pub fn setup(&self, session: SessionId) -> Option<Setup> {
        self.found(session).map(|s| s.setup)
    }

    /// The name `run` was given.
    pub fn name(&self, run: RunId) -> Option<&str> {
        self.runs.get(&run).map(|r| r.name.as_str())
    }

    /// The web pane of `session`, once it has one.
    pub fn page(&self, session: SessionId) -> Option<u64> {
        self.found(session).and_then(|s| s.page)
    }

    /// `session` has its page in web pane `pane`.
    pub fn page_opened(&mut self, session: SessionId, pane: u64) {
        if let Some(session) = self.session_mut(session) {
            session.page = Some(pane);
        }
    }

    // Closing

    /// `session` takes no more commands: its page, which is to close.
    #[must_use]
    pub fn close_session(&mut self, session: SessionId) -> Option<u64> {
        let session = self.session_mut(session)?;
        session.state = State::Closed;
        session.page
    }

    /// `run` and all its sessions take no more commands: their pages, which are
    /// to close.
    #[must_use]
    pub fn close_run(&mut self, run: RunId) -> Vec<u64> {
        let Some(run) = self.runs.get_mut(&run) else {
            return Vec::new();
        };
        run.open = false;
        let sessions = run.tasks.iter_mut().flat_map(|t| &mut t.attempts);
        sessions.filter_map(|s| {
            s.state = State::Closed;
            s.page
        }).collect()
    }

    /// The panes `gone` closed, whoever closed them: a session does not outlive
    /// its page.
    pub fn pages_gone(&mut self, gone: &[u64]) {
        for session in self.sessions_mut().filter(|s| s.page.is_some_and(|page| gone.contains(&page))) {
            (session.state, session.page) = (State::Closed, None);
        }
    }

    /// The programs in the terminal panes `gone` ended, and so do their runs:
    /// the pages of those, which are to close.
    #[must_use]
    pub fn terminals_ended(&mut self, gone: &[u64]) -> Vec<u64> {
        let runs: Vec<RunId> = self.runs.iter().filter(|(_, r)| r.open && gone.contains(&r.parent)).map(|(&id, _)| id).collect();
        runs.into_iter().flat_map(|run| self.close_run(run)).collect()
    }

    /// Whether `run` is one that still goes on.
    pub fn is_open(&self, run: RunId) -> bool {
        self.runs.get(&run).is_some_and(|r| r.open)
    }

    /// How many sessions of `run` are open.
    pub fn open_sessions(&self, run: RunId) -> usize {
        self.runs.get(&run).map_or(0, |r| r.tasks.iter().filter(|t| t.open()).count())
    }

    fn forget_old(&mut self) {
        let closed: Vec<RunId> = self.runs.iter().filter(|(_, r)| !r.open).map(|(&id, _)| id).collect();
        for id in &closed[..closed.len().saturating_sub(REMEMBERED)] {
            self.runs.remove(id);
        }
    }
}

impl Task {
    fn open(&self) -> bool {
        self.attempts.last().is_some_and(|s| s.state == State::Open)
    }
}
