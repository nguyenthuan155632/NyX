//! What the commands about runs and sessions are answered: as text, whose
//! first word is the result, as every reply of `nyx web`, or as one JSON
//! object. Only the reply that makes a run or a session has its handle.

use serde_json::{Value, json};

use super::{Member, RunId, Session, Setup, State, Storage, Swarm};
use crate::browsing::Engine;

/// A reply in both forms.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub(super) text: String,
    pub(super) json: Value,
}

/// What the app sees of a session's page now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub url: String,
    /// `agent`; `person` while they have it.
    pub driver: &'static str,
    /// Commands that are not answered yet.
    pub waiting: usize,
}

impl Reply {
    pub fn error(why: impl ToString) -> Reply {
        let why = why.to_string();
        Reply { text: format!("error  {why}"), json: json!({ "ok": false, "error": why }) }
    }

    /// The only one that has the `handle` of `run`.
    pub fn started(run: RunId, handle: &str, name: &str, jobs: usize) -> Reply {
        let json = json!({ "ok": true, "run": run.to_string(), "handle": handle, "name": name, "jobs": jobs });
        Reply { text: format!("ok  {handle}"), json }
    }

    /// The only one that has the `handle` of `member`. `can`: it can have a page,
    /// or why it is blocked; that is no `ok`, so that nobody goes on with it.
    pub fn created(member: &Member, handle: &str, setup: Setup, can: &Result<(), String>) -> Reply {
        let state = if can.is_ok() { "open" } else { "blocked" };
        let mut json = json!({
            "ok": can.is_ok(),
            "state": state,
            "session": member.to_string(),
            "handle": handle,
            "run": member.run.to_string(),
            "task": member.task,
            "attempt": member.attempt,
            "engine": word(setup.engine),
            "storage": stored(setup.storage),
        });
        let Err(why) = can else {
            return Reply { text: format!("ok  {handle}"), json };
        };
        json["error"] = json!(why);
        let again = "it gets no page and none in its place: make it again with another --engine, or once that is put right";
        Reply { text: format!("blocked  {handle}\nnote  {why}\nnote  {again}"), json }
    }

    /// `waited` commands of `member` were stopped.
    pub fn cancelled(member: &Member, waited: usize) -> Reply {
        let text = match waited {
            0 => format!("ok  {member} waited for nothing"),
            1 => format!("ok  1 command of {member} was cancelled"),
            n => format!("ok  {n} commands of {member} were cancelled"),
        };
        Reply { text, json: json!({ "ok": true, "session": member.to_string(), "cancelled": waited }) }
    }

    /// `member` is closed, and `waited` commands of it were stopped by that.
    pub fn closed(member: &Member, waited: usize) -> Reply {
        let text = match waited {
            0 => format!("ok  {member} is closed"),
            1 => format!("ok  {member} is closed, and the command it waited for is cancelled"),
            n => format!("ok  {member} is closed, and the {n} commands it waited for are cancelled"),
        };
        Reply { text, json: json!({ "ok": true, "session": member.to_string(), "state": "closed", "cancelled": waited }) }
    }

    /// `run` is closed, and `sessions` of it with it.
    pub fn run_closed(run: RunId, sessions: usize) -> Reply {
        let with = match sessions {
            0 => String::new(),
            1 => " with its session".into(),
            n => format!(" with its {n} sessions"),
        };
        Reply { text: format!("ok  {run} is closed{with}"), json: json!({ "ok": true, "run": run.to_string(), "state": "closed", "closed": sessions }) }
    }

    /// As the command line prints it.
    pub fn print(&self, json: bool) -> String {
        if json { self.json.to_string() } else { self.text.clone() }
    }
}

impl Swarm {
    /// How `run` is getting on: a line for each task, with its last session.
    /// `look` sees what is in the page of a pane.
    pub fn status(&self, run: RunId, look: impl Fn(u64) -> Option<Look>) -> Reply {
        let Some(r) = self.runs.get(&run) else {
            return Reply::error(super::Refused::UnknownRun);
        };
        let state = if r.open { "open" } else { "closed" };
        let open = self.open_sessions(run);
        let mut text = format!("ok  {run} “{}” is {state}, {open} of {} open, {} at a time", r.name, sessions(r.tasks.len()), r.jobs);
        let mut rows = Vec::new();
        for task in &r.tasks {
            let Some(session) = task.attempts.last() else { continue };
            let member = Member { run, session: session.id, task: task.name.clone(), attempt: task.attempts.len() };
            let seen = session.page.and_then(&look);
            text.push_str(&format!("\n{}", line(&member, session, seen.as_ref())));
            rows.push(json!({
                "session": member.to_string(),
                "task": member.task,
                "attempt": member.attempt,
                "state": session.state.word(),
                "why": session.state.why(),
                "engine": word(session.setup.engine),
                "storage": stored(session.setup.storage),
                "url": seen.as_ref().map(|s| s.url.as_str()),
                "driver": seen.as_ref().map(|s| s.driver),
                "waiting": seen.as_ref().map_or(0, |s| s.waiting),
            }));
        }
        let json = json!({ "ok": true, "run": run.to_string(), "name": r.name, "state": state, "jobs": r.jobs, "sessions": rows });
        Reply { text, json }
    }
}

fn line(member: &Member, session: &Session, seen: Option<&Look>) -> String {
    let mut line = format!("{member}  {}  {}", session.state.word(), session.setup.engine.name());
    if session.setup.storage == Storage::SharedAuth {
        line.push_str("  shared auth");
    }
    if member.attempt > 1 {
        line.push_str(&format!("  attempt {}", member.attempt));
    }
    match seen {
        Some(seen) => {
            line.push_str(&format!("  {}", if seen.url.is_empty() { "nothing loaded" } else { &seen.url }));
            if seen.driver == "person" {
                line.push_str("  the person has it");
            }
            if seen.waiting > 0 {
                line.push_str(&format!("  {} waiting", seen.waiting));
            }
        }
        None => match &session.state {
            State::Open => line.push_str("  no page yet"),
            State::Blocked(why) => line.push_str(&format!("  {why}")),
            State::Closed => {}
        },
    }
    line
}

impl State {
    fn word(&self) -> &'static str {
        match self {
            State::Open => "open",
            State::Blocked(_) => "blocked",
            State::Closed => "closed",
        }
    }

    fn why(&self) -> Option<&str> {
        if let State::Blocked(why) = self { Some(why) } else { None }
    }
}

fn stored(storage: Storage) -> &'static str {
    match storage {
        Storage::Isolated => "isolated",
        Storage::SharedAuth => "shared-auth",
    }
}

fn sessions(n: usize) -> String {
    if n == 1 { "1 session".into() } else { format!("{n} sessions") }
}

/// As `--engine` takes it.
pub(super) fn word(engine: Engine) -> &'static str {
    match engine {
        Engine::WebKit => "webkit",
        Engine::Chrome => "chrome",
    }
}
