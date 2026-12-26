//! What the person is shown of the runs: a value made from all that is known of
//! them and their pages, to be compared with the one that is shown. No page is
//! asked for anything for it, and no text in it is longer than a line holds.

use std::time::{Duration, Instant};

use super::{Look, Outcome, Pauser, Run, RunId, Session, SessionId, State, Swarm, Task};
use crate::browsing::{Engine, Sent};

/// Most characters of what a task is at.
const LINE: usize = 200;

/// How many tasks stand how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// They have a slot. `asking` and `yours` are among them.
    pub active: usize,
    /// Their page waits for the person.
    pub asking: usize,
    /// The person has their page.
    pub yours: usize,
    pub queued: usize,
    /// They failed, or took too long.
    pub failed: usize,
    pub passed: usize,
    /// They ended with nothing found: blocked, cancelled or incomplete.
    pub undone: usize,
}

impl Counts {
    fn add(&mut self, stands: Stands) {
        match stands {
            Stands::Queued => self.queued += 1,
            Stands::Running => self.active += 1,
            Stands::Asking => (self.active, self.asking) = (self.active + 1, self.asking + 1),
            Stands::Yours => (self.active, self.yours) = (self.active + 1, self.yours + 1),
            Stands::Over(Outcome::Passed) => self.passed += 1,
            Stands::Over(how) if how.failed() => self.failed += 1,
            Stands::Over(_) => self.undone += 1,
        }
    }

    pub fn and(self, other: Counts) -> Counts {
        Counts {
            active: self.active + other.active,
            asking: self.asking + other.asking,
            yours: self.yours + other.yours,
            queued: self.queued + other.queued,
            failed: self.failed + other.failed,
            passed: self.passed + other.passed,
            undone: self.undone + other.undone,
        }
    }

    /// "1 needs you, 2 active, 1 queued": those there are, the most urgent first.
    pub fn told(self) -> String {
        let all = [(self.asking, "needs you"), (self.active, "active"), (self.queued, "queued"), (self.failed, "failed"), (self.passed, "passed"), (self.undone, "not done")];
        let told: Vec<String> = all.into_iter().filter(|(n, _)| *n > 0).map(|(n, what)| format!("{n} {what}")).collect();
        if told.is_empty() { "no tasks yet".into() } else { told.join(", ") }
    }
}

/// How the last attempt at a task stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Queued,
    Running,
    /// It has a slot, and its page waits for the person.
    Asking,
    /// It has a slot, and the person has its page.
    Yours,
    Over(Outcome),
}

/// The last attempt at a task.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkerView {
    pub session: SessionId,
    pub task: String,
    pub attempt: usize,
    /// `w3`
    pub worker: String,
    pub engine: Engine,
    pub stands: Stands,
    /// How long it has or had its slot, in whole seconds, once it has one.
    pub ran: Option<Duration>,
    /// How many of the assertions it is to report it has, and how many those are.
    pub reported: (usize, usize),
    /// The program that drives its page.
    pub driver: Option<String>,
    /// What it is at, what it waits for, or how it ended.
    pub doing: String,
    /// The web pane of its page, while that is of the run.
    pub page: Option<u64>,
}

/// A run with its tasks, in the order they were made.
#[derive(Clone, Debug, PartialEq)]
pub struct RunView {
    pub run: RunId,
    /// The terminal pane whose program started it.
    pub parent: u64,
    pub name: String,
    pub open: bool,
    pub paused: Option<Pauser>,
    pub counts: Counts,
    pub workers: Vec<WorkerView>,
}

impl Swarm {
    /// The runs that are open, and those of `also`, as far as they are known.
    pub fn overview(&self, also: &[RunId], look: impl Fn(u64) -> Option<Look>, now: Instant) -> Vec<RunView> {
        let shown = self.runs.iter().filter(|(id, run)| run.open || also.contains(id));
        shown.map(|(&id, run)| self.run_view(id, run, &look, now)).collect()
    }

    fn run_view(&self, id: RunId, run: &Run, look: &impl Fn(u64) -> Option<Look>, now: Instant) -> RunView {
        let workers: Vec<WorkerView> = run.last().map(|(task, session)| self.worker_view(task, session, session.page.and_then(look).map(|look| look.of(session)), now)).collect();
        let mut counts = Counts::default();
        workers.iter().for_each(|w| counts.add(w.stands));
        RunView { run: id, parent: run.parent, name: run.name.clone(), open: run.open, paused: run.paused, counts, workers }
    }

