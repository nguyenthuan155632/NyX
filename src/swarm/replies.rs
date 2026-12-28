//! What the commands about runs and sessions are answered: as text, whose
//! first word is the result, as every reply of `nyx web`, or as one JSON
//! object. Only the reply that makes a run or a session has its handle.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::handle::session_name;
use super::record::{Assertion, clean};
use super::{MOST_AT_ONCE, Member, Outcome, Pauser, Plan, RunId, Scenario, Session, SessionId, State, Storage, Swarm};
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
    /// The program that drives it, or did until the person took it.
    pub agent: Option<String>,
    /// Commands that are not answered yet.
    pub waiting: usize,
    /// It asks the person something, and stands still until they answer.
    pub asks: bool,
    /// What it asks, or what is done in it now, in words for the person.
    pub doing: String,
}

/// What NyX holds now for a run, and for all: nothing once a run is closed. For
/// who checks that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holds {
    /// Its pages, commands that wait, and whether it has a login to share.
    pub pages: usize,
    pub commands: usize,
    pub logins: bool,
    /// Places for cookies that are apart, of all runs, and when something is next
    /// due for one.
    pub stores: usize,
    pub due: Option<Duration>,
    /// Frames that the window of the run drew so far, and how many had another
    /// layout.
    pub frames: (u64, u64),
}

impl Look {
    /// Without the secrets of the task whose page it is: an address can have one.
    pub(super) fn of(self, session: &Session) -> Look {
        Look { url: clean(&self.url, &session.scenario), doing: clean(&self.doing, &session.scenario), ..self }
    }
}

impl Reply {
    pub fn error(why: impl ToString) -> Reply {
        let why = why.to_string();
        Reply { text: format!("error  {why}"), json: json!({ "ok": false, "error": why }) }
    }

    /// What a page `said` when it did not do what it was asked to: as it is, and in
    /// JSON as any other error.
    pub fn not_done(said: String) -> Reply {
        let json = json!({ "ok": false, "error": said.strip_prefix("error  ").unwrap_or(&said) });
        Reply { text: said, json }
    }

    /// The only one that has the `handle` of `run`.
    pub fn started(run: RunId, handle: &str, name: &str, plan: &Plan) -> Reply {
        let json = json!({
            "ok": true,
            "run": run.to_string(),
            "handle": handle,
            "name": name,
            "jobs": plan.jobs,
            "queue": plan.queue,
            "deadline": plan.time.as_secs(),
            "suite": plan.suite,
            "seed": plan.seed,
            "build": plan.build,
        });
        Reply { text: format!("ok  {handle}"), json }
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

    /// `run` is closed, and `sessions` that still went on with it.
    pub fn run_closed(run: RunId, sessions: usize) -> Reply {
        let with = match sessions {
            0 => String::new(),
            1 => ", and a task that still went on is cancelled".into(),
            n => format!(", and {n} tasks that still went on are cancelled"),
        };
        let text = format!("ok  {run} is closed{with}\nnote  its results are kept: nyx web swarm results RUN");
        Reply { text, json: json!({ "ok": true, "run": run.to_string(), "state": "closed", "cancelled": sessions }) }
    }

    /// The queue of `run` is paused, or goes on. `anew`: it was not so before.
    pub fn paused(run: RunId, paused: bool, anew: bool) -> Reply {
        let text = match (paused, anew) {
            (true, true) => format!("ok  the queue of {run} is paused\nnote  tasks that have a page go on, and no other begins until nyx web swarm resume RUN"),
            (true, false) => format!("ok  the queue of {run} was paused already"),
            (false, true) => format!("ok  the queue of {run} goes on"),
            (false, false) => format!("ok  the queue of {run} was not paused"),
        };
        Reply { text, json: json!({ "ok": true, "run": run.to_string(), "paused": paused, "changed": anew }) }
    }

    /// Nothing was done, as it was done before or comes too late.
    pub fn unchanged(member: &Member, why: &str) -> Reply {
        Reply { text: format!("unchanged  {why}"), json: json!({ "ok": false, "unchanged": true, "session": member.to_string(), "attempt": member.attempt, "error": why }) }
    }

    pub fn noted(member: &Member) -> Reply {
        Reply { text: format!("ok  noted for {member}"), json: json!({ "ok": true, "session": member.to_string(), "attempt": member.attempt }) }
    }

    pub fn pictured(member: &Member, file: &std::path::Path) -> Reply {
        let json = json!({ "ok": true, "session": member.to_string(), "attempt": member.attempt, "file": file });
        Reply { text: format!("ok  picture kept for {member}\n{}", file.display()), json }
    }

    /// `missing`: what is still to be reported.
    pub fn asserted(member: &Member, last: &Assertion, missing: &[&str]) -> Reply {
        let verdict = if last.passed { "passed" } else { "failed" };
        let mut text = format!("ok  {} {verdict}", last.id);
        if !last.declared {
            text.push_str("\nnote  the task did not ask for an assertion of that name; it counts all the same");
        }
        text.push_str(&match missing {
            [] => "\nnote  nothing else is to be reported: nyx web --session HANDLE report finish".into(),
            _ => format!("\nnote  still to report: {}", missing.join(", ")),
        });
        let json = json!({ "ok": true, "session": member.to_string(), "attempt": member.attempt, "assertion": last.id, "passed": last.passed, "declared": last.declared, "missing": missing });
        Reply { text, json }
    }

    /// The tasks `names` did not go on because this one had not passed.
    pub fn and_held_up(mut self, names: &[String]) -> Reply {
        if !names.is_empty() {
            self.json["held_up"] = json!(names);
            self.text.push_str(&format!("\nnote  did not run as this had not passed, and can be tried again too: {}", names.join(", ")));
        }
        self
    }

    /// As the command line prints it.
    pub fn print(&self, json: bool) -> String {
        if json { self.json.to_string() } else { self.text.clone() }
    }
}

impl Swarm {
    /// The only reply that has the `handle` of `session`, with all that its
    /// helper is to know. One that is blocked is no `ok`, so that nobody goes on
    /// with it.
    pub fn created(&self, session: SessionId, handle: &str) -> Reply {
        let Some((member, it)) = self.member(session).zip(self.found(session)) else { return Reply::error(super::Refused::UnknownSession) };
        let mut json = self.task_json(&member, it);
        json["handle"] = json!(handle);
        let State::Over(end) = &it.state else {
            json["ok"] = json!(true);
            let bare = it.scenario == Scenario::default() && it.setup.viewport.is_none();
            let lines = if bare { String::new() } else { self.task_lines(it) };
            return Reply { text: format!("ok  {handle}{lines}"), json };
        };
        let why = end.why.clone().unwrap_or_default();
        json["error"] = json!(why);
        let other = if it.setup.engine == super::command::USUAL { "" } else { ", or without --engine if that is why" };
        Reply { text: format!("blocked  {handle}\nnote  {why}\nnote  it gets no page and none in its place: make it again once that is put right{other}"), json }
    }

