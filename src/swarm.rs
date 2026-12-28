//! Browser Swarm: an agent in one terminal hands its browser testing out to
//! several helpers, each with a page of its own. A run is what the agent
//! started, with its tasks; a session is one attempt at a task, and has one
//! page. Plain state, so it can be tested without a window: the pages are the
//! app's (see `app::swarm`).
//!
//! What a task is to do is its `scenario`, whether it may go on is up to
//! `admission`, `ending` is how it stops, what it found is in its `record`, and
//! `results` tells that. `overview` is what the person is shown of all this.
//!
//! Helpers of one agent share its terminal, so the terminal does not tell them
//! apart. A handle does (see `handle`), and nothing here takes a name or a
//! terminal's number in its place.

mod admission;
mod clock;
mod command;
mod ending;
mod engines;
mod handle;
mod overview;
mod record;
mod replies;
pub mod report;
mod results;
mod scenario;
pub mod sending;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::time::Instant;

use crate::browsing::Engine;

pub use admission::{Gate, Pauser};
use clock::Clock;
pub use command::{Command, Order, parse, wants_json};
pub use engines::Able;
pub use handle::Token;
use handle::{RunHandle, SessionHandle, run_name, session_name};
pub use overview::{Counts, Pulse, RunView, Stands, WorkerView};
pub use record::{Drove, Outcome, Size};
use record::{Kept, Record};
pub use replies::{Holds, Look, Reply};
pub use report::Report;
pub use scenario::{Plan, Scenario};

/// Most runs a terminal has open.
pub const MOST_RUNS: usize = 8;
/// Most sessions a run makes in all.
pub const MOST_MADE: usize = 256;
/// Most tasks that go on at once in all runs together, whatever each allows: the
/// pages of this NyX have one Mac.
pub const MOST_AT_ONCE: usize = 8;
/// Most pages of a run that stay to be looked at once their task has failed.
pub const MOST_LEFT: usize = 4;
/// Closed runs that are still known, for their results, and so that a handle of
/// one is told what became of it. Those that closed first are forgotten first.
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
    /// The terminal pane whose program started the run.
    pub parent: u64,
    pub session: SessionId,
    pub task: String,
    /// Counted from 1.
    pub attempt: usize,
}

/// Where the cookies, logins and site data of a session are. What it asked to
/// have apart, neither the person nor another run ever has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    /// Where any other page has them that an agent opens in its engine.
    #[default]
    Profile,
    /// With nobody else.
    Isolated,
    /// With the sessions of its run that asked for it too, and are in its engine.
    SharedAuth,
}

/// What a session is made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    pub engine: Engine,
    pub storage: Storage,
    /// How large its page is, in px of the page; else as large as its tab.
    pub viewport: Option<Size>,
}

/// All runs since NyX started.
#[derive(Debug, Default)]
pub struct Swarm {
    last_run: u64,
    last_session: u64,
    runs: BTreeMap<RunId, Run>,
    /// Those that are closed, in the order they closed in.
    closed: VecDeque<RunId>,
    /// Counts what may have changed something (see `changes`).
    changes: u64,
    clock: Clock,
}

#[derive(Debug)]
struct Run {
    /// The terminal pane whose program started it: only from there can it be
    /// used.
    parent: u64,
    name: String,
    plan: Plan,
    token: Token,
    began: Instant,
    /// The same on the clock of the day, in ms since 1970, and what it is known
    /// by once NyX has quit.
    began_at: u64,
    known: String,
    open: bool,
    /// Its time is over: it takes no more tasks.
    late: bool,
    /// No task goes on that has no slot yet, and who said so.
    paused: Option<Pauser>,
    tasks: Vec<Task>,
    /// Sessions that were made, and those that asked for a page: each has its
    /// number.
    made: usize,
    arrivals: u64,
    kept: Kept,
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
    /// Which of those that its run made. Each is for another helper.
    number: usize,
    setup: Setup,
    scenario: Scenario,
    state: State,
    /// When its helper first asked for its page.
    asked: Option<Instant>,
    /// When it got its slot and when it ended, in ms since 1970. Its `State` has
    /// the same without the time that the Mac slept.
    started_at: Option<u64>,
    ended_at: Option<u64>,
    /// The web pane of its page, from its first `open`.
    page: Option<u64>,
    record: Record,
}