    fn worker_view(&self, task: &Task, session: &Session, seen: Option<Look>, now: Instant) -> WorkerView {
        let stands = match (&session.state, &seen) {
            (State::Waiting { .. }, _) => Stands::Queued,
            (State::Running(_), Some(Look { driver: "person", .. })) => Stands::Yours,
            (State::Running(_), Some(Look { asks: true, .. })) => Stands::Asking,
            (State::Running(_), _) => Stands::Running,
            (State::Over(end), _) => Stands::Over(end.outcome),
        };
        let had = !matches!(session.state, State::Waiting { .. } | State::Over(super::End { from: None, .. }));
        let asserts = session.scenario.asserts.len();
        WorkerView {
            session: session.id,
            task: task.name.clone(),
            attempt: task.attempts.len(),
            worker: super::replies::worker(session),
            engine: session.setup.engine,
            stands,
            ran: had.then(|| Duration::from_secs(session.state.ran(now).as_secs())),
            reported: (asserts - session.record.missing(&session.scenario).count(), asserts),
            doing: line(&self.doing(session, stands, seen.as_ref())),
            driver: seen.and_then(|s| s.agent),
            page: session.page,
        }
    }

    fn doing(&self, session: &Session, stands: Stands, seen: Option<&Look>) -> String {
        let step = || session.record.steps.last().cloned();
        let page = || seen.map(|s| s.doing.clone()).filter(|d| !d.is_empty());
        match (stands, &session.state) {
            (Stands::Queued, _) => self.waits_for(session.id).unwrap_or_default(),
            (Stands::Asking, _) => page().unwrap_or_else(|| "its page asks something".into()),
            (_, State::Over(end)) => {
                let cut = session.record.cut.as_ref().map(|cut| {
                    let reached = match cut.sent {
                        Sent::Yes => "had reached the page",
                        Sent::No => "had not reached the page",
                        Sent::Unsure => "may have reached the page",
                    };
                    format!("cut off at {}, which {reached}", cut.command)
                });
                let why = end.why.clone().or_else(|| step().filter(|_| cut.is_none()));
                why.into_iter().chain(cut).collect::<Vec<_>>().join("; ")
            }
            _ => step().or_else(page).unwrap_or_else(|| "opens its page".into()),
        }
    }
}

/// `text` on one line, and no longer than one holds.
fn line(text: &str) -> String {
    let mut chars = text.chars().map(|c| if c.is_whitespace() || c.is_control() { ' ' } else { c });
    let mut line: String = chars.by_ref().take(LINE).collect();
    if chars.next().is_some() {
        line.push('…');
    }
    line
}

/// How often what is shown is made anew while much changes: often enough to be
/// followed, and the reports of eight helpers together are then one change.
const BEAT: Duration = Duration::from_millis(100);
/// How often it is while only the time changes.
const TICK: Duration = Duration::from_secs(1);

/// When the overview is to be made again. The first change shows at once.
#[derive(Debug, Default)]
pub struct Pulse {
    changed: bool,
    last: Option<Instant>,
}

impl Pulse {
    /// Something may look otherwise now.
    pub fn changed(&mut self) {
        self.changed = true;
    }

    /// Whether to make it now. `clock`: the time that tasks take is in sight.
    pub fn beats(&mut self, clock: bool, now: Instant) -> bool {
        let due = self.due(clock, now).is_some_and(|due| due <= now);
        if due {
            (self.changed, self.last) = (false, Some(now));
        }
        due
    }

    /// When it next is, if it is at all.
    pub fn due(&self, clock: bool, now: Instant) -> Option<Instant> {
        let wait = if self.changed { BEAT } else { TICK };
        (self.changed || clock).then(|| self.last.map_or(now, |last| last + wait))
    }
}

#[cfg(test)]
impl RunView {
    /// Run number `run` of terminal pane 1 with a task for each of `tasks`: all
    /// that run or have failed have a page.
    pub fn sample(run: u64, name: &str, tasks: &[(&str, Stands)]) -> RunView {
        let mut counts = Counts::default();
        let mut workers = Vec::new();
        for (n, &(task, stands)) in tasks.iter().enumerate() {
            counts.add(stands);
            let (id, queued) = (run * 100 + n as u64, stands == Stands::Queued);
            let page = !queued && !matches!(stands, Stands::Over(how) if !how.failed());
            workers.push(WorkerView {
                session: SessionId(id),
                task: task.into(),
                attempt: 1,
                worker: format!("w{}", n + 1),
                engine: if n % 2 == 0 { Engine::WebKit } else { Engine::Chrome },
                stands,
                ran: (!queued).then(|| Duration::from_secs(65 + n as u64)),
                reported: (n.min(4), 4),
                driver: page.then(|| "claude".into()),
                doing: format!("what {task} is at"),
                page: page.then_some(id),
            });
        }
        RunView { run: RunId(run), parent: 1, name: name.into(), open: true, paused: None, counts, workers }
    }
}
