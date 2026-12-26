//! Which tasks go on now: how many at once, in which order, after which others,
//! and for how long. Nothing counts the slots that are taken: a task has one as
//! long as it is `Running`, so whatever ends it gives the slot back.

use std::time::{Duration, Instant};

use super::handle::session_name;
use super::record::Outcome;
use super::scenario::TASK_TIME;
use super::{MOST_AT_ONCE, Refused, Run, RunId, Scenario, Session, SessionId, State, Swarm, Task, record};

/// Whether a task whose helper wants its page gets one now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Goes,
    /// And for what.
    Waits(String),
}

/// Who holds the queue of a run up. What the person paused, only they resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pauser {
    Person,
    /// The program that started the run.
    Planner,
}

/// How the tasks that one comes after stand.
enum Before {
    Passed,
    /// Not all have ended: this one.
    Open(String),
    /// This one is not there, so far.
    Missing(String),
    /// This one ended as that.
    Ended(String, Outcome),
}

impl Run {
    fn task(&self, name: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.name == name)
    }

    fn running(&self) -> usize {
        self.last().filter(|(_, s)| matches!(s.state, State::Running(_))).count()
    }

    /// Whether all that names the task `name` or what it is of can be told: an error
    /// when one has a secret of `scenario` in it.
    pub(super) fn names_tell_nothing(&self, name: &str, scenario: &Scenario) -> Result<(), String> {
        let build = scenario.build.as_deref().or(self.plan.build.as_deref());
        let one = [("the name of the task", Some(name)), ("the name of the run", Some(&self.name)), ("--suite", self.plan.suite.as_deref()), ("--build", build)];
        let after = scenario.after.iter().map(|name| ("--after", name.as_str()));
        let asserts = scenario.asserts.iter().map(|(id, _)| ("the ID of an assertion", id.as_str()));
        let mut all = one.into_iter().filter_map(|(what, name)| Some((what, name?))).chain(after).chain(asserts);
        match all.find(|(_, name)| record::tells(name, scenario)) {
            Some((what, _)) => Err(format!("{what} has a secret of the task in it, and is told as it is in the results: take another")),
            None => Ok(()),
        }
    }

    /// The attempt that counts of each task.
    pub(super) fn last(&self) -> impl Iterator<Item = (&Task, &Session)> {
        self.tasks.iter().filter_map(|t| Some((t, t.attempts.last()?)))
    }

    fn before(&self, session: &Session) -> Before {
        let mut waits = Before::Passed;
        for name in &session.scenario.after {
            match self.task(name).and_then(|t| t.attempts.last()).map(|s| &s.state) {
                Some(State::Over(end)) if end.outcome == Outcome::Passed => {}
                Some(State::Over(end)) => return Before::Ended(name.clone(), end.outcome),
                Some(_) => waits = Before::Open(name.clone()),
                None if matches!(waits, Before::Passed) => waits = Before::Missing(name.clone()),
                None => {}
            }
        }
        waits
    }

    /// The next one that gets a slot: of those whose helper is there and that
    /// come after nothing that is still to pass, the one that came first.
    fn next(&self) -> Option<SessionId> {
        if !self.open || self.paused.is_some() || self.running() >= self.plan.jobs {
            return None;
        }
        let waits = |s: &Session| if let State::Waiting { arrived: Some(at), here: true } = s.state { Some(at) } else { None };
        let ready = self.last().filter_map(|(_, s)| Some((waits(s)?, s))).filter(|(_, s)| matches!(self.before(s), Before::Passed));
        ready.min_by_key(|(at, _)| *at).map(|(_, s)| s.id)
    }

    /// For what `session` waits. `all`: how many go on in all runs.
    fn awaits(&self, session: &Session, all: usize) -> String {
        match self.before(session) {
            Before::Open(name) => format!("{} has to pass first", session_name(&name)),
            Before::Missing(name) => format!("{} has to pass first, and is not made yet", session_name(&name)),
            Before::Ended(name, outcome) => stopped_by(&name, outcome),
            Before::Passed => {
                let State::Waiting { arrived: Some(mine), .. } = session.state else { return "it asked for no page yet".into() };
                let earlier = |s: &Session| matches!(s.state, State::Waiting { arrived: Some(at), here: true } if at < mine) && matches!(self.before(s), Before::Passed);
                let ahead = self.last().filter(|(_, s)| earlier(s)).count();
                let line = if ahead > 0 { format!(", and {ahead} came before it") } else { String::new() };
                match self.paused {
                    Some(Pauser::Person) => return format!("the person paused the queue{line}"),
                    Some(Pauser::Planner) => return format!("the queue is paused{line}"),
                    None => {}
                }
                if self.running() < self.plan.jobs && all >= MOST_AT_ONCE {
                    return format!("{all} of {MOST_AT_ONCE} at a time are running in all runs of this NyX{line}");
                }
                format!("{} of {} at a time are running{line}", self.running(), self.plan.jobs)
            }
        }
    }
}