    /// The same for who has the handle already, and only of that task.
    pub fn brief(&self, session: SessionId) -> Reply {
        let Some((member, it)) = self.member(session).zip(self.found(session)) else { return Reply::error(super::Refused::UnknownSession) };
        let mut json = self.task_json(&member, it);
        json["ok"] = json!(true);
        let state = it.state.word(None);
        let waits = self.waits_for(session).map(|why| format!(", {why}")).unwrap_or_default();
        let how = [
            "nyx web --session HANDLE open URL opens your page, and the other commands of nyx web go there too. HANDLE is what you gave this command. When the answer is queued, send the same again",
            "nyx web --session HANDLE report step \"what you did\"",
            "nyx web --session HANDLE report assert ID --expected \"what is to be there\" --actual \"what is there\" --pass, or --fail when it is not so, for each assertion",
            "nyx web --session HANDLE report evidence --text \"what shows it\", or --shot for a picture of the page",
            "nyx web --session HANDLE report finish, at the end; or with --blocked \"why\" when you cannot go on",
        ];
        let build = self.build_of(session);
        let asks = build.map(|_| "nyx web --session HANDLE report build \"what it says\", when the server says which build it serves: take it from there, not from this brief");
        let how: Vec<&str> = how.into_iter().chain(asks).collect();
        json["how"] = json!(how);
        let how: String = how.iter().map(|line| format!("\nhow  {line}")).collect();
        let how = format!("{}{how}", build.map(|b| format!("\nbuild  {b}")).unwrap_or_default());
        Reply { text: format!("ok  {member} of {}, attempt {}: {state}{waits}{}{how}", member.run, member.attempt, self.task_lines(it)), json }
    }

    /// The build that `session` is to find at the server.
    fn build_of(&self, session: SessionId) -> Option<&str> {
        let (_, run, task, at) = self.find(session)?;
        task.attempts[at].scenario.build.as_deref().or(run.plan.build.as_deref())
    }

