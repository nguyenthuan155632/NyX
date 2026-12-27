//! The reviews for the phones (see `crate::remote::reviews`): what a phone says
//! of a finding, which agents can take a request, and one on its way.

use nyx_remote::{AgentTarget, FindingMark};
use nyx_review::{Reviews, State, Status};

use super::*;
use crate::pilot::destination::Held;
use crate::remote::host::{Reply, too_late};
use crate::remote::reviews::{Known, named};
use crate::remote::{Front, unix};

/// The least time from when files changed until the lines are looked for.
const SETTLES: Duration = Duration::from_millis(400);
/// So many times as long as a look took it is not looked again.
const RESTS: u32 = 10;

const NO_AGENT: &str = "there is no agent in this pane";
const WAITS: &str = "the agent waits for an answer: answer it first";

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
        Known { times: self.remote.times.clone(), left, dirs: self.open_folders(), reviews }
    }

    /// Files changed: the lines of the findings may be elsewhere. It takes git
    /// to tell, so not each time.
    pub(super) fn lines_may_move(&mut self) {
        if self.remote.recheck.is_none()
            && !self.reviews.is_empty()
            && let Some(running) = &self.remote.running
        {
            self.remote.recheck = Some(Instant::now() + (running.link.checks.took() * RESTS).max(SETTLES));
        }
    }

    pub(super) fn recheck_due(&mut self, now: Instant) -> Option<Instant> {
        let at = self.remote.recheck?;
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

    /// The panes with an agent that reads what it is told, those with nothing
    /// to do first. NyX starts none itself.
    pub(super) fn agent_targets(&self) -> Vec<AgentTarget> {
        let mut windows: Vec<(i64, &Win)> = self.windows.values().filter_map(|win| Some((listed_number(&win.window)?, win))).collect();
        windows.sort_by_key(|(number, _)| *number);
        let panes = windows.into_iter().flat_map(|(_, win)| &win.tabs).flat_map(|tab| tab.tree.ids()).filter_map(|id| self.panes.get(&id));
        let mut targets: Vec<(bool, AgentTarget)> = panes.filter_map(|pane| self.agent_target(pane)).collect();
        targets.sort_by_key(|(busy, _)| *busy);
        targets.into_iter().map(|(_, target)| target).collect()
    }

    /// The agent in `pane`, and whether it is at work.
    fn agent_target(&self, pane: &Pane) -> Option<(bool, AgentTarget)> {
        let seen = self.remote.watch.fronts.of(pane.id, Held::of(&pane.pty))?;
        let Front::Agent(kind) = &seen.front else { return None };
        self.pane_that_reads(pane.id).ok()?;
        let status = self.agents.of(pane.id).map(|known| &known.state.status);
        if status == Some(&nyx_agents::Status::Waiting) {
            return None;
        }
        let folder = pane.cwd.as_deref().and_then(|cwd| cwd.file_name()).map(|name| status::clean(&name.to_string_lossy()));
        let busy = matches!(status, Some(nyx_agents::Status::Working { .. }));
        let reviewed = self.review_panes.values().any(|of| *of == pane.id);
        let parts = [folder.map(|name| format!("In {name}")), reviewed.then(|| "started a review".into()), busy.then(|| "at work".into())];
        let note = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        Some((busy, AgentTarget { pane: Some(pane.id), name: kind.program().into(), note }))
    }

    /// Hands `text` to the agent in pane `id` and has it begin: that it was
    /// chosen on the phone is the person's word for it.
    pub(super) fn request_from_phone(&mut self, id: u64, text: &str, asked: Instant, reply: Reply) {
        let refused = if too_late(asked, crate::remote::host::TYPING, Instant::now()) {
            Some(instance::BUSY.to_string())
        } else if self.agents.of(id).is_some_and(|known| known.state.status == nyx_agents::Status::Waiting) {
            Some(WAITS.into())
        } else {
            match self.agent_to_answer(id) {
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