#[derive(Debug, PartialEq, Eq)]
enum State {
    /// It has no slot yet. `arrived`: its place in line, from when its helper
    /// first asked for its page. `here`: a command waits for that now.
    Waiting { arrived: Option<u64>, here: bool },
    /// It has a slot, since then.
    Running(Instant),
    /// It takes no more commands.
    Over(End),
}

#[derive(Debug, PartialEq, Eq)]
struct End {
    outcome: Outcome,
    why: Option<String>,
    /// When it got its slot, if it did, and when it ended.
    from: Option<Instant>,
    at: Instant,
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
    /// It ended as this, and why.
    Ended(String, Outcome, Option<String>),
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
            Refused::Ended(session, Outcome::Blocked, why) => write!(f, "session blocked: {session} takes no commands, as {}", why.as_deref().unwrap_or("it said so")),
            Refused::Ended(session, outcome, why) => {
                write!(f, "session closed: {session} has ended as {}", outcome.word())?;
                if let Some(why) = why { write!(f, " ({why})") } else { Ok(()) }
            }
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
    pub fn start(&mut self, parent: u64, name: &str, plan: Plan, now: Instant) -> Result<(RunId, String), String> {
        if self.runs.values().filter(|r| r.open && r.parent == parent).count() >= MOST_RUNS {
            return Err(format!("this terminal has {MOST_RUNS} runs open, and no more go: close one with nyx web swarm close"));
        }
        let token = Token::fresh()?;
        self.last_run += 1;
        let id = RunId(self.last_run);
        let told = RunHandle { number: id.0, token: token.clone() }.told();
        let known = handle::known_as(id.0)?;
        let began_at = self.clock.now();
        let run = Run { parent, name: name.into(), plan, token, began: now, began_at, known, open: true, late: false, paused: None, tasks: Vec::new(), made: 0, arrivals: 0, kept: Kept::default() };
        self.runs.insert(id, run);
        self.changes += 1;
        self.forget_old();
        Ok((id, told))
    }

    /// A session for the task `name` of `run`, and its handle. A task whose
    /// session has ended is tried again: the handle before is no good then, and
    /// what it found stays. `can`: whether there can be a page with this `setup`;
    /// the session is blocked when not.
    pub fn create(&mut self, run: RunId, name: &str, (setup, scenario): (Setup, Scenario), can: Result<(), String>, now: Instant) -> Result<(Member, String), String> {
        let Some(r) = self.runs.get_mut(&run).filter(|r| r.open) else {
            return Err(Refused::RunClosed(run).to_string());
        };
        if r.late {
            return Err(format!("the time of {run} is over: start another run"));
        }
        if r.tasks.iter().any(|t| t.name == name && t.open()) {
            return Err(format!("{run} has a session {} already: take another name, or close that one first", session_name(name)));
        }
        let waiting = r.last().filter(|(_, s)| matches!(s.state, State::Waiting { .. })).count();
        if waiting >= r.plan.queue {
            return Err(format!("{waiting} tasks of {run} wait already, and no more go: --queue of nyx web swarm start says how many may"));
        }
        if r.made >= MOST_MADE {
            return Err(format!("{run} has made {MOST_MADE} sessions, and no more go: start another run"));
        }
        let others = |other: &str| r.last().find(|(t, _)| t.name == other).map_or(&[][..], |(_, s)| &s.scenario.after);
        if let Some(circle) = scenario::circle(name, &scenario.after, others) {
            return Err(format!("these tasks would wait for each other for ever: {circle}"));
        }
        r.names_tell_nothing(name, &scenario)?;
        // All that each of its results repeats.
        let data: Vec<_> = record::shown(&scenario).collect();
        let says: Vec<_> = scenario.asserts.iter().filter_map(|(id, _)| Some((id.as_str(), record::means(id, &scenario)?))).collect();
        let mut texts = vec![name];
        texts.extend(r.plan.suite.as_deref().into_iter().chain(scenario.build.as_deref().or(r.plan.build.as_deref())));
        texts.extend(data.iter().chain(&says).flat_map(|(key, value)| [*key, value]));
        texts.extend(scenario.after.iter().map(String::as_str));
        r.kept.takes(&texts, false)?;
        let token = Token::fresh()?;
        self.last_session += 1;
        r.made += 1;
        let id = SessionId(self.last_session);
        let state = State::Waiting { arrived: None, here: false };
        let session = Session { id, token: token.clone(), number: r.made, setup, scenario, state, asked: None, started_at: None, ended_at: None, page: None, record: Record::default() };
        let at = r.tasks.iter().position(|t| t.name == name).unwrap_or_else(|| {
            r.tasks.push(Task { name: name.into(), attempts: Vec::new() });
            r.tasks.len() - 1
        });
        r.tasks[at].attempts.push(session);
        self.changes += 1;
        let member = Member { run, parent: r.parent, session: id, task: name.into(), attempt: r.tasks[at].attempts.len() };
        match can {
            Ok(()) => self.block_the_rest(run, now),
            Err(why) => _ = self.end(id, Outcome::Blocked, Some(why), None, now),
        }
        Ok((member, SessionHandle { name: name.into(), token }.told()))
    }

