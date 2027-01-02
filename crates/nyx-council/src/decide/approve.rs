//! What only the person decides, and where Git stands.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::act::Rev;
use crate::decide::{Done, Work, in_force};
use crate::decision::Decision;
use crate::event::Body;
use crate::guard;
use crate::ids::{Commit, DecisionId, Hash, MemId, PartId};
use crate::limits::{MAX_LIST, MAX_SHORT};
use crate::plan::left_out;
use crate::refusal::{Code, Refusal, no};
use crate::state::Approval;
use crate::task::Check;

impl Work<'_> {
    /// The person has to have the wording in view that it decides on.
    fn ruled_on(&self, id: &DecisionId, rev: &Rev) -> Result<Hash, Refusal> {
        let d = self.decision(id)?;
        if d.replaced_by.is_some() || !d.split_into.is_empty() {
            return no(Code::WrongUse, "Something else stands for this point now.");
        }
        match self.meant(id, rev) {
            Err(r) if r.code == Code::StaleRevision => {
                let say = format!("{id} has another wording now. Look at it first.");
                Err(Refusal::new(Code::Stale, say).now(in_force(d)))
            }
            other => other,
        }
    }

    pub fn rule(&mut self, id: DecisionId, rev: &Rev, yes: bool, why: Option<String>) -> Done {
        guard::short("reason", why.as_deref().unwrap_or(""), MAX_SHORT)?;
        let wordless = self.decision(&id)?.now().is_none();
        let revision = if wordless && !yes { Hash::default() } else { self.ruled_on(&id, rev)? };
        let why = why.filter(|w| !w.trim().is_empty());
        self.emit(Body::Ruled { decision: id, revision, yes, later: false, why });
        Ok(())
    }

    pub fn later(&mut self, id: DecisionId) -> Done {
        let d = self.decision(&id)?;
        if d.later {
            return no(Code::WrongUse, "It is put off already.");
        }
        let revision = d.now().map(|r| r.hash.clone()).unwrap_or_default();
        self.emit(Body::Ruled { decision: id, revision, yes: false, later: true, why: None });
        Ok(())
    }

    /// It holds as it is, though something under it changed. What only the
    /// agents had agreed becomes a decision of the person by this.
    pub fn confirm(&mut self, id: DecisionId, rev: &Rev) -> Done {
        let revision = self.ruled_on(&id, rev)?;
        let d = self.decision(&id)?;
        let own = d.confirm.as_ref().is_some_and(|c| c.person);
        if own || d.shaken.is_some() {
            self.emit(Body::Confirmed { decision: id, revision });
        } else if d.confirm.is_some() {
            self.emit(Body::Ruled { decision: id, revision, yes: true, later: false, why: None });
        } else {
            return no(Code::WrongUse, "There is nothing to confirm here.");
        }
        Ok(())
    }

    /// The person approves one revision of the whole plan, or a part of it. It
    /// is compared with what is in force at this moment.
    pub fn approve(&mut self, plan: &Hash, without: &BTreeSet<PartId>) -> Done {
        let standing = self.standing();
        let parts = standing.now.parts();
        if *plan != standing.id {
            let seen = self.s().approvals.iter().find(|a| a.plan == *plan);
            let differ: Vec<PartId> = match seen {
                Some(a) => differ(&a.parts, &parts),
                None => standing.changed.clone(),
            };
            return Err(Refusal::new(
                Code::Stale,
                "The plan is another one now, so nothing was approved. Look at what changed.",
            )
            .now(json!({ "plan": standing.id, "n": standing.n, "changed": differ })));
        }
        if let Some(part) = without.iter().find(|p| {
            self.s().decision(&p.as_str().into()).is_none()
                && self.s().task(&p.as_str().into()).is_none()
        }) {
            return no(Code::Unknown, format!("{part} is no point and no task of the plan."));
        }
        let out = left_out(self.s(), without);
        let approved: BTreeMap<PartId, Hash> =
            parts.into_iter().filter(|(p, _)| !out.contains(p)).collect();
        let rows = self.s().decisions.iter().any(|d| approved.contains_key(&d.id.as_str().into()));
        let tasks = self.s().tasks.iter().any(|t| approved.contains_key(&t.id.as_str().into()));
        if !rows && !tasks {
            return no(Code::WrongUse, "There is nothing in this plan to approve.");
        }
        let look = self.look();
        let open: Vec<&DecisionId> = self
            .s()
            .decisions
            .iter()
            .filter(|d| approved.contains_key(&d.id.as_str().into()) && look.is_open(&d.id))
            .map(|d| &d.id)
            .collect();
        if !open.is_empty() {
            let open = json!({ "open": open });
            return Err(Refusal::new(
                Code::Held,
                "Some points are not settled. Decide them, put them off, or leave them out.",
            )
            .now(open));
        }
        if let Some(a) = standing.approval.as_ref().filter(|a| a.parts == approved) {
            return Err(already(a));
        }
        self.emit(Body::Approved { plan: standing.id, n: standing.n, parts: approved });
        Ok(())
    }

    pub fn standing(&self) -> crate::plan::Standing {
        crate::plan::Standing::of(&self.now, self.s())
    }

    pub fn look(&self) -> crate::plan::Look<'_> {
        crate::plan::Look::of(self.s())
    }

    pub fn set_checks(&mut self, checks: Vec<Check>) -> Done {
        if checks.len() > MAX_LIST {
            return no(Code::TooLarge, "These are too many checks.");
        }
        checks.iter().try_for_each(guard::check)?;
        if self.s().checks == checks {
            return no(Code::WrongUse, "These are the checks already.");
        }
        self.emit(Body::ChecksSet { checks });
        Ok(())
    }

    /// The branch to land on, by its full name.
    pub fn name_target(
        &mut self,
        name: String,
        tip: Commit,
        contains_base: bool,
        files: Vec<String>,
    ) -> Done {
        let short = name.strip_prefix("refs/heads/").unwrap_or("");
        if guard::path(short).is_err() || tip.as_str().is_empty() {
            return no(Code::WrongUse, "Name a branch in full, as in `refs/heads/main`.");
        }
        if self.s().ground.target == name {
            return no(Code::WrongUse, "That is the branch to land on already.");
        }
        self.emit(Body::TargetNamed { name, tip, contains_base, files });
        Ok(())
    }

    pub fn target_moved(
        &mut self,
        tip: Commit,
        files: Vec<String>,
        rewritten: bool,
        base: Option<Commit>,
    ) -> Done {
        let same_base = base.as_ref().is_none_or(|b| *b == self.s().ground.base);
        if self.s().ground.tip == tip && !rewritten && same_base {
            return Ok(());
        }
        self.emit(Body::TargetMoved { tip, files, rewritten, base });
        Ok(())
    }

    /// Which records of the memory an agent was given. If it may have them is
    /// asked before they are searched ([`crate::memory::may_recall`]).
    pub fn recall(&mut self, records: Vec<MemId>) -> Done {
        if self.s().is_sealed() {
            return no(Code::Sealed, "You think alone now. What was decided before comes later.");
        }
        if !records.is_empty() {
            self.emit(Body::Recalled { records });
        }
        Ok(())
    }

    /// If a contract was settled by all of them inside what is approved, the
    /// approval goes on by rule, where the person chose that.
    pub fn renew(&mut self) -> bool {
        if !self.s().policy.is_free() || self.now.paused {
            return false;
        }
        let standing = self.standing();
        if standing.changed.is_empty()
            || !crate::joinable::only_contracts(&self.now, self.s(), &standing)
        {
            return false;
        }
        let Some(before) = &standing.approval else {
            return false;
        };
        // What was left out stays out.
        let parts = standing.now.parts();
        let parts = parts.into_iter().filter(|(p, _)| before.parts.contains_key(p)).collect();
        self.by_rule(Body::Renewed {
            plan: standing.id,
            n: standing.n,
            parts,
            rule: "a contract inside the scope, signed by all".to_owned(),
        });
        true
    }

    /// Everything that a join and a landing need an approval of, as it is now.
    pub fn is_ready(&self) -> Done {
        crate::joinable::may_join(&self.now, self.s()).map_err(|why| {
            let say = why.to_string();
            Refusal::new(Code::Held, say).now(why.json())
        })
    }

    pub fn is_in_force(&self, d: &Decision) -> bool {
        self.standing().is_good(d.id.as_str())
    }
}

fn differ(one: &BTreeMap<PartId, Hash>, other: &BTreeMap<PartId, Hash>) -> Vec<PartId> {
    let names: BTreeSet<&PartId> = one.keys().chain(other.keys()).collect();
    names.into_iter().filter(|p| one.get(*p) != other.get(*p)).cloned().collect()
}

fn already(a: &Approval) -> Refusal {
    let place = a.by.as_person().map_or("by rule", |p| p.place());
    Refusal::new(Code::Stale, format!("Plan {} is approved already, {place}.", a.n)).now(
        json!({ "plan": a.plan, "n": a.n, "approved": { "by": a.by, "at": a.time, "seq": a.at } }),
    )
}
