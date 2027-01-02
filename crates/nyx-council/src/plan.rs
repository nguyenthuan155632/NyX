//! What exactly is approved, and when that ends: one revision of the whole
//! plan, by parts. Each part has in its hash all that it rests on, down to the
//! ground, and the objective. So a change below is seen above at any depth.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::canon::{FORM, hash};
use crate::council::Head;
use crate::decision::Decision;
use crate::ids::{DecisionId, Hash, PartId, TaskId};
use crate::state::{Approval, State};
use crate::task::{Task, TaskState};

/// One identifiable revision of everything that can be approved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRevision {
    pub objective: Hash,
    pub decisions: BTreeMap<DecisionId, Hash>,
    pub contracts: BTreeMap<DecisionId, Hash>,
    pub tasks: BTreeMap<TaskId, Hash>,
    /// Every command, word for word, in order.
    pub checks: Hash,
    /// What was allowed, and how much of it: not what was used.
    pub scope: Hash,
    /// The branch to land on, and if its line is still the same.
    pub target: Hash,
}

impl PlanRevision {
    /// The parts by their names.
    pub fn parts(&self) -> BTreeMap<PartId, Hash> {
        let rows = self.decisions.iter().chain(&self.contracts);
        let mut parts: BTreeMap<PartId, Hash> =
            rows.map(|(id, h)| (PartId(id.0.clone()), h.clone())).collect();
        parts.extend(self.tasks.iter().map(|(id, h)| (PartId(id.0.clone()), h.clone())));
        for (name, h) in [
            ("objective", &self.objective),
            ("checks", &self.checks),
            ("scope", &self.scope),
            ("target", &self.target),
        ] {
            parts.insert(name.into(), h.clone());
        }
        parts
    }

    /// The hash of the whole. The button and the act carry it.
    pub fn id(&self) -> Hash {
        hash(&json!({ "form": FORM, "parts": self.parts() }))
    }
}

/// The graph of what rests on what, walked once. Everything that asks if
/// something is open or changed below uses this one walk.
pub struct Look<'a> {
    state: &'a State,
    context: Value,
    decisions: BTreeMap<&'a DecisionId, &'a Decision>,
    tasks: BTreeMap<&'a TaskId, &'a Task>,
    /// Hash, and if it or anything below is open.
    seen: BTreeMap<&'a DecisionId, (Hash, bool)>,
    seen_tasks: BTreeMap<&'a TaskId, (Hash, bool)>,
}

impl<'a> Look<'a> {
    pub fn of(state: &'a State) -> Self {
        let objective = state.objective();
        let mut look = Self {
            state,
            context: json!([
                objective.map_or(0, |o| o.n),
                objective.map_or("", |o| &o.text),
                state.ground.line
            ]),
            decisions: state.decisions.iter().map(|d| (&d.id, d)).collect(),
            tasks: state.tasks.iter().map(|t| (&t.id, t)).collect(),
            seen: BTreeMap::new(),
            seen_tasks: BTreeMap::new(),
        };
        for d in &state.decisions {
            look.decision(&d.id, &mut BTreeSet::new());
        }
        for t in &state.tasks {
            look.task(&t.id, &mut BTreeSet::new());
        }
        look
    }

    // A circle is refused when it is made, and ends here all the same.
    fn decision(
        &mut self,
        id: &'a DecisionId,
        on_the_way: &mut BTreeSet<&'a DecisionId>,
    ) -> (Hash, bool) {
        if let Some(known) = self.seen.get(id) {
            return known.clone();
        }
        let Some(d) = self.decisions.get(id).copied() else {
            return (Hash::default(), false);
        };
        if !on_the_way.insert(id) {
            return (Hash::default(), false);
        }
        // What rested on it rests on what stands for it now.
        let mut moved = Vec::new();
        moved.extend(&d.replaced_by);
        moved.extend(&d.split_into);
        let through = !moved.is_empty();
        let below = if through { moved } else { d.rests_on.iter().collect() };
        let mut open = !through && !self.state.word(d).is_settled();
        let mut hashes: Vec<Hash> = Vec::new();
        for one in below {
            let (h, waits) = self.decision(one, on_the_way);
            open |= waits;
            hashes.push(h);
        }
        hashes.sort();
        hashes.dedup();
        on_the_way.remove(id);
        let words = d.now().map(|r| &r.hash);
        let own = json!([FORM, "decision", self.context, id, words, hashes]);
        let found = (hash(&own), open);
        self.seen.insert(id, found.clone());
        found
    }