    /// The task `name` of `run` once more, as it was planned: with what it is
    /// made of again. Not while it still goes on.
    pub fn again(&self, run: RunId, name: &str) -> Result<(Setup, Scenario), String> {
        let task = self.runs.get(&run).and_then(|r| r.tasks.iter().find(|t| t.name == name));
        let last = task.and_then(|t| t.attempts.last()).ok_or_else(|| format!("no such task: {run} has none called {name}"))?;
        if matches!(last.state, State::Over(_)) {
            return Ok((last.setup, last.scenario.clone()));
        }
        Err(format!("{} still goes on: a task is tried again once it has ended, or was cancelled", session_name(name)))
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

    /// Whether `session` takes a command: it is the one that counts for its task,
    /// and has not ended.
    pub fn live(&self, session: SessionId) -> Result<Member, Refused> {
        let (id, run, task, at) = self.find(session).ok_or(Refused::UnknownSession)?;
        let bare = || session_name(&task.name);
        match &task.attempts[at].state {
            _ if !run.open => Err(Refused::RunClosed(id)),
            _ if at + 1 < task.attempts.len() => Err(Refused::Stale(bare())),
            State::Over(end) => Err(Refused::Ended(bare(), end.outcome, end.why.clone())),
            _ => Ok(Member { run: id, parent: run.parent, session, task: task.name.clone(), attempt: at + 1 }),
        }
    }

    /// `session`, also one that has ended.
    pub fn member(&self, session: SessionId) -> Option<Member> {
        self.find(session).map(|(id, run, task, at)| Member { run: id, parent: run.parent, session, task: task.name.clone(), attempt: at + 1 })
    }

    /// The session that counts for task `name` of `run`, if it goes on.
    pub fn task(&self, run: RunId, name: &str) -> Result<Member, String> {
        let tasks = self.runs.get(&run).map(|r| &r.tasks);
        let session = tasks.and_then(|tasks| tasks.iter().find(|t| t.name == name)?.attempts.last());
        match session {
            None => Err(format!("no such task: {run} has none called {name}")),
            Some(session) => self.live(session.id).map_err(|refused| refused.to_string()),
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
        self.changes += 1;
        self.runs.values_mut().flat_map(|r| &mut r.tasks).flat_map(|t| &mut t.attempts)
    }

    // Pages

    pub fn setup(&self, session: SessionId) -> Option<Setup> {
        self.found(session).map(|s| s.setup)
    }

    /// Every run there was.
    pub fn runs(&self) -> impl Iterator<Item = RunId> + '_ {
        self.runs.keys().copied()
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

    /// Whether `run` is one that still goes on.
    pub fn is_open(&self, run: RunId) -> bool {
        self.runs.get(&run).is_some_and(|r| r.open)
    }

    /// Another number than before when something may have changed.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn forget_old(&mut self) {
        while self.closed.len() > REMEMBERED
            && let Some(oldest) = self.closed.pop_front()
        {
            self.runs.remove(&oldest);
        }
    }
}

impl Task {
    fn open(&self) -> bool {
        self.attempts.last().is_some_and(|s| !matches!(s.state, State::Over(_)))
    }
}
