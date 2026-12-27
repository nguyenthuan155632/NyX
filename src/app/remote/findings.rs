//! The reviews for the phones (see `crate::remote::reviews`): what a phone says
//! of a finding, which agents can take a request, and one on its way.

use nyx_remote::{AgentTarget, FindingMark};
use nyx_review::{Reviews, State, Status};

use super::*;
use crate::pilot::destination::Held;
use crate::remote::asking::{Does, Taker, WAITS, works};
use crate::remote::host::{Reply, too_late};
use crate::remote::reviews::{Known, named};
use crate::remote::{Front, unix};

/// The least time from when files changed until the lines are looked for.
const SETTLES: Duration = Duration::from_millis(400);
/// So many times as long as a look took it is not looked again.
const RESTS: u32 = 10;
/// The most that comes to: one look that took long on a busy Mac must not leave
/// a phone with old lines for minutes.
const LONGEST: Duration = Duration::from_secs(20);

const NO_AGENT: &str = "there is no agent in this pane";

/// How long after files changed the lines are looked for, when the last look took `took`.
fn rests(took: Duration) -> Duration {
    took.saturating_mul(RESTS).clamp(SETTLES, LONGEST)
}

impl App {
    /// The reviews are `reviews` now.
    pub(in crate::app) fn reviews_came(&mut self, reviews: &Reviews) {
        self.remote.times.see(reviews, unix(SystemTime::now()));
        self.findings_changed();
    }

    /// A review may be different, or who can take a request.
    pub(in crate::app) fn findings_changed(&self) {
        if let Some(running) = &self.remote.running {
            running.server.findings_changed();
        }
    }

    pub(super) fn known_reviews(&self) -> Known {
        let reviews = self.reviews.reviews();
        // One that NyX read from a file has no terminal, and is finished.
        let left = |review: &nyx_review::Review| review.state == State::Open && self.review_panes.get(&review.id).is_none_or(|pane| !self.panes.contains_key(pane));
        let left = reviews.iter().filter(|review| left(review)).map(|review| review.id.clone()).collect();
        let panes = self.review_panes.iter().filter(|(_, pane)| self.panes.contains_key(pane)).map(|(review, pane)| (review.clone(), *pane)).collect();
        Known { times: self.remote.times.clone(), left, panes, dirs: self.open_folders(), reviews }
    }

    /// Files changed: the lines of the findings may be elsewhere. It takes git
    /// to tell, so not each time.
    pub(super) fn lines_may_move(&mut self) {
        if self.remote.recheck.is_none()
            && !self.reviews.is_empty()
            && self.remote.running.is_some()
        {
            self.remote.recheck = Some(Instant::now());
        }
    }

    pub(super) fn recheck_due(&mut self, now: Instant) -> Option<Instant> {
        // By the last look there was, which can be a quicker one than when they changed.
        let took = self.remote.running.as_ref().map_or(Duration::ZERO, |running| running.link.checks.took());
        let at = self.remote.recheck? + rests(took);
        if at > now {
            return Some(at);
        }
        self.remote.recheck = None;
        if let Some(running) = &self.remote.running {
            running.link.checks.again();
            running.server.findings_changed();
        }
        None
    }