    fn task(&mut self, id: &'a TaskId, on_the_way: &mut BTreeSet<&'a TaskId>) -> (Hash, bool) {
        if let Some(known) = self.seen_tasks.get(id) {
            return known.clone();
        }
        let Some(t) = self.tasks.get(id).copied() else {
            return (Hash::default(), false);
        };
        if !on_the_way.insert(id) {
            return (Hash::default(), false);
        }
        let mut open = false;
        let (mut grounds, mut needs) = (Vec::new(), Vec::new());
        for d in t.grounds() {
            let (h, waits) = self.decision(d, &mut BTreeSet::new());
            open |= waits;
            grounds.push(h);
        }
        for n in &t.needs {
            let (h, waits) = self.task(n, on_the_way);
            open |= waits;
            needs.push(h);
        }
        on_the_way.remove(id);
        grounds.sort();
        grounds.dedup();
        needs.sort();
        needs.dedup();
        let mut area = t.area.clone();
        area.sort();
        let touched = self.state.ground.touched.get(id).copied().unwrap_or(0);
        let own = json!([
            FORM,
            "task",
            self.context,
            id,
            t.title,
            t.owner,
            area,
            t.done_when,
            touched,
            grounds,
            needs
        ]);
        let found = (hash(&own), open);
        self.seen_tasks.insert(id, found.clone());
        found
    }

    /// If a decision, or anything it rests on at any depth, is open.
    pub fn is_open(&self, id: &DecisionId) -> bool {
        self.seen.get(id).is_some_and(|s| s.1)
    }

    /// The same for what a task carries out and needs.
    pub fn waits(&self, id: &TaskId) -> bool {
        self.seen_tasks.get(id).is_some_and(|s| s.1)
    }

    pub fn task_hash(&self, id: &TaskId) -> Option<&Hash> {
        self.seen_tasks.get(id).map(|s| &s.0)
    }

    /// If the latest approval has this task as it is now.
    pub fn is_approved(&self, id: &TaskId) -> bool {
        let given = self.state.approval().and_then(|a| a.parts.get(&PartId(id.0.clone())));
        given.is_some() && given == self.task_hash(id)
    }

    /// If a task that is not over may neither start nor go on: something below
    /// it is open, or it is not approved as it is now.
    pub fn is_held(&self, t: &Task) -> bool {
        !t.is_over()
            && t.state != TaskState::Dropped
            && (self.waits(&t.id) || !self.is_approved(&t.id))
    }

    /// If it is done, but for a plan that is not the approved one any more, or
    /// not checked again since.
    pub fn is_done_for_an_old_plan(&self, t: &Task) -> bool {
        t.is_over()
            && (self.waits(&t.id)
                || !self.is_approved(&t.id)
                || t.done_for.as_ref() != self.task_hash(&t.id))
    }

    fn revision(&self, head: &Head) -> PlanRevision {
        let state = self.state;
        let rows = |contracts: bool| {
            let rows = state.decisions.iter().filter(|d| d.is_contract() == contracts);
            rows.filter(|d| state.is_in_plan(d))
                .map(|d| (d.id.clone(), self.seen[&d.id].0.clone()))
                .collect()
        };
        let tasks = state.tasks.iter().filter(|t| t.state != TaskState::Dropped);
        let objective = state.objective();
        PlanRevision {
            objective: hash(&json!([
                FORM,
                "objective",
                objective.map_or(0, |o| o.n),
                objective.map_or("", |o| &o.text)
            ])),
            decisions: rows(false),
            contracts: rows(true),
            tasks: tasks.map(|t| (t.id.clone(), self.seen_tasks[&t.id].0.clone())).collect(),
            checks: hash(&json!([FORM, "checks", self.context, state.checks])),
            scope: self.scope(head),
            target: hash(&json!([FORM, "target", state.ground.target, state.ground.line])),
        }
    }

    fn scope(&self, head: &Head) -> Hash {
        let state = self.state;
        let start = head.start.as_deref();
        let seats: Vec<Value> = state
            .seats
            .iter()
            .filter(|s| s.is_member())
            .map(|s| json!([s.id, s.agent, s.who()]))
            .collect();
        hash(&json!([
            FORM,
            "scope",
            self.context,
            start.map(|s| (&s.repository, s.shared, s.phone_may_land)),
            state.policy,
            state.budget,
            seats,
            (head.wakes.allowed, head.wakes.limit, &head.wakes.seats, &head.wakes.new),
            state.commits_for_seats,
        ]))
    }
}

/// How the approval stands to what is in force now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub now: PlanRevision,
    pub id: Hash,
    /// The number that people see.
    pub n: u32,
    /// None: nothing was ever approved.
    pub approval: Option<Approval>,
    /// Another content than what was approved, or not approved at all.
    pub changed: Vec<PartId>,
    /// The same content, but something under it is open.
    pub waits: Vec<PartId>,
    pub held: Vec<TaskId>,
}