fn stopped_by(name: &str, outcome: Outcome) -> String {
    format!("{} had to pass first, and ended as {}", session_name(name), outcome.word())
}

impl Swarm {
    /// The helper of `session` is there and wants its page. It has a slot from
    /// now on, or it stands in line until `admit` says that it has.
    pub fn asks(&mut self, session: SessionId, now: Instant) -> Gate {
        let Some((id, ..)) = self.find(session) else { return Gate::Waits(String::new()) };
        self.changes += 1;
        let number = self.runs.get_mut(&id).map_or(0, |run| {
            run.arrivals += 1;
            run.arrivals
        });
        match self.session_mut(session).map(|s| (&mut s.state, &mut s.asked)) {
            Some((State::Running(_), _)) => return Gate::Goes,
            Some((State::Waiting { arrived, here }, asked)) => {
                *here = true;
                arrived.get_or_insert(number);
                asked.get_or_insert(now);
            }
            _ => {}
        }
        // One that waits longer goes first, also when its turn came only now.
        if self.next() == Some(session) {
            self.begins(session, now);
            return Gate::Goes;
        }
        Gate::Waits(self.waits_for(session).unwrap_or_default())
    }

    /// Nobody waits for the page of `session` any more. It keeps its place in
    /// line for when its helper asks again, and holds nobody up meanwhile.
    pub fn gives_up(&mut self, session: SessionId) {
        if let Some(State::Waiting { here, .. }) = self.session_mut(session).map(|s| &mut s.state) {
            *here = false;
        }
    }

    /// For what `session` waits; `None` when it does not.
    pub fn waits_for(&self, session: SessionId) -> Option<String> {
        let (_, run, task, at) = self.find(session)?;
        let session = &task.attempts[at];
        matches!(session.state, State::Waiting { .. }).then(|| run.awaits(session, self.running()))
    }

    /// How many tasks go on in all runs.
    pub fn running(&self) -> usize {
        self.runs.values().map(Run::running).sum()
    }

    /// The next one that gets a slot, of whichever run: of the run with the
    /// fewest that go on, so that none keeps the others out, and of two alike the
    /// one that was asked for first.
    fn next(&self) -> Option<SessionId> {
        if self.running() >= MOST_AT_ONCE {
            return None;
        }
        let ready = self.runs.values().filter_map(|run| Some((run.running(), run.next()?)));
        ready.min_by_key(|&(on, session)| (on, self.found(session).and_then(|s| s.asked), session)).map(|(_, session)| session)
    }

    /// No task of `run` goes on from now on that has no slot yet, or they do
    /// again. Those that have one are not touched. Whether that changed anything;
    /// an error when it is not for `who` to say.
    pub fn pause(&mut self, run: RunId, who: Pauser, pause: bool) -> Result<bool, String> {
        let r = self.runs.get_mut(&run).filter(|r| r.open).ok_or_else(|| Refused::RunClosed(run).to_string())?;
        if r.paused == Some(Pauser::Person) && who == Pauser::Planner {
            return if pause { Ok(false) } else { Err(format!("the person paused the queue of {run}: it goes on when they resume it")) };
        }
        let to = pause.then_some(who);
        self.changes += 1;
        Ok(std::mem::replace(&mut r.paused, to).is_some() != pause)
    }

