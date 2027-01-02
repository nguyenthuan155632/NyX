//! What the plan allows outside: joining, landing, and what goes on by rule.

use std::fmt;

use serde_json::{Value, json};

use crate::council::Head;
use crate::ids::{DecisionId, PartId};
use crate::plan::{Look, Standing, above};
use crate::state::State;
use crate::task::{Task, TaskState, covers};
use crate::word::Word;

/// Why nothing is joined, and about what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotReady {
    say: &'static str,
    pub parts: Vec<PartId>,
}

impl fmt::Display for NotReady {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.say)
    }
}

impl NotReady {
    pub fn json(&self) -> Value {
        json!({ "parts": self.parts })
    }
}

/// The tasks that belong into the joined tree: those the last approval has.
pub fn joined(state: &State) -> Vec<&Task> {
    let Some(approval) = state.approval() else {
        return Vec::new();
    };
    let tasks = state.tasks.iter().filter(|t| t.state != TaskState::Dropped);
    tasks.filter(|t| approval.parts.contains_key(&t.id.as_str().into())).collect()
}

/// If all that is joined is done, committed and approved as it is at this
/// moment, with the checks, the scope and the branch to land on.
pub fn may_join(head: &Head, state: &State) -> Result<(), NotReady> {
    let not = |say, parts| Err(NotReady { say, parts });
    let standing = Standing::of(head, state);
    if standing.approval.is_none() {
        return not("Nothing is approved yet.", Vec::new());
    }
    let whole = ["objective", "checks", "scope", "target"];
    let changed: Vec<PartId> =
        standing.changed.iter().filter(|p| whole.contains(&p.as_str())).cloned().collect();
    if !changed.is_empty() {
        return not(
            "Something has changed since the plan was approved. It is approved again first.",
            changed,
        );
    }
    let tasks = joined(state);
    if tasks.is_empty() {
        return not("The approved plan has no tasks.", Vec::new());
    }
    let named = |tasks: Vec<&Task>| tasks.iter().map(|t| PartId(t.id.0.clone())).collect();
    let open: Vec<&Task> = tasks.iter().copied().filter(|t| !t.is_over()).collect();
    if !open.is_empty() {
        return not("Not all tasks are done.", named(open));
    }
    let look = Look::of(state);
    let old: Vec<&Task> =
        tasks.iter().copied().filter(|t| look.is_done_for_an_old_plan(t)).collect();
    if !old.is_empty() {
        return not(
            "Some tasks are done for the old plan. They are looked at again first.",
            named(old),
        );
    }
    let loose: Vec<&Task> = tasks.into_iter().filter(|t| !t.is_committed()).collect();
    if !loose.is_empty() {
        return not("The work of some tasks is in no commit yet.", named(loose));
    }
    Ok(())
}

/// What is open below a task, at any depth.
pub fn open_below(state: &State, look: &Look<'_>, task: &Task) -> Vec<DecisionId> {
    let mut next = vec![task];
    let mut seen = vec![&task.id];
    let mut grounds = Vec::new();
    while let Some(t) = next.pop() {
        grounds.extend(t.grounds());
        for n in t.needs.iter().filter_map(|n| state.task(n)) {
            if !seen.contains(&&n.id) {
                seen.push(&n.id);
                next.push(n);
            }
        }
    }
    let below = above(state, grounds);
    let open = state.decisions.iter().filter(|d| below.contains(&d.id) && look.is_open(&d.id));
    // Only what is open by itself: the rest waits for that.
    open.filter(|d| !state.word(d).is_settled()).map(|d| d.id.clone()).collect()
}

/// If nothing but contracts has changed since the approval, all of them signed
/// by all and in files that were in the approved work: then an approval can go
/// on by rule. With the old wordings back in place the plan has to be the
/// approved one, part by part.
pub fn only_contracts(head: &Head, state: &State, standing: &Standing) -> bool {
    let Some(approval) = &standing.approval else {
        return false;
    };
    if !standing.waits.is_empty()
        || !standing.changed.iter().any(|p| approval.parts.contains_key(p))
    {
        return false;
    }
    let mut before = state.clone();
    for d in before.decisions.iter_mut().filter(|d| d.is_contract()) {
        let new = d.revisions.iter().filter(|r| r.at > approval.at).count();
        if new == 0 {
            continue;
        }
        if new == d.revisions.len() {
            return false;
        }
        if d.ruling.is_some() || !matches!(state.word(d), Word::Agreed { .. }) {
            return false;
        }
        let now: Vec<String> = d.files().map(str::to_owned).collect();
        d.revisions.truncate(d.revisions.len() - new);
        let old: Vec<String> = d.files().map(str::to_owned).collect();
        let inside = |file: &String| {
            old.contains(file) || joined(state).iter().any(|t| covers(&t.area, file))
        };
        if !now.iter().all(inside) {
            return false;
        }
    }
    let parts = Standing::of(head, &before).now.parts();
    approval.parts.iter().all(|(name, hash)| parts.get(name) == Some(hash))
}