    /// The person says this of `finding` on a phone, which counts as here.
    pub(super) fn mark_for_phone(&mut self, finding: &str, mark: FindingMark, asked: Instant) -> Result<(), String> {
        if instance::too_late(asked, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        let (review, id) = named(finding).ok_or("there is no such finding")?;
        let status = match mark {
            FindingMark::Acknowledge => Status::Acknowledged,
            FindingMark::Dismiss => Status::Dismissed,
            FindingMark::Reopen => Status::Open,
        };
        let change = self.reviews.say(&review, &[id], status, None)?;
        self.reviews_changed(&change);
        Ok(())
    }

    /// The agents that read what they are told, those with nothing to do first.
    pub(super) fn agent_takers(&self) -> Vec<Taker> {
        let mut windows: Vec<(i64, &Win)> = self.windows.values().filter_map(|win| Some((listed_number(&win.window)?, win))).collect();
        windows.sort_by_key(|(number, _)| *number);
        let panes = windows.into_iter().flat_map(|(_, win)| &win.tabs).flat_map(|tab| tab.tree.ids()).filter_map(|id| self.panes.get(&id));
        let mut takers: Vec<Taker> = panes.filter_map(|pane| self.agent_taker(pane)).collect();
        takers.sort_by_key(|taker| taker.does != Does::Rests);
        takers
    }

    /// Those a phone offers for a request. NyX starts none itself.
    pub(super) fn agent_targets(&self) -> Vec<AgentTarget> {
        let told = |taker: Taker| {
            let folder = taker.folder.as_deref().and_then(|folder| folder.file_name()).map(|name| status::clean(&name.to_string_lossy()));
            let reviewed = self.review_panes.values().any(|of| *of == taker.pane);
            let parts = [folder.map(|name| format!("In {name}")), reviewed.then(|| "started a review".into()), (taker.does == Does::Works).then(|| "at work".into())];
            AgentTarget { pane: Some(taker.pane), name: taker.name, note: parts.into_iter().flatten().collect::<Vec<_>>().join(", ") }
        };
        self.agent_takers().into_iter().filter(|taker| matches!(taker.does, Does::Rests | Does::Works)).map(told).collect()
    }

    fn agent_taker(&self, pane: &Pane) -> Option<Taker> {
        let seen = self.remote.watch.fronts.of(pane.id, Held::of(&pane.pty))?;
        let Front::Agent(kind) = &seen.front else { return None };
        self.pane_that_reads(pane.id).ok()?;
        let status = self.agents.of(pane.id).map(|known| &known.state.status);
        let does = match status {
            _ if self.agents.is_kept(pane.id) => Does::Kept,
            Some(nyx_agents::Status::Waiting) => Does::Waits,
            Some(nyx_agents::Status::Working { .. }) => Does::Works,
            _ => Does::Rests,
        };
        let read = self.agent_posted(pane.id).is_some_and(|posted| posted.transcript.is_some());
        Some(Taker { pane: pane.id, name: kind.program().into(), folder: pane.cwd.clone().or_else(|| pane.git.cwd.clone()), does, read })
    }

    /// Hands `text` to the agent in pane `id` and has it begin: that it was
    /// chosen on the phone is the person's word for it. With `rests` one that is
    /// at work does not get it.
    pub(super) fn request_from_phone(&mut self, id: u64, text: &str, rests: bool, asked: Instant, reply: Reply) {
        let status = self.agents.of(id).map(|known| &known.state.status);
        let refused = if too_late(asked, crate::remote::host::TYPING, Instant::now()) {
            Some(instance::BUSY.to_string())
        } else if self.agents.is_kept(id) {
            Some(crate::agents::KEPT.into())
        } else {
            match self.agent_to_answer(id) {
                Ok(Some(_)) if status == Some(&nyx_agents::Status::Waiting) => Some(WAITS.into()),
                Ok(Some(agent)) if rests && matches!(status, Some(nyx_agents::Status::Working { .. })) => Some(works(agent.job.kind.name())),
                Ok(Some(_)) => None,
                // A shell would run it.
                Ok(None) => Some(NO_AGENT.into()),
                Err(why) => Some(why),
            }
        };
        match refused {
            Some(why) => drop(reply.try_send(Err(why))),
            None => self.type_for_phone(id, text, asked, reply),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_look_does_not_put_the_next_off_for_minutes() {
        assert_eq!(rests(Duration::ZERO), SETTLES);
        assert_eq!(rests(Duration::from_millis(100)), Duration::from_secs(1));
        assert_eq!(rests(Duration::from_secs(30)), LONGEST);
    }
}