    /// What a task is to do, a line each.
    fn task_lines(&self, session: &Session) -> String {
        let Session { scenario, setup, .. } = session;
        let mut lines = String::new();
        let mut line = |what: &str, text: &str| lines.push_str(&format!("\n{what}  {text}"));
        if let Some(goal) = &scenario.goal {
            line("goal", &goal.trim().replace('\n', "\n      "));
        }
        if !scenario.after.is_empty() {
            line("after", &scenario.after.iter().map(|n| session_name(n)).collect::<Vec<_>>().join(", "));
        }
        for (key, value) in &scenario.data {
            line("data", &format!("{key}={value}"));
        }
        for (id, text) in &scenario.asserts {
            line("assert", format!("{id}  {text}").trim_end());
        }
        if let Some((w, h)) = setup.viewport {
            line("page", &format!("{w} x {h} px"));
        }
        line("time", &format!("{} s from your first page", self.time_of(session.id).as_secs()));
        lines
    }

    fn task_json(&self, member: &Member, session: &Session) -> Value {
        let Session { scenario, setup, .. } = session;
        let data: serde_json::Map<String, Value> = scenario.data.iter().map(|(key, value)| (key.clone(), json!(value))).collect();
        json!({
            "ok": false,
            "state": session.state.word(None),
            "session": member.to_string(),
            "handle": null,
            "run": member.run.to_string(),
            "task": member.task,
            "attempt": member.attempt,
            "worker": worker(session),
            "engine": word(setup.engine),
            "storage": stored(setup.storage),
            "viewport": setup.viewport,
            "goal": scenario.goal,
            "after": scenario.after,
            "data": data,
            "assertions": scenario.asserts.iter().map(|(id, text)| json!({ "id": id, "text": text })).collect::<Vec<_>>(),
            "deadline": self.time_of(session.id).as_secs(),
            "build": self.build_of(session.id),
        })
    }

    /// How the attempt `session` has ended, for its helper or who planned it.
    /// `waited`: the commands of it that were stopped by that.
    pub fn ended(&self, session: SessionId, waited: usize) -> Reply {
        let Some((member, it)) = self.member(session).zip(self.found(session)) else { return Reply::error(super::Refused::UnknownSession) };
        let State::Over(end) = &it.state else { return Reply::error(format!("{member} still goes on")) };
        let mut text = format!("ok  {member} has ended as {}", end.outcome.word());
        if let Some(why) = &end.why {
            text.push_str(&format!(": {why}"));
        }
        match waited {
            0 => {}
            1 => text.push_str("\nnote  the command it waited for is cancelled"),
            n => text.push_str(&format!("\nnote  the {n} commands it waited for are cancelled")),
        }
        if let Some(cut) = &it.record.cut {
            text.push_str(&format!("\nnote  it was cut off at {}: {}", cut.command, cut.what));
        }
        let json = json!({ "ok": true, "session": member.to_string(), "task": member.task, "attempt": member.attempt, "state": end.outcome.word(), "why": end.why, "cancelled": waited });
        Reply { text, json }
    }

    /// The tasks of `run` that did not go on because `name` did not pass.
    pub fn held_up_by(&self, run: RunId, name: &str) -> Vec<String> {
        let blocked = |s: &Session| matches!(&s.state, State::Over(end) if end.outcome == Outcome::Blocked && end.from.is_none());
        let after = |s: &Session| s.scenario.after.iter().any(|n| n == name);
        self.runs.get(&run).into_iter().flat_map(super::Run::last).filter(|(_, s)| blocked(s) && after(s)).map(|(t, _)| t.name.clone()).collect()
    }

