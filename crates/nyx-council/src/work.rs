//! The same for the work: who stands in whose way, who looks at what, whose
//! fault it is, and why a line is as it is.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::decision::Decision;
use crate::envelope::{Answer, Asked};
use crate::ids::{DecisionId, SeatId, TaskId, TurnId};
use crate::moves::{TurningPoint, turning_points};
use crate::plan::above;
use crate::seat::Sure;
use crate::state::State;
use crate::task::{Task, TaskState, covers, touches};

/// Two tasks of different seats in the same files, with no order between them.
pub fn overlaps(state: &State) -> Vec<(TaskId, TaskId, String)> {
    let open: Vec<&Task> =
        state.tasks.iter().filter(|t| !t.is_over() && t.state != TaskState::Dropped).collect();
    let mut out = Vec::new();
    for (i, one) in open.iter().enumerate() {
        for other in &open[i + 1..] {
            if one.owner == other.owner && one.owner.is_some()
                || needs(state, one, other)
                || needs(state, other, one)
            {
                continue;
            }
            let same = one.area.iter().find(|a| other.area.iter().any(|b| touches(a, b)));
            if let Some(path) = same {
                out.push((one.id.clone(), other.id.clone(), path.clone()));
            }
        }
    }
    out
}

fn needs(state: &State, one: &Task, other: &Task) -> bool {
    let (mut next, mut seen) = (vec![&one.id], BTreeSet::new());
    while let Some(id) = next.pop() {
        if *id == other.id {
            return true;
        }
        if seen.insert(id) {
            next.extend(state.task(id).into_iter().flat_map(|t| &t.needs));
        }
    }
    false
}

/// Contracts in whose files something was changed. If they were not reopened
/// it is the most common way in which work in two places goes wrong.
pub fn contracts_in(state: &State, files: &[String]) -> Vec<DecisionId> {
    let rows = state.decisions.iter().filter(|d| d.is_contract() && state.is_in_plan(d));
    rows.filter(|d| d.files().any(|f| files.iter().any(|c| touches(f, c))))
        .map(|d| d.id.clone())
        .collect()
}

/// Decisions that nothing carries out, and tasks that carry out nothing.
pub fn loose_ends(state: &State) -> (Vec<DecisionId>, Vec<TaskId>) {
    let tasks: Vec<&Task> = state.tasks.iter().filter(|t| t.state != TaskState::Dropped).collect();
    let used = above(state, tasks.iter().flat_map(|t| t.grounds()));
    let rows = state.decisions.iter().filter(|d| state.is_in_plan(d) && !used.contains(&d.id));
    let free = tasks.iter().filter(|t| t.grounds().next().is_none());
    (rows.map(|d| d.id.clone()).collect(), free.map(|t| t.id.clone()).collect())
}

/// In which order the branches are merged: who provides what another one uses
/// comes first.
pub fn join_order(state: &State) -> Vec<SeatId> {
    let tasks: Vec<&Task> = state.tasks.iter().filter(|t| t.owner.is_some()).collect();
    let provides = |t: &Task, c: &DecisionId| {
        state.decision(c).is_some_and(|c| c.files().any(|f| covers(&t.area, f)))
    };
    let before = |one: SeatId, other: SeatId| {
        let of = |seat| tasks.iter().filter(move |t| t.owner == Some(seat));
        of(one).any(|p| {
            of(other).any(|u| {
                u.needs.contains(&p.id)
                    || u.contracts.iter().any(|c| provides(p, c) && !provides(u, c))
            })
        })
    };
    let mut left: Vec<SeatId> = state.seats.iter().map(|s| s.id).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        // Where each needs the other, the letter decides.
        let free = left.iter().position(|s| !left.iter().any(|o| o != s && before(*o, *s)));
        out.push(left.remove(free.unwrap_or(0)));
    }
    out
}

/// Who reviews which task: another one than its owner, and everyone about as
/// much.
pub fn reviewers(state: &State) -> Vec<(TaskId, SeatId)> {
    let here = |s: &&crate::seat::Seat| s.is_present() && s.sure != Sure::Typed;
    let seats: Vec<SeatId> = state.seats.iter().filter(here).map(|s| s.id).collect();
    let mut load: BTreeMap<SeatId, usize> = seats.iter().map(|s| (*s, 0)).collect();
    let mut out = Vec::new();
    for t in state.tasks.iter().filter(|t| t.state == TaskState::Joined && !t.files.is_empty()) {
        let other = seats.iter().filter(|s| t.owner != Some(**s)).min_by_key(|s| (load[*s], **s));
        if let Some(seat) = other {
            *load.entry(*seat).or_default() += 1;
            out.push((t.id.clone(), *seat));
        }
    }
    out
}

/// Whose work made the checks of the joined tree fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Of(Vec<TaskId>),
    /// Each says, without the others, whose it is.
    Asked,
    /// They do not agree. The person says it.
    Unclear,
}

/// None: no checks failed on what was joined last.
pub fn fault(state: &State) -> Option<Fault> {
    let joined = state.joined.as_ref().filter(|j| j.passed == Some(false))?;
    let run = state.evidence.iter().rev().filter_map(|e| e.checks.as_ref());
    let files = run.into_iter().find(|r| r.commit == joined.commit).map_or(&[][..], |r| &r.files);
    let mut tasks = state.tasks.iter().filter(|t| t.state == TaskState::Joined);
    let of = |t: &&Task| files.iter().any(|f| covers(&t.area, f));
    let at: Vec<TaskId> = tasks.clone().filter(of).map(|t| t.id.clone()).collect();
    if !at.is_empty() {
        return Some(Fault::Of(at));
    }
    let first = tasks.next()?;
    if tasks.clone().all(|t| t.owner == first.owner) {
        let last = tasks.next_back().unwrap_or(first);
        return Some(Fault::Of(vec![last.id.clone()]));
    }
    let said = state.envelopes.iter().rev().find(|e| e.asks == Asked::Whose);
    let Some(said) = said.filter(|e| e.at > joined.at && e.is_open()) else {
        return Some(Fault::Asked);
    };
    let mut named: Vec<&TaskId> = Vec::new();
    for answer in said.answers.values() {
        if let Answer::Whose { task, .. } = answer {
            named.push(task);
        }
    }
    named.dedup();
    Some(match named[..] {
        [one] => Fault::Of(vec![one.clone()]),
        _ => Fault::Unclear,
    })
}

/// From a commit back to the first idea.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WhyLine {
    pub task: TaskId,
    pub owner: Option<SeatId>,
    pub decisions: Vec<DecisionId>,
    pub turning_points: Vec<TurningPoint>,
    pub claims: Vec<crate::ids::ClaimId>,
    pub turns: Vec<TurnId>,
}

/// Found by the commit, or after a rebase by its patch id.
pub fn why(state: &State, commit: &str, patch: &str) -> Option<WhyLine> {
    let made = |t: &&Task| {
        t.commits
            .iter()
            .any(|m| m.commit.as_str() == commit || (!patch.is_empty() && m.patch == patch))
    };
    let t = state.tasks.iter().find(made)?;
    let rows: Vec<&Decision> = t.grounds().filter_map(|d| state.decision(d)).collect();
    Some(WhyLine {
        task: t.id.clone(),
        owner: t.owner,
        decisions: rows.iter().map(|d| d.id.clone()).collect(),
        turning_points: rows.iter().flat_map(|d| turning_points(state, &d.id)).collect(),
        claims: rows.iter().flat_map(|d| d.claims.values().flatten().cloned()).collect(),
        turns: rows.iter().filter_map(|d| d.turn.clone()).collect(),
    })
}
