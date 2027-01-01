//! How attempts end, and what goes with them. Each ends once, whoever ends it,
//! and there is no way back: what it found stays as it is.

use std::time::Instant;

use super::{End, MOST_LEFT, Member, Outcome, Refused, Run, RunId, SessionId, State, Swarm, record};
use crate::browsing::Cut;

const PAGE_GONE: &str = "its page was closed";

impl Swarm {
    /// `session` ends as `outcome`, unless it has ended: false then, and nothing
    /// changes. `cut`: the step that was under way in its page.
    pub fn end(&mut self, session: SessionId, outcome: Outcome, why: Option<String>, cut: Option<Cut>, now: Instant) -> bool {
        let ended = self.set_over(session, outcome, why, cut, now);
        if ended
            && let Some(member) = self.member(session)
        {
            self.block_the_rest(member.run, now);
        }
        ended
    }

    pub(super) fn set_over(&mut self, session: SessionId, outcome: Outcome, why: Option<String>, cut: Option<Cut>, now: Instant) -> bool {
        let ended_at = self.clock.now();
        let Some((session, kept)) = self.with_kept(session) else { return false };
        let from = match session.state {
            State::Over(_) => return false,
            State::Running(since) => Some(since),
            State::Waiting { .. } => None,
        };
        // Why it ended is kept in any case, and is only shorter when the run has no
        // room left.
        let mut keep = |text: &str| {
            let text = record::reason(text, &session.scenario);
            if kept.takes(&[&text], false).is_ok() { text } else { record::short(&text) }
        };
        let why = why.map(|why| keep(&why));
        let cut = cut.map(|cut| Cut { command: keep(&cut.command), what: keep(&cut.what), sent: cut.sent });
        session.record.cut = cut;
        session.state = State::Over(End { outcome, why, from, at: now });
        session.ended_at = Some(ended_at);
        true
    }

    /// The attempts of `run` that have not ended.
    pub fn going(&self, run: RunId) -> Vec<SessionId> {
        self.runs.get(&run).into_iter().flat_map(Run::last).filter(|(_, s)| !matches!(s.state, State::Over(_))).map(|(_, s)| s.id).collect()
    }

    /// `run` takes nothing more. What still goes on in it is cancelled.
    pub fn close_run(&mut self, run: RunId, now: Instant) {
        self.no_more_tasks(run, now);
        for session in self.going(run) {
            self.end(session, Outcome::Cancelled, Some("its run was closed".into()), None, now);
        }
        self.changes += 1;
        if let Some(it) = self.runs.get_mut(&run) {
            if it.open {
                self.closed.push_back(run);
            }
            (it.open, it.paused) = (false, None);
        }
    }

    /// The page of `session` is the person's from now on: it is no longer of the
    /// run, and nothing of that closes it.
    pub fn gives_page_away(&mut self, session: SessionId) {
        if let Some(session) = self.session_mut(session) {
            session.page = None;
        }
    }

    /// What the commands of `member` are told when its page is closed under them.
    pub fn page_gone(member: &Member) -> String {
        Refused::Ended(member.to_string(), Outcome::Cancelled, Some(PAGE_GONE.into())).to_string()
    }

    /// The panes `gone` closed, whoever closed them, with what was under way in
    /// each: a session does not outlive its page.
    pub fn pages_gone(&mut self, gone: Vec<(u64, Option<Cut>)>, now: Instant) {
        for (pane, cut) in gone {
            let Some(session) = self.sessions_mut().find(|s| s.page == Some(pane)).map(|s| s.id) else { continue };
            self.end(session, Outcome::Cancelled, Some(PAGE_GONE.into()), cut, now);
            if let Some(session) = self.session_mut(session) {
                session.page = None;
            }
        }
    }

    /// The runs that the programs in the terminal panes `gone` started, and that
    /// end with them.
    pub fn runs_of(&self, gone: &[u64]) -> Vec<RunId> {
        self.runs.iter().filter(|(_, r)| r.open && gone.contains(&r.parent)).map(|(&id, _)| id).collect()
    }

    /// The pages of those runs, which close with them.
    pub fn pages_of(&self, gone: &[u64]) -> Vec<u64> {
        let runs = self.runs.values().filter(|r| r.open && gone.contains(&r.parent));
        runs.flat_map(|run| &run.tasks).flat_map(|task| &task.attempts).filter_map(|session| session.page).collect()
    }

    /// The pages of sessions that have ended: those that are to close, and those
    /// that stay to be looked at. These are of tasks that failed or ran out of
    /// time, the newest of each run, until the run closes.
    pub fn ended_pages(&self) -> (Vec<u64>, Vec<u64>) {
        let (mut close, mut stay) = (Vec::new(), Vec::new());
        for run in self.runs.values() {
            let mut left: Vec<(Instant, u64)> = Vec::new();
            for session in run.tasks.iter().flat_map(|t| &t.attempts) {
                match (&session.state, session.page) {
                    (State::Over(end), Some(page)) if run.open && end.outcome.failed() => left.push((end.at, page)),
                    (State::Over(_), Some(page)) => close.push(page),
                    _ => {}
                }
            }
            left.sort();
            let old = left.len().saturating_sub(MOST_LEFT);
            close.extend(left.drain(..old).map(|(_, page)| page));
            stay.extend(left.into_iter().map(|(_, page)| page));
        }
        (close, stay)
    }
}
