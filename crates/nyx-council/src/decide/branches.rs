//! Branches of the discussion, and what is taken over from one.

use std::collections::BTreeSet;

use crate::branch::{Branch, BranchState, Who};
use crate::decide::{Done, Work};
use crate::decision::Wording;
use crate::envelope::Envelope;
use crate::event::Body;
use crate::guard;
use crate::ids::{BranchId, DecisionId, Seq};
use crate::inbox::CancelWhy;
use crate::limits::{MAX_AT_WORK, MAX_BRANCHES, MAX_DEPTH, MAX_LIST, MAX_NOTE, MAX_SHORT};
use crate::plan::above;
use crate::refs::Ref;
use crate::refusal::{Code, Refusal, no};
use crate::state::State;
use crate::word::Word;

impl Work<'_> {
    fn branch_of(&self, id: &BranchId) -> Result<&Branch, Refusal> {
        let found = self.now.branch(id);
        found.ok_or_else(|| Refusal::new(Code::WrongBranch, "There is no such branch."))
    }

    /// Branches in which all have the same sessions as in `id`, with that one.
    fn one_talk(&self, id: &BranchId) -> Vec<&Branch> {
        let root = |from: &BranchId| {
            let mut at = from.clone();
            while let Some(b) = self.now.branch(&at)
                && b.who == Who::SameSessions
                && !b.id.is_main()
            {
                at = b.parent.clone();
            }
            at
        };
        let own = root(id);
        self.now.branches.iter().filter(|b| root(&b.id) == own).collect()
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
        if who != Who::NewSessions && self.branch_of(&parent)?.is_over() {
            return no(
                Code::WrongUse,
                "That branch was set aside. From there it goes on with new sessions.",
            );
        }
        let Some(there) = self.now.state(&parent) else {
            return no(Code::WrongBranch, "There is no such branch.");
        };
        if let Some(from) = &from {
            if !there.has(from) {
                return no(Code::Unknown, "What it comes from is not there.");
            }
            guard::short("reference", &from.to_string(), MAX_NOTE)?;
        }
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
            && !there.seat(seat).is_some_and(|s| s.is_member())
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
        // Two talks with the same sessions are never open at once.
        let rests: Vec<BranchId> = match who {
            Who::SameSessions => {
                let all = self.one_talk(&parent).into_iter().filter(|b| b.is_open());
                all.map(|b| b.id.clone()).collect()
            }
            _ => Vec::new(),
        };
        let freed = rests.iter().filter(|b| !b.is_main()).count();
        if self.at_work() - freed >= MAX_AT_WORK {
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
            for id in rests {
                w.emit(Body::BranchRested { id, rests: true });
            }
        });
        self.in_branch(&id, |w| {
            let new = w.s().seats.iter().filter(|s| s.is_member() && !who.shares(s.id));
            let new: Vec<_> = new.map(|s| (s.id, s.agent)).collect();
            for (seat, agent) in new {
                // A seat of the branch that was named a moment ago.
                drop(w.invite(seat, Some(agent)));
            }
            w.ask_again(who);
        });
        Ok(())
    }

    /// What was asked and not answered yet when a branch began is asked of the
    /// new ones there. Who goes on has answered already.
    fn ask_again(&mut self, who: Who) {
        let closed: Vec<Envelope> =
            self.s().envelopes.iter().filter(|e| e.is_closed()).cloned().collect();
        for old in closed.into_iter().filter(|e| !e.from.iter().all(|s| who.shares(*s))) {
            self.emit(Body::OpenedUp {
                envelope: old.id,
                missing: Vec::new(),
                answers: Default::default(),
                late: false,
                dropped: true,
            });
            let id = self.ask_for(old.asks, old.about, old.from, old.question, old.each, old.opens);
            for (seat, s) in old.sealed {
                self.by_rule(Body::SealedUp {
                    envelope: id.clone(),
                    seat: Some(seat),
                    hash: s.hash,
                    knew: s.knew,
                    answer: None,
                });
            }
        }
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
            let others = self.one_talk(&id).into_iter().filter(|o| o.id != id && o.is_open());
            let others: Vec<BranchId> = others.map(|o| o.id.clone()).collect();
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
        if b.who != Who::SameSessions || self.one_talk(&id).iter().any(|b| b.is_open()) {
            return Ok(());
        }
        // The sessions go on in the nearest that is still there.
        let mut up = self.branch_of(&b.parent)?;
        while up.is_over() && up.who == Who::SameSessions && !up.id.is_main() {
            up = self.branch_of(&up.parent)?;
        }
        if up.state == BranchState::Resting {
            let id = up.id.clone();
            self.emit(Body::BranchRested { id, rests: false });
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
        if let Some((branch, here)) = self.brought(&source, &id) {
            return no(
                Code::WrongUse,
                format!("It was taken over from *{branch}* already, in {here}."),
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
            if self.taken(&from, &one).is_none()
                && !self.same_here(&source, &one)
                && self.brought(&source, &one).is_none()
            {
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

    /// The branch that brought the same words for this point before, and where
    /// they are.
    fn brought(&self, source: &State, id: &DecisionId) -> Option<(String, DecisionId)> {
        let hash = &source.decision(id)?.now()?.hash;
        let named = |b: &str| match self.now.branch(&b.into()) {
            Some(b) if !b.id.is_main() => b.name.clone(),
            _ => "the main talk".to_owned(),
        };
        let rows = self.s().decisions.iter();
        for d in rows.filter(|d| d.replaced_by.is_none() && self.s().word(d) != Word::Rejected) {
            let beside = d.rivals.iter().find(|r| d.id == *id && r.wording.hash() == *hash);
            if let Some(rival) = beside {
                return Some((named(rival.branch.as_str()), d.id.clone()));
            }
            let origin = d.origin.as_deref().and_then(|o| o.split_once('/'));
            if let Some((branch, what)) = origin
                && what.split('@').next() == Some(id.as_str())
                && d.now().is_some_and(|r| r.hash == *hash)
            {
                return Some((named(branch), d.id.clone()));
            }
        }
        None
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
