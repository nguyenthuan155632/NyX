//! What a run found, for who planned it and for who runs it again: an array of
//! attempts, each complete in itself. It has no handle, no ticket and no pane,
//! and is as good once the pages and the run are closed.

use std::time::Instant;

use serde_json::{Map, Value, json};

use super::record::{self, Assertion, Evidence};
use super::replies::{stored, word, worker};
use super::{Outcome, Reply, Run, RunId, Session, State, Swarm, Task};
use crate::browsing::Sent;

/// Of the form of an attempt here. A field that is added does not change it.
const VERSION: u32 = 1;

impl Swarm {
    /// The attempts of `run` in the order of its tasks, those that still go on
    /// too: with what they are at in place of an outcome, so that nobody takes
    /// them for done.
    pub fn results(&self, run: RunId, now: Instant) -> Reply {
        let Some(r) = self.runs.get(&run) else { return Reply::error(super::Refused::UnknownRun) };
        let all = || r.tasks.iter().flat_map(|task| task.attempts.iter().enumerate().map(move |(at, s)| (task, at + 1, s)));
        let json: Vec<Value> = all().map(|(task, attempt, session)| attempt_json(run, r, task, attempt, session, now)).collect();
        let count = |outcome| all().filter(|(.., s)| matches!(&s.state, State::Over(end) if end.outcome == outcome)).count();
        let mut told: Vec<String> = Outcome::ALL.into_iter().map(|o| (o, count(o))).filter(|(_, n)| *n > 0).map(|(o, n)| format!("{n} {}", o.word())).collect();
        let going = all().filter(|(.., s)| !matches!(s.state, State::Over(_))).count();
        if going > 0 {
            told.push(format!("{going} not over"));
        }
        let told = if told.is_empty() { String::new() } else { format!(": {}", told.join(", ")) };
        let lines: String = all().map(|(task, attempt, session)| format!("\n{}", line(task, attempt, session, now))).collect();
        Reply { text: format!("ok  {} of {run}{told}{lines}", if json.len() == 1 { "1 attempt".into() } else { format!("{} attempts", json.len()) }), json: json!(json) }
    }
}

fn attempt_json(id: RunId, run: &Run, task: &Task, attempt: usize, session: &Session, now: Instant) -> Value {
    let Session { record, scenario, setup, state, .. } = session;
    let telling = record.telling();
    let from = match state {
        State::Waiting { .. } => None,
        State::Running(since) => Some(*since),
        State::Over(end) => end.from,
    };
    let until = if let State::Over(end) = state { end.at } else { now };
    let ms = |from: Instant, to: Instant| (to - from).as_millis() as u64;
    let data: Map<String, Value> = record::shown(scenario).map(|(key, value)| (key.into(), json!(value))).collect();
    let asserted = |a: &Assertion| {
        json!({ "id": a.id, "says": record::means(&a.id, scenario), "expected": a.expected, "actual": a.actual, "passed": a.passed, "declared": a.declared, "viewport": a.viewport })
    };
    let evidence = |e: &Evidence| match e {
        Evidence::Text(text) => json!({ "kind": "text", "text": text }),
        Evidence::Picture(file, viewport) => json!({ "kind": "picture", "file": file, "viewport": viewport }),
    };
    let interrupted = record.cut.as_ref().map(|cut| {
        let sent = match cut.sent {
            Sent::Yes => "yes",
            Sent::No => "no",
            Sent::Unsure => "unsure",
        };
        json!({ "command": cut.command, "sent": sent, "what": cut.what })
    });
    json!({
        "version": VERSION,
        "run": id.to_string(),
        // The number begins again with each NyX; this does not.
        "run_id": run.known,
        "run_began_ms": run.began_at,
        "task": task.name,
        "attempt": attempt,
        "worker": worker(session),
        "mode": record.mode(),
        "engine": word(setup.engine),
        "outcome": state.word(None),
        "why": state.why(),
        "suite": run.plan.suite,
        "seed": run.plan.seed,
        "viewport": telling.and_then(|a| a.viewport).or(record.viewport),
        // What the page was to be; the one above is what it was.
        "asked_viewport": setup.viewport,
        "assertion_id": telling.map(|a| &a.id),
        "build": scenario.build.as_ref().or(run.plan.build.as_ref()),
        "served": record.served(),
        "elapsed_ms": ms(from.unwrap_or(until), until),
        "steps": record.steps,
        "expected": telling.map(|a| &a.expected),
        "actual": telling.map(|a| &a.actual),
        "evidence": record.evidence.iter().map(evidence).collect::<Vec<_>>(),
        "assertions": record.assertions.iter().map(asserted).collect::<Vec<_>>(),
        "missing": record.missing(scenario).collect::<Vec<_>>(),
        // Of failures: nothing else has them, whatever it ended as.
        "not_taken": record.lost,
        "interrupted": interrupted,
        "storage": stored(setup.storage),
        "after": scenario.after,
        "data": data,
        "commands": record.commands,
        // From the start of the run, to tell what went on at one time. The Mac slept
        // for none of it.
        "asked_ms": session.asked.map(|at| ms(run.began, at)),
        "started_ms": from.map(|at| ms(run.began, at)),
        "ended_ms": if let State::Over(end) = state { Some(ms(run.began, end.at)) } else { None },
        // On the clock of the day, to tell what came first, also of two runs.
        "started_at_ms": session.started_at,
        "ended_at_ms": session.ended_at,
    })
}

fn line(task: &Task, attempt: usize, session: &Session, now: Instant) -> String {
    let mut line = format!("{}  {}  {}", task.name, session.state.word(None), session.setup.engine.name());
    if attempt > 1 || attempt < task.attempts.len() {
        line.push_str(&format!("  attempt {attempt}"));
    }
    line.push_str(&format!("  {:.1} s", session.state.ran(now).as_secs_f64()));
    let held = session.record.assertions.iter().filter(|a| a.passed).count();
    match (session.state.why(), session.record.assertions.len()) {
        (Some(why), _) => line.push_str(&format!("  {why}")),
        (None, 0) => {}
        (None, all) => line.push_str(&format!("  {held} of {all} assertions hold")),
    }
    // The first may be why it ended, and is that as far as there was room.
    let why = session.state.why().unwrap_or_default();
    for lost in session.record.lost.iter().filter(|lost| why.is_empty() || !lost.starts_with(why.trim_end_matches('…'))) {
        line.push_str(&format!("  {lost}"));
    }
    if let Some(cut) = &session.record.cut {
        line.push_str(&format!("  cut off at {}: {}", cut.command, cut.what));
    }
    line
}