impl Standing {
    pub fn of(head: &Head, state: &State) -> Self {
        let look = Look::of(state);
        let now = look.revision(head);
        let id = now.id();
        let approval = state.approval().cloned();
        let last = approval.as_ref();
        let (mut changed, mut waits) = (Vec::new(), Vec::new());
        if let Some(last) = last {
            let parts = now.parts();
            let names: BTreeSet<&PartId> = parts.keys().chain(last.parts.keys()).collect();
            changed = names
                .into_iter()
                .filter(|p| parts.get(*p) != last.parts.get(*p))
                .cloned()
                .collect();
            let rows = state.decisions.iter().filter(|d| state.is_in_plan(d));
            let rows = rows.filter(|d| look.is_open(&d.id)).map(|d| PartId(d.id.0.clone()));
            let tasks = state.tasks.iter().filter(|t| t.state != TaskState::Dropped);
            let tasks = tasks.filter(|t| look.waits(&t.id)).map(|t| PartId(t.id.0.clone()));
            waits = rows.chain(tasks).filter(|p| !changed.contains(p)).collect();
            waits.sort();
        }
        let others: BTreeSet<&Hash> = state.approvals.iter().map(|a| &a.plan).collect();
        let n = match last {
            Some(last) if last.plan == id => last.n,
            _ => others.len() as u32 + 1,
        };
        let held = state.tasks.iter().filter(|t| look.is_held(t)).map(|t| t.id.clone()).collect();
        Self { now, id, n, approval, changed, waits, held }
    }

    /// If everything that is in force is approved, and nothing waits.
    pub fn is_valid(&self) -> bool {
        self.approval.is_some() && self.changed.is_empty() && self.waits.is_empty()
    }

    /// If a part has the content that was approved, and nothing below is open.
    pub fn is_good(&self, part: &str) -> bool {
        self.approval.as_ref().is_some_and(|a| a.parts.contains_key(&part.into()))
            && ![&self.changed, &self.waits].iter().any(|l| l.iter().any(|p| p.as_str() == part))
    }

    /// `plan 3 · 7be2`.
    pub fn name(&self) -> String {
        format!("plan {} · {}", self.n, self.id.short(4))
    }
}

/// All that `ids` rest on, and themselves.
pub fn above<'a>(
    state: &'a State,
    ids: impl IntoIterator<Item = &'a DecisionId>,
) -> BTreeSet<&'a DecisionId> {
    let mut out = BTreeSet::new();
    let mut next: Vec<&DecisionId> = ids.into_iter().collect();
    while let Some(id) = next.pop() {
        if let Some(d) = state.decision(id)
            && out.insert(&d.id)
        {
            next.extend(d.rests_on.iter().chain(&d.replaced_by).chain(&d.split_into));
        }
    }
    out
}

/// All that rests on `id`, at any depth, from below to above as they were made.
pub fn below(state: &State, id: &DecisionId) -> Vec<DecisionId> {
    let mut out = BTreeSet::from([id]);
    loop {
        let more: Vec<&DecisionId> = state
            .decisions
            .iter()
            .filter(|d| !out.contains(&d.id))
            .filter(|d| {
                let mut on = d.rests_on.iter().chain(&d.replaced_by).chain(&d.split_into);
                on.any(|o| out.contains(o))
            })
            .map(|d| &d.id)
            .collect();
        if more.is_empty() {
            break;
        }
        out.extend(more);
    }
    let rest = state.decisions.iter().map(|d| &d.id).filter(|d| *d != id && out.contains(d));
    rest.cloned().collect()
}

/// What is left out of an approval together with `named`: all that rests on
/// it. Points that are put off, and what rests on them, always are.
pub fn left_out(state: &State, named: &BTreeSet<PartId>) -> BTreeSet<PartId> {
    let mut out: BTreeSet<String> = named.iter().map(|p| p.0.clone()).collect();
    out.extend(state.decisions.iter().filter(|d| d.later).map(|d| d.id.0.clone()));
    loop {
        let before = out.len();
        let rows = state.decisions.iter().filter(|d| d.rests_on.iter().any(|o| out.contains(&o.0)));
        let rows: Vec<String> = rows.map(|d| d.id.0.clone()).collect();
        out.extend(rows);
        let tasks = state.tasks.iter().filter(|t| {
            t.grounds().any(|o| out.contains(&o.0)) || t.needs.iter().any(|o| out.contains(&o.0))
        });
        let tasks: Vec<String> = tasks.map(|t| t.id.0.clone()).collect();
        out.extend(tasks);
        if out.len() == before {
            return out.into_iter().map(PartId).collect();
        }
    }
}

/// Tasks that a changed file of the repository is about: by their area, the
/// files of their contracts, and lines that what they carry out speaks of.
pub fn tasks_in(state: &State, files: &[String]) -> Vec<TaskId> {
    let hit = |path: &str| files.iter().any(|f| crate::task::touches(path, f));
    let named = |id: &DecisionId| {
        let Some(d) = state.decision(id) else {
            return false;
        };
        let claims = d.claims.values().flatten().filter_map(|c| state.claim(c.as_str()));
        let cited = claims.flat_map(|(_, c)| &c.evidence);
        let stances = d.stances.iter().flat_map(|s| &s.because);
        let ev = state.evidence.iter().filter(|e| !e.private && e.about.contains(id));
        d.files().any(hit)
            || cited.chain(stances).filter_map(|r| r.file()).any(hit)
            || ev.filter(|e| e.from == crate::evidence::Source::File).any(|e| hit(&e.title))
    };
    state
        .tasks
        .iter()
        .filter(|t| t.area.iter().any(|a| hit(a)) || t.grounds().any(named))
        .map(|t| t.id.clone())
        .collect()
}
