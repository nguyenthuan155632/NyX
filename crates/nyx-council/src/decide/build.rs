//! Commits for a seat, joining, reviews and landing. Git does the work
//! elsewhere; here it is decided if it may, and kept what came out.

use std::collections::{BTreeMap, BTreeSet};

use crate::decide::{Done, PerSeat, Work};
use crate::event::Body;
use crate::guard;
use crate::ids::{Commit, SeatId, TaskId};
use crate::limits::MAX_NOTE;
use crate::refusal::{Code, Refusal, no};
use crate::task::{Blob, CommitApproval, Joining, Landing, Made, TaskState};

impl Work<'_> {
    fn done_and_approved(&self, id: &TaskId) -> Done {
        let t = self.task(id)?;
        if t.state != TaskState::Done {
            return no(Code::WrongUse, "The task is not done yet.");
        }
        if self.look().is_done_for_an_old_plan(t) {
            return no(
                Code::Held,
                format!("{id} is done for the old plan. It has to be looked at again."),
            );
        }
        Ok(())
    }

    /// The person allows these very contents, on this very parent.
    pub fn approve_commit(
        &mut self,
        task: TaskId,
        parent: Commit,
        files: BTreeMap<String, Option<Blob>>,
        message: String,
    ) -> Done {
        if !self.s().commits_for_seats {
            return no(Code::NotAllowed, "NyX commits for nobody in this Council.");
        }
        self.done_and_approved(&task)?;
        guard::text("message", &message, MAX_NOTE)?;
        if files.is_empty() || parent.as_str().is_empty() {
            return no(Code::WrongUse, "Nothing is chosen for this commit.");
        }
        files.keys().try_for_each(|f| guard::path(f))?;
        let Some(by) = self.who.as_person().cloned() else {
            return no(Code::NeedsPerson, "Only the person can do that.");
        };
        let op = self.op.clone();
        let approval = CommitApproval { task, parent, files, message, by, op };
        self.emit(Body::CommitApproved { approval });
        Ok(())
    }

    pub fn commit_begin(
        &mut self,
        task: TaskId,
        parent: Commit,
        files: &BTreeMap<String, Option<Blob>>,
        tree: String,
    ) -> Done {
        if self.s().committing.is_some() {
            return no(Code::Busy, "Another commit is under way.");
        }
        let Some(approval) = self.s().may_commit.get(&task) else {
            return no(Code::NeedsPerson, "The person did not approve a commit of this task.");
        };
        if approval.parent != parent {
            return no(
                Code::ParentMoved,
                "The branch has moved since it was approved. Look again.",
            );
        }
        if approval.files != *files {
            return no(Code::Stale, "These are not the contents that were approved.");
        }
        self.done_and_approved(&task)?;
        self.emit(Body::CommitBegan { task, parent, tree });
        Ok(())
    }

    pub fn commit_end(
        &mut self,
        task: TaskId,
        made: Option<Made>,
        why: String,
        found: bool,
    ) -> Done {
        if self.s().committing.as_ref().is_none_or(|c| c.task != task) {
            return no(Code::Unknown, "No commit of this task was begun.");
        }
        let why = why.chars().take(MAX_NOTE).collect();
        self.emit(Body::CommitEnded { task, made, why, found });
        Ok(())
    }

    /// A commit that an agent made by itself. Known again by its patch after a
    /// rebase.
    pub fn commit_seen(&mut self, task: TaskId, made: Made) -> Done {
        let known =
            self.task(&task)?.commits.iter().any(|m| {
                m.commit == made.commit || (!made.patch.is_empty() && m.patch == made.patch)
            });
        if !known {
            self.emit(Body::CommitSeen { task, made });
        }
        Ok(())
    }

    /// Before Git is touched: everything that is joined is approved as it is
    /// at this moment.
    pub fn join_begin(&mut self, mut branches: PerSeat<Commit>) -> Done {
        if !self.is_person() && !self.s().policy.is_free() {
            return no(Code::NeedsPerson, "The person begins the join.");
        }
        if self.s().joining.is_some() {
            return no(Code::Busy, "A join is under way.");
        }
        if self.s().landing.is_some() {
            return no(Code::Busy, "It is being landed.");
        }
        self.is_ready()?;
        let s = self.s();
        let tasks: Vec<TaskId> = crate::joinable::joined(s).iter().map(|t| t.id.clone()).collect();
        let owners: BTreeSet<SeatId> = crate::joinable::joined(s)
            .iter()
            .filter(|t| !t.files.is_empty() || !t.commits.is_empty())
            .filter_map(|t| t.owner)
            .collect();
        if owners.iter().any(|o| !branches.contains_key(o)) {
            return no(Code::WrongUse, "The branch of someone who did a task is missing.");
        }
        branches.retain(|seat, _| owners.contains(seat));
        let order = crate::work::join_order(s);
        let branches =
            order.into_iter().filter_map(|seat| Some((seat, branches.remove(&seat)?))).collect();
        let Some(plan) = s.approval().map(|a| a.plan.clone()) else {
            return no(Code::Held, "Nothing is approved.");
        };
        let (target, tip) = (s.ground.target.clone(), s.ground.tip.clone());
        self.emit(Body::JoinBegan { joining: Joining { branches, target, tip, plan, tasks } });
        Ok(())
    }

    pub fn join_end(
        &mut self,
        commit: Option<Commit>,
        conflicts: Vec<String>,
        repairs: Option<SeatId>,
        found: bool,
    ) -> Done {
        if self.s().joining.is_none() {
            return no(Code::Unknown, "No join was begun.");
        }
        self.emit(Body::JoinEnded { commit, conflicts, repairs, found });
        Ok(())
    }

    /// Who wrote it does not review it.
    pub fn review_begin(&mut self, review: String, task: TaskId, by: SeatId) -> Done {
        let t = self.task(&task)?;
        if t.owner == Some(by) || !self.s().seat(by).is_some_and(|s| s.is_member()) {
            return no(Code::WrongUse, "A review is by another one than who did the task.");
        }
        if t.state != TaskState::Joined {
            return no(Code::WrongUse, "Only what was joined is reviewed.");
        }
        if review.is_empty() || self.s().reviews.iter().any(|r| r.review == review) {
            return no(Code::WrongUse, "That review is there already.");
        }
        self.emit(Body::ReviewBegan { review, task, by });
        Ok(())
    }

    pub fn review_end(&mut self, review: String, open: u32) -> Done {
        let Some(r) = self.s().reviews.iter().find(|r| r.review == review) else {
            return no(Code::Unknown, "There is no such review.");
        };
        if r.open != Some(open) {
            self.emit(Body::ReviewEnded { review, open });
        }
        Ok(())
    }

    /// By the person, apart from all else, and for these four things.
    pub fn land(&mut self, landing: Landing) -> Done {
        let phone = self.who.as_person().is_some_and(|p| p.is_phone());
        if phone && !self.now.start.as_ref().is_some_and(|s| s.phone_may_land) {
            return no(Code::NotAllowed, "That is done on the Mac.");
        }
        let s = self.s();
        if s.landing.is_some() {
            return no(Code::Busy, "It is being landed.");
        }
        let Some(joined) = &s.joined else {
            return no(Code::Held, "Nothing is joined yet.");
        };
        if s.landed.as_ref().is_some_and(|l| l.commit == joined.commit) {
            return no(Code::WrongUse, "That is landed already.");
        }
        let now = [&landing.commit, &landing.tip] == [&joined.commit, &joined.tip]
            && landing.target == joined.target;
        let moved = s.ground.tip != joined.tip || s.ground.target != joined.target;
        let plan = s.approval().is_none_or(|a| a.plan != joined.plan);
        // What was repaired since is not in the joined commit.
        let newer = crate::joinable::joined(s).iter().any(|t| t.state != TaskState::Joined);
        if !now || moved || plan || newer {
            return Err(Refusal::new(
                Code::Stale,
                "Something has changed since it was joined. It is joined and checked again first.",
            )
            .now(serde_json::json!({
                "commit": joined.commit, "target": s.ground.target, "tip": s.ground.tip,
            })));
        }
        if !s.is_checked() {
            return no(Code::Held, "The checks did not pass on this commit.");
        }
        self.is_ready()?;
        self.emit(Body::LandBegan { landing });
        Ok(())
    }

    pub fn landed(&mut self, landing: Landing, found: bool) -> Done {
        if self.s().landing.as_ref() != Some(&landing) {
            return no(Code::Unknown, "No landing like this was begun.");
        }
        self.emit(Body::Landed { landing, found });
        Ok(())
    }

    pub fn land_failed(&mut self, why: String) -> Done {
        if self.s().landing.is_none() {
            return no(Code::Unknown, "No landing was begun.");
        }
        self.emit(Body::LandFailed { why: why.chars().take(MAX_NOTE).collect() });
        Ok(())
    }
}
