//! Branches of the discussion, and what is taken over from one.

use std::collections::BTreeSet;

use crate::branch::{Branch, BranchState, Who};
use crate::decide::{Done, Work};
use crate::decision::Wording;
use crate::event::Body;
use crate::guard;
use crate::ids::{BranchId, DecisionId, Seq};
use crate::inbox::CancelWhy;
use crate::limits::{MAX_AT_WORK, MAX_BRANCHES, MAX_DEPTH, MAX_LIST, MAX_SHORT};
use crate::plan::above;
use crate::refs::Ref;
use crate::refusal::{Code, Refusal, no};
use crate::state::State;

impl Work<'_> {
    fn branch_of(&self, id: &BranchId) -> Result<&Branch, Refusal> {
        let found = self.now.branch(id);
        found.ok_or_else(|| Refusal::new(Code::WrongBranch, "There is no such branch."))
    }

    fn at_work(&self) -> usize {
        self.now.branches.iter().filter(|b| !b.id.is_main() && b.is_open()).count()
    }

    pub fn fork(
        &mut self,
        name: String,
        parent: BranchId,
        at: Option<Seq>,
        from: Option<Ref>,
        who: Who,
    ) -> Done {
        guard::text("name", &name, MAX_SHORT)?;
        self.branch_of(&parent)?;
        let now = self.now.seq;
        let at = at.unwrap_or(now).min(now);
        if at == 0 {
            return no(Code::WrongUse, "There is nothing before that moment.");
        }
        if at < now && !self.now.log.is_whole() {
            return no(Code::Busy, "The beginning of this Council is not read yet.");
        }
        // An agent cannot be put back to how it was.
        let went_on = self.now.log.events().any(|e| e.seq > at && e.branch == parent);
        if who != Who::NewSessions && went_on {
            return no(
                Code::WrongUse,
                "From an earlier moment it goes on with new sessions: nobody can forget.",
            );
        }
        if let Who::OneSeat(seat) = who
            && !self.s().seat(seat).is_some_and(|s| s.is_member())
        {
            return no(Code::WrongUse, "Nobody sits there.");
        }
        let open = self.now.branches.iter().filter(|b| !b.id.is_main() && !b.is_over()).count();
        if open >= MAX_BRANCHES {
            return no(Code::Limit, "Four branches are open. Set one aside first.");
        }
        let mut depth = 1;
        let mut up = self.branch_of(&parent)?;
        while !up.id.is_main() && depth <= MAX_DEPTH {
            depth += 1;
            up = self.branch_of(&up.parent)?;
        }
        if depth > MAX_DEPTH {
            return no(Code::Limit, "A branch of a branch of a branch is as far as it goes.");
        }
        let rests = who == Who::SameSessions;
        let parent_works = !parent.is_main() && self.branch_of(&parent)?.is_open();
        if self.at_work() - usize::from(rests && parent_works) >= MAX_AT_WORK {
            return no(Code::Limit, "Agents are at work in two branches. Let one rest first.");
        }
        let id = BranchId(format!("f{}", self.now.counts.branches + 1));
        let fork = Branch {
            id: id.clone(),
            name,
            parent: parent.clone(),
            at,
            from,
            who,
            state: BranchState::Open,
        };
        self.in_branch(&parent, |w| {
            w.emit(Body::Forked { fork });
            if rests {
                w.emit(Body::BranchRested { id: parent.clone(), rests: true });
            }
        });
        self.in_branch(&id, |w| {
            let new = w.s().seats.iter().filter(|s| s.is_member() && !who.shares(s.id));
            let new: Vec<_> = new.map(|s| (s.id, s.agent)).collect();
            for (seat, agent) in new {
                // A seat of the branch that was named a moment ago.
                drop(w.invite(seat, Some(agent)));
            }
        });
        Ok(())
    }

    /// Two talks with the same sessions are never open at once.
    pub fn rest(&mut self, id: BranchId, rests: bool) -> Done {
        let b = self.branch_of(&id)?;
        if b.is_over() {
            return no(Code::Closed, "This branch was set aside.");
        }
        if b.is_open() != rests {
            return no(Code::WrongUse, "It is so already.");
        }
        if !rests {
            let own = b.clone();
            let shares = |one: &Branch, other: &Branch| {
                one.who == Who::SameSessions && one.parent == other.id && !one.id.is_main()
            };
            let others = self.now.branches.iter().filter(|o| o.id != id && o.is_open());
            let others: Vec<BranchId> = others
                .filter(|o| shares(o, &own) || shares(&own, o))
                .map(|o| o.id.clone())
                .collect();
            let freed = others.iter().filter(|o| !o.is_main()).count();
            if !id.is_main() && self.at_work() - freed >= MAX_AT_WORK {
                return no(Code::Limit, "Agents are at work in two branches. Let one rest first.");
            }
            for other in others {
                self.emit(Body::BranchRested { id: other, rests: true });
            }
        }
        self.emit(Body::BranchRested { id, rests });
        Ok(())
    }

    /// Nothing is deleted: it leaves the list.
    pub fn archive(&mut self, id: BranchId, why: String, merged: bool) -> Done {
        guard::short("reason", &why, MAX_SHORT)?;
        let b = self.branch_of(&id)?.clone();
        if id.is_main() {
            return no(Code::WrongUse, "The main talk is not set aside. Close the Council.");
        }
        if b.is_over() {
            return no(Code::WrongUse, "It was set aside already.");
        }
        self.in_branch(&id, |w| w.cancel_all(CancelWhy::BranchArchived));
        self.emit(Body::BranchArchived { id: id.clone(), why, merged });
        let rests = self.branch_of(&b.parent)?.state == BranchState::Resting;
        if b.who == Who::SameSessions && rests {
            self.emit(Body::BranchRested { id: b.parent, rests: false });
        }
        Ok(())
    }

    /// A point of another branch becomes a new proposal here. What was signed
    /// there does not count: they sit in another context.
    pub fn take_over(&mut self, from: BranchId, id: DecisionId, with: Vec<DecisionId>) -> Done {
        if from == self.branch {
            return no(Code::WrongUse, "It is in this branch already.");
        }
        self.branch_of(&from)?;
        if with.len() > MAX_LIST {
            return no(Code::TooLarge, "These are too many points at once.");
        }
        let Some(source) = self.now.state(&from).cloned() else {
            return no(Code::WrongBranch, "There is no such branch.");
        };
        let under = above(&source, [&id]);
        let wanted: BTreeSet<&DecisionId> = with.iter().chain([&id]).collect();
        for one in &wanted {
            if source.decision(one).is_none_or(|d| d.now().is_none()) {
                return no(Code::Unknown, format!("{one} has no wording there."));
            }
            if !under.contains(*one) {
                return no(Code::WrongUse, format!("{id} does not rest on {one}."));
            }
        }
        if let Some(there) = self.taken(&from, &id) {
            return no(
                Code::WrongUse,
                format!("It was taken over from there already, as {there}."),
            );
        }
        if self.same_here(&source, &id) {
            return no(Code::WrongUse, "It is here with the same wording.");
        }
        // From below to above, so that each finds what it rests on.
        let mut left: Vec<&DecisionId> = wanted.into_iter().collect();
        while !left.is_empty() {
            let ready = left.iter().position(|one| {
                let mut under = above(&source, [*one]);
                under.remove(one);
                !left.iter().any(|o| o != one && under.contains(*o))
            });
            let one = left.remove(ready.unwrap_or(0)).clone();
            if self.taken(&from, &one).is_none() && !self.same_here(&source, &one) {
                self.take_one(&from, &source, &one);
            }
        }
        Ok(())
    }

    fn taken(&self, from: &BranchId, id: &DecisionId) -> Option<DecisionId> {
        let origin = format!("{from}/{id}@");
        let rows = self.s().decisions.iter();
        let mut rows = rows.filter(|d| d.origin.as_ref().is_some_and(|o| o.starts_with(&origin)));
        rows.next().map(|d| d.id.clone())
    }

    fn same_here(&self, source: &State, id: &DecisionId) -> bool {
        let words = |s: &State| s.decision(id).and_then(|d| d.now()).map(|r| r.hash.clone());
        words(self.s()).is_some_and(|w| Some(w) == words(source))
    }

    fn take_one(&mut self, from: &BranchId, source: &State, id: &DecisionId) {
        let Some(d) = source.decision(id) else { return };
        let Some(now) = d.now() else { return };
        let (revision, wording): (_, Wording) = (now.hash.clone(), now.wording.clone());
        // With another wording they stand side by side, each with its branch.
        // But what is approved here holds until the person says otherwise: then
        // it is a new point, and the person replaces the old one by it.
        let here = self.s().decision(id);
        let (is_here, held) = (here.is_some(), here.is_some_and(|d| self.is_in_force(d)));
        if is_here && !held {
            self.emit(Body::TakenOver {
                from: from.clone(),
                decision: id.clone(),
                revision,
                into: id.clone(),
                rival: Some(wording),
            });
            return;
        }
        let (mut rests_on, mut misses) = (Vec::new(), Vec::new());
        for under in &d.rests_on {
            match self.taken(from, under) {
                Some(here) => rests_on.push(here),
                None if self.same_here(source, under) => rests_on.push(under.clone()),
                None => misses.push(format!("{from}/{under}")),
            }
        }
        let evidence = source.evidence.iter().filter(|e| !e.private && e.about.contains(id));
        let mut parents: Vec<String> = evidence.map(|e| format!("{from}/{}", e.id)).collect();
        if held {
            parents.push(id.0.clone());
        }
        let into = self.next_decision(d.is_contract());
        self.emit(Body::DecisionAdded {
            id: into.clone(),
            title: d.title.clone(),
            wording: Some(wording),
            rests_on,
            claims: Default::default(),
            joined: None,
            parents,
            turn: None,
            origin: Some(format!("{from}/{id}@{}", now.n)),
            misses,
            suggested: false,
        });
        self.emit(Body::TakenOver {
            from: from.clone(),
            decision: id.clone(),
            revision,
            into,
            rival: None,
        });
    }
}