    /// How `run` is getting on: a line for each task, with its last attempt.
    /// `look` sees what is in the page of a pane.
    pub fn status(&self, run: RunId, look: impl Fn(u64) -> Option<Look>, held: &Holds, now: Instant) -> Reply {
        let Some(r) = self.runs.get(&run) else {
            return Reply::error(super::Refused::UnknownRun);
        };
        let state = if r.open { "open" } else { "closed" };
        let paused = match r.paused {
            None => "",
            Some(Pauser::Person) => ", its queue paused by the person",
            Some(Pauser::Planner) => ", its queue paused",
        };
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        let (mut lines, mut rows) = (String::new(), Vec::new());
        for (task, session) in r.last() {
            let member = Member { run, parent: r.parent, session: session.id, task: task.name.clone(), attempt: task.attempts.len() };
            let seen = session.page.and_then(&look).map(|look| look.of(session));
            let stands = session.state.word(seen.as_ref());
            match counts.iter_mut().find(|(word, _)| *word == stands) {
                Some((_, n)) => *n += 1,
                None => counts.push((stands, 1)),
            }
            let why = self.waits_for(session.id).or_else(|| session.state.why().map(String::from));
            lines.push_str(&format!("\n{}", line(&member, session, seen.as_ref(), why.as_deref(), now)));
            rows.push(json!({
                "session": member.to_string(),
                "task": member.task,
                "attempt": member.attempt,
                "worker": worker(session),
                "state": stands,
                "why": why,
                "engine": word(session.setup.engine),
                "storage": stored(session.setup.storage),
                "elapsed_ms": session.state.ran(now).as_millis() as u64,
                "step": session.record.steps.last(),
                "reported": session.record.assertions.len(),
                "asserts": session.scenario.asserts.len(),
                "url": seen.as_ref().map(|s| s.url.as_str()),
                "driver": seen.as_ref().map(|s| s.driver),
                "waiting": seen.as_ref().map_or(0, |s| s.waiting),
            }));
        }
        let told: Vec<String> = counts.iter().map(|(word, n)| format!("{n} {word}")).collect();
        let told = if told.is_empty() { "no tasks yet".into() } else { told.join(", ") };
        let counts: serde_json::Map<String, Value> = counts.into_iter().map(|(word, n)| (word.into(), json!(n))).collect();
        let json = json!({
            "ok": true,
            "run": run.to_string(),
            "name": r.name,
            "state": state,
            "paused": r.paused.is_some(),
            "paused_by": r.paused.map(|who| if who == Pauser::Person { "person" } else { "planner" }),
            "jobs": r.plan.jobs,
            "counts": counts,
            "sessions": rows,
            "held": { "pages": held.pages, "commands": held.commands, "logins": held.logins },
            "all_runs": {
                "running": self.running(),
                "most": MOST_AT_ONCE,
                "stores": held.stores,
                "due_ms": held.due.map(|due| due.as_millis() as u64),
                "frames": held.frames.0,
                "layouts": held.frames.1,
            },
        });
        Reply { text: format!("ok  {run} “{}” is {state}{paused}: {told}, {} at a time{lines}", r.name, r.plan.jobs), json }
    }
}

fn line(member: &Member, session: &Session, seen: Option<&Look>, why: Option<&str>, now: Instant) -> String {
    let mut line = format!("{member}  {}  {}", session.state.word(seen), session.setup.engine.name());
    line.push_str(match session.setup.storage {
        Storage::Profile => "",
        Storage::Isolated => "  isolated",
        Storage::SharedAuth => "  shared auth",
    });
    if member.attempt > 1 {
        line.push_str(&format!("  attempt {}", member.attempt));
    }
    if let State::Running(_) | State::Over(super::End { from: Some(_), .. }) = session.state {
        line.push_str(&format!("  {:.1} s", session.state.ran(now).as_secs_f64()));
    }
    if let Some(why) = why {
        line.push_str(&format!("  {why}"));
    } else if let Some(step) = session.record.steps.last() {
        line.push_str(&format!("  “{}”", step.replace('\n', " ")));
    }
    if let Some(seen) = seen {
        line.push_str(&format!("  {}", if seen.url.is_empty() { "nothing loaded" } else { &seen.url }));
        if seen.waiting > 0 {
            line.push_str(&format!("  {} waiting", seen.waiting));
        }
    }
    line
}

impl State {
    /// `seen`: its page as it is now.
    pub(super) fn word(&self, seen: Option<&Look>) -> &'static str {
        match (self, seen) {
            (State::Waiting { .. }, _) => "waiting",
            (State::Running(_), Some(Look { driver: "person", .. })) => "paused",
            (State::Running(_), Some(Look { asks: true, .. })) => "awaiting-input",
            (State::Running(_), _) => "running",
            (State::Over(end), _) => end.outcome.word(),
        }
    }

    pub(super) fn why(&self) -> Option<&str> {
        if let State::Over(end) = self { end.why.as_deref() } else { None }
    }

    /// How long it had its slot.
    pub(super) fn ran(&self, now: Instant) -> Duration {
        match self {
            State::Waiting { .. } => Duration::ZERO,
            State::Running(since) => now - *since,
            State::Over(end) => end.from.map_or(Duration::ZERO, |from| end.at - from),
        }
    }
}

/// `w3`: the helper of `session`, by which session of its run that is.
pub(super) fn worker(session: &Session) -> String {
    format!("w{}", session.number)
}

pub(super) fn stored(storage: Storage) -> &'static str {
    match storage {
        Storage::Profile => "profile",
        Storage::Isolated => "isolated",
        Storage::SharedAuth => "shared-auth",
    }
}

/// As `--engine` takes it.
pub(super) fn word(engine: Engine) -> &'static str {
    match engine {
        Engine::WebKit => "webkit",
        Engine::Chrome => "chrome",
    }
}
