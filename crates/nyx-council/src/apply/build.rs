//! Tasks, folders, commits, joining, reviews and landing.

use crate::event::{Body, Event};
use crate::ids::TaskId;
use crate::plan::Look;
use crate::state::{Committing, Place, State};
use crate::task::{JoinedTree, Task, TaskReview, TaskState};

impl State {
    fn task_mut(&mut self, id: &TaskId, change: impl FnOnce(&mut Task)) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == *id) {
            change(t);
        }
    }

    pub(super) fn apply_build(&mut self, event: &Event) {
        match &event.body {
            Body::TaskAdded { task } => self.tasks.push(task.clone()),
            Body::TaskChanged { task, state, now, done_for, files } => {
                self.task_mut(task, |t| {
                    // Done once more, after something under it changed: what it
                    // made before is in its commits.
                    t.state = *state;
                    t.now = now.clone();
                    if *state == TaskState::Done {
                        t.done_for = done_for.clone();
                        t.files = files.clone();
                    }
                });
            }
            Body::AreaChanged { task, area, owner } => self.task_mut(task, |t| {
                if let Some(area) = area {
                    t.area = area.clone();
                    t.strayed.retain(|f| !crate::task::covers(area, f));
                }
                if let Some(owner) = owner {
                    t.owner = Some(*owner);
                    if t.state == TaskState::Open {
                        t.state = TaskState::Ready;
                    }
                }
            }),
            Body::Strayed { task, files } => self.task_mut(task, |t| t.strayed = files.clone()),
            Body::TreeMade { seat, path, branch, from } => {
                let place =
                    Place { path: path.clone(), branch: branch.clone(), from: from.clone() };
                self.trees.insert(*seat, place);
            }
            Body::TreeRemoved { seat, .. } => drop(self.trees.remove(seat)),
            Body::JoinBegan { joining } => {
                self.joining = Some(joining.clone());
                self.joined = None;
            }
            Body::JoinEnded { commit, .. } => {
                let Some(joining) = self.joining.take() else {
                    return;
                };
                match commit {
                    Some(commit) => {
                        self.reviews.clear();
                        self.joined = Some(JoinedTree {
                            commit: commit.clone(),
                            target: joining.target,
                            tip: joining.tip,
                            plan: joining.plan,
                            passed: None,
                            at: event.seq,
                        });
                        for id in &joining.tasks {
                            self.task_mut(id, |t| t.state = TaskState::Joined);
                        }
                    }
                    None => self.join_failed += 1,
                }
            }
            Body::CommitApproved { approval } => {
                self.may_commit.insert(approval.task.clone(), approval.clone());
            }
            Body::CommitBegan { task, parent, tree } => {
                self.committing = Some(Committing {
                    task: task.clone(),
                    parent: parent.clone(),
                    tree: tree.clone(),
                });
            }
            Body::CommitEnded { task, made, .. } => {
                self.committing = None;
                self.may_commit.remove(task);
                if let Some(made) = made {
                    self.task_mut(task, |t| t.commits.push(made.clone()));
                }
            }
            Body::CommitSeen { task, made } => {
                self.task_mut(task, |t| t.commits.push(made.clone()));
            }
            Body::ReviewBegan { review, task, by } => self.reviews.push(TaskReview {
                review: review.clone(),
                task: task.clone(),
                by: *by,
                open: None,
            }),
            Body::ReviewEnded { review, open } => {
                for r in self.reviews.iter_mut().filter(|r| r.review == *review) {
                    r.open = Some(*open);
                }
                if self.reviews.iter().all(|r| r.open.is_some()) {
                    self.review_rounds += 1;
                }
            }
            Body::LandBegan { landing } => self.landing = Some(landing.clone()),
            Body::LandFailed { .. } => self.landing = None,
            Body::Landed { landing, .. } => {
                self.landing = None;
                self.landed = Some(landing.clone());
            }
            _ => {}
        }
    }

    /// After something that may open or change what a task stands on: which of
    /// those that run have to wait, and which may begin.
    pub(super) fn hold_back(&mut self, event: &Event) {
        let matters = matches!(
            event.body,
            Body::ObjectiveChanged { .. }
                | Body::Reworded { .. }
                | Body::Split { .. }
                | Body::ReplacedBy { .. }
                | Body::Linked { .. }
                | Body::Stood { .. }
                | Body::Ruled { .. }
                | Body::Confirmed { .. }
                | Body::Reopened { .. }
                | Body::Tripped { .. }
                | Body::TakenOver { .. }
                | Body::TargetMoved { .. }
                | Body::TargetNamed { .. }
                | Body::AreaChanged { .. }
                | Body::TaskChanged { .. }
                | Body::Approved { .. }
                | Body::Renewed { .. }
                | Body::Left { .. }
                | Body::Replaced { .. }
        );
        if !matters || self.tasks.is_empty() {
            return;
        }
        let look = Look::of(self);
        let held: Vec<(TaskId, bool)> =
            self.tasks.iter().map(|t| (t.id.clone(), look.is_held(t))).collect();
        for (id, held) in held {
            let Some(task) = self.task(&id) else { continue };
            match task.state {
                TaskState::Running if held && task.held.is_none() => {
                    self.task_mut(&id, |t| t.held = Some(event.seq));
                    self.tell_held(event, &id);
                }
                TaskState::Running if !held && task.held.is_some() => {
                    self.task_mut(&id, |t| t.held = None);
                    self.tell_goes_on(event, &id);
                }
                TaskState::Ready if !held => self.tell_ready(event, &id),
                TaskState::Running | TaskState::Ready => {}
                _ if task.held.is_some() => self.task_mut(&id, |t| t.held = None),
                _ => {}
            }
        }
    }
}