    /// Gives the slots that are free to those that wait for one: these have it
    /// now.
    #[must_use]
    pub fn admit(&mut self, now: Instant) -> Vec<SessionId> {
        let mut go = Vec::new();
        while let Some(next) = self.next() {
            self.begins(next, now);
            go.push(next);
        }
        go
    }

    fn begins(&mut self, session: SessionId, now: Instant) {
        let at = self.clock.now();
        if let Some(session) = self.session_mut(session) {
            session.state = State::Running(now);
            session.started_at = Some(at);
        }
    }

    /// Ends the tasks of `run` that wait for one that did not pass, and those
    /// that wait for these.
    pub(super) fn block_the_rest(&mut self, run: RunId, now: Instant) {
        loop {
            let Some(r) = self.runs.get(&run) else { return };
            let stuck = r.last().filter(|(_, s)| matches!(s.state, State::Waiting { .. })).find_map(|(_, s)| match r.before(s) {
                Before::Ended(name, outcome) => Some((s.id, stopped_by(&name, outcome))),
                _ => None,
            });
            let Some((session, why)) = stuck else { return };
            self.set_over(session, Outcome::Blocked, Some(why), None, now);
        }
    }

    /// `run` gets no more tasks: ends those that wait for one that was never
    /// made.
    pub fn no_more_tasks(&mut self, run: RunId, now: Instant) {
        let Some(r) = self.runs.get(&run) else { return };
        let waits = r.last().filter(|(_, s)| matches!(s.state, State::Waiting { .. }));
        let stuck: Vec<(SessionId, String)> = waits
            .filter_map(|(_, s)| match r.before(s) {
                Before::Missing(name) => Some((s.id, format!("{} had to pass first, and was never made", session_name(&name)))),
                _ => None,
            })
            .collect();
        for (session, why) in stuck {
            self.end(session, Outcome::Blocked, Some(why), None, now);
        }
    }

    // Time

    /// How long `session` may take once it has a slot: never longer than its run.
    pub fn time_of(&self, session: SessionId) -> Duration {
        self.find(session).map_or(TASK_TIME, |(_, run, task, at)| task.attempts[at].scenario.time.unwrap_or(TASK_TIME).min(run.plan.time))
    }

    /// The attempts whose time is over, as what they are to end, and why. One that
    /// had no slot yet did not take too long: it is `Blocked`.
    pub fn overdue(&self, now: Instant) -> Vec<(SessionId, Outcome, String)> {
        let mut late = Vec::new();
        for run in self.runs.values().filter(|r| r.open) {
            let over = now >= run.began + run.plan.time;
            for (_, session) in run.last() {
                let time = self.time_of(session.id);
                let of_run = || format!("the {} s of its run are over", run.plan.time.as_secs());
                match session.state {
                    State::Waiting { .. } if over => late.push((session.id, Outcome::Blocked, format!("{}, and its turn had not come", of_run()))),
                    State::Running(_) if over => late.push((session.id, Outcome::TimedOut, of_run())),
                    State::Running(since) if now >= since + time => late.push((session.id, Outcome::TimedOut, format!("its {} s are over", time.as_secs()))),
                    _ => {}
                }
            }
        }
        late
    }

    /// The runs whose time is over and that still take new tasks: they are to
    /// take none.
    pub fn runs_overdue(&self, now: Instant) -> Vec<RunId> {
        self.runs.iter().filter(|(_, r)| r.open && !r.late && now >= r.began + r.plan.time).map(|(&id, _)| id).collect()
    }

    pub fn out_of_time(&mut self, run: RunId) {
        self.changes += 1;
        if let Some(run) = self.runs.get_mut(&run) {
            run.late = true;
        }
    }

    /// When the next of these is due.
    pub fn due(&self) -> Option<Instant> {
        let runs = self.runs.values().filter(|r| r.open && !r.late);
        let tasks = self.runs.values().filter(|r| r.open).flat_map(Run::last).filter_map(|(_, s)| if let State::Running(since) = s.state { Some(since + self.time_of(s.id)) } else { None });
        runs.map(|r| r.began + r.plan.time).chain(tasks).min()
    }
}
