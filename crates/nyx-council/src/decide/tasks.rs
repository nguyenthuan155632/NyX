//! Tasks: who does what, where, and when it may begin.

use serde_json::json;

use crate::actor::Actor;
use crate::decide::{Done, Work};
use crate::event::Body;
use crate::guard;
use crate::ids::{SeatId, TaskId};
use crate::limits::{MAX_LIST, MAX_SHORT};
use crate::refusal::{Code, Refusal, no};
use crate::task::{Task, TaskState, covers, touches};

/// Files that one task can change.
const MAX_FILES: usize = 2000;

impl Work<'_> {
    fn is_member(&self, seat: SeatId) -> Done {
        if self.s().seat(seat).is_some_and(|s| s.is_member()) {
            return Ok(());
        }
        no(Code::WrongUse, "Nobody sits where this is given to.")
    }

    fn check_area(area: &[String]) -> Done {
        if area.len() > MAX_LIST {
            return no(Code::TooLarge, "These are too many paths. Name the folder above them.");
        }
        area.iter().try_for_each(|a| guard::path(a))
    }

    pub fn add_task(&mut self, mut task: Task) -> Done {
        if !self.is_person() && self.s().is_sealed() {
            return no(Code::Sealed, "You think alone now. Put it into your proposal.");
        }
        guard::title(&task.title)?;
        Self::check_area(&task.area)?;
        let lists =
            [task.carries_out.len(), task.contracts.len(), task.needs.len(), task.done_when.len()];
        if lists.iter().any(|n| *n > MAX_LIST) {
            return no(Code::TooLarge, "This task has too many lines.");
        }
        task.done_when
            .iter()
            .try_for_each(|d| guard::text("sign that it is done", d, MAX_SHORT))?;
        for d in &task.carries_out {
            self.decision(d)?;
        }
        for c in &task.contracts {
            if !self.decision(c)?.is_contract() {
                return no(
                    Code::WrongUse,
                    format!("{c} is no contract. Name it in `carries_out`."),
                );
            }
        }
        for t in &task.needs {
            self.task(t)?;
        }
        if let Some(owner) = task.owner {
            self.is_member(owner)?;
        }
        let task = Task {
            id: TaskId(format!("t{}", self.now.counts.tasks + 1)),
            title: task.title,
            owner: task.owner,
            carries_out: task.carries_out,
            needs: task.needs,
            area: std::mem::take(&mut task.area),
            contracts: task.contracts,
            done_when: task.done_when,
            state: if task.owner.is_some() { TaskState::Ready } else { TaskState::Open },
            ..Task::default()
        };
        self.emit(Body::TaskAdded { task });
        Ok(())
    }

    /// An agent may ask for other paths of its own task. It is another task
    /// then, so the person approves it again.
    pub fn area(&mut self, id: TaskId, area: Option<Vec<String>>, owner: Option<SeatId>) -> Done {
        let t = self.task(&id)?;
        if matches!(t.state, TaskState::Joined | TaskState::Dropped) {
            return no(Code::WrongUse, "This task is over.");
        }
        if let Actor::Seat(s) = &self.who {
            if t.owner != Some(s.seat) {
                return no(Code::NotAllowed, "That is the task of someone else.");
            }
            if owner.is_some_and(|o| o != s.seat) {
                return no(Code::NeedsPerson, "Only the person gives a task to someone else.");
            }
        }
        let owner = owner.filter(|o| t.owner != Some(*o));
        let area = area.filter(|a| t.area != *a);
        if area.is_none() && owner.is_none() {
            return no(Code::WrongUse, "It is so already.");
        }
        if let Some(area) = &area {
            Self::check_area(area)?;
        }
        if let Some(owner) = owner {
            self.is_member(owner)?;
        }
        self.emit(Body::AreaChanged { task: id, area, owner });
        Ok(())
    }

    fn own(&self, id: &TaskId) -> Result<&Task, Refusal> {
        let seat = self.seat()?;
        let t = self.task(id)?;
        if t.owner.is_some_and(|o| o != seat) {
            return no(Code::NotAllowed, "That is the task of someone else.");
        }
        Ok(t)
    }

    /// Nothing below it is open, and it is approved as it is now.
    fn is_free(&self, t: &Task) -> Done {
        let look = self.look();
        if look.waits(&t.id) {
            let open: Vec<_> = crate::joinable::open_below(self.s(), &look, t);
            return Err(Refusal::new(
                Code::Held,
                format!("{} waits: something it stands on is open.", t.id),
            )
            .now(json!({ "open": open })));
        }
        if !look.is_approved(&t.id) {
            return no(
                Code::Held,
                format!("{} is not approved as it is now. The person is asked.", t.id),
            );
        }
        Ok(())
    }

    /// Begins a task. One that nobody has is only taken by this: with another
    /// owner it is another task, and is approved first.
    pub fn take(&mut self, id: TaskId) -> Done {
        let seat = self.seat()?;
        let t = self.own(&id)?.clone();
        match t.state {
            TaskState::Open => {
                self.emit(Body::AreaChanged { task: id, area: None, owner: Some(seat) });
                return Ok(());
            }
            TaskState::Ready => {}
            TaskState::Running => return no(Code::WrongUse, "You have it already."),
            TaskState::Joined if self.s().is_to_repair(&id) => {}
            _ => return no(Code::WrongUse, "This task is over."),
        }
        self.is_free(&t)?;
        if !self.standing().is_good("scope") {
            return no(
                Code::Held,
                "What was allowed has changed, so no new task begins before the person approves it.",
            );
        }
        let waits = t.needs.iter().filter(|n| {
            !self.s().task(n).is_some_and(|n| n.is_over() || n.state == TaskState::Dropped)
        });
        let waits: Vec<&TaskId> = waits.collect();
        if !waits.is_empty() {
            let waits = json!({ "needs": waits });
            return Err(Refusal::new(
                Code::Held,
                format!("{id} needs a task that is not done yet."),
            )
            .now(waits));
        }
        let meets = self.s().tasks.iter().find(|o| {
            o.state == TaskState::Running
                && o.id != id
                && o.owner != Some(seat)
                && o.area.iter().any(|a| t.area.iter().any(|b| touches(a, b)))
        });
        if let Some(other) = meets {
            return no(
                Code::Held,
                format!("{} is at work in the same files. Wait until it is done.", other.id),
            );
        }
        self.emit(Body::TaskChanged {
            task: id,
            state: TaskState::Running,
            now: String::new(),
            done_for: None,
            files: Vec::new(),
        });
        Ok(())
    }

    pub fn progress(&mut self, id: TaskId, text: String) -> Done {
        guard::text("text", &text, MAX_SHORT)?;
        if self.own(&id)?.state != TaskState::Running {
            return no(Code::WrongUse, format!("You have not begun it. Use `task take {id}`."));
        }
        self.emit(Body::TaskChanged {
            task: id,
            state: TaskState::Running,
            now: text,
            done_for: None,
            files: Vec::new(),
        });
        Ok(())
    }

    /// It is done for the plan as it is now. Of another plan it is not joined,
    /// before it was said once more.
    pub fn task_done(&mut self, id: TaskId, files: Vec<String>) -> Done {
        if files.len() > MAX_FILES {
            return no(Code::TooLarge, format!("A task names at most {MAX_FILES} files."));
        }
        files.iter().try_for_each(|f| guard::path(f))?;
        let t = self.own(&id)?.clone();
        let old = self.look().is_done_for_an_old_plan(&t);
        match t.state {
            TaskState::Running => {}
            TaskState::Done | TaskState::Joined if old => {}
            TaskState::Joined if self.s().is_to_repair(&id) => {}
            TaskState::Done | TaskState::Joined => {
                return no(Code::WrongUse, "It is done already.");
            }
            _ => {
                return no(Code::WrongUse, format!("You have not begun it. Use `task take {id}`."));
            }
        }
        self.is_free(&t)?;
        let done_for = self.look().task_hash(&id).cloned();
        self.emit(Body::TaskChanged {
            task: id,
            state: TaskState::Done,
            now: String::new(),
            done_for,
            files,
        });
        Ok(())
    }

    pub fn drop_task(&mut self, id: TaskId) -> Done {
        if matches!(self.task(&id)?.state, TaskState::Joined | TaskState::Dropped) {
            return no(Code::WrongUse, "This task is over.");
        }
        self.emit(Body::TaskChanged {
            task: id,
            state: TaskState::Dropped,
            now: String::new(),
            done_for: None,
            files: Vec::new(),
        });
        Ok(())
    }

    /// Changed files outside the area of a task, as Git tells. Said once.
    pub fn stray(&mut self, id: TaskId, mut files: Vec<String>) -> Done {
        let t = self.task(&id)?;
        files.retain(|f| !covers(&t.area, f));
        files.sort();
        files.dedup();
        files.truncate(MAX_FILES);
        if t.strayed != files {
            self.emit(Body::Strayed { task: id, files });
        }
        Ok(())
    }
}
