//! Decisions: added, worded, signed, decided and reopened.

use crate::act::{Links, Point, Rev, Signature};
use crate::decide::{Done, Work, in_force};
use crate::decision::{Decision, Idea, Joined, Wording};
use crate::event::Body;
use crate::evidence::Watch;
use crate::guard;
use crate::ids::{DecisionId, Hash, MemId, TurnId};
use crate::limits::{MAX_LIST, MAX_SHORT, MAX_TITLE, MAX_WORDING, Policy};
use crate::plan::above;
use crate::refs::Ref;
use crate::refusal::{Code, Refusal, no};
use crate::stance::{Because, Say};
use crate::turn::EndWhy;

impl Work<'_> {
    /// The hash of the wording in force, if that is the one that was named.
    pub fn meant(&self, id: &DecisionId, rev: &Rev) -> Result<Hash, Refusal> {
        let d = self.decision(id)?;
        let Some(now) = d.now() else {
            return no(Code::WrongUse, format!("{id} has no wording yet. Write one: `reword`."));
        };
        if rev.n.is_none() && rev.hash.is_none() {
            return Err(Refusal::new(
                Code::WrongUse,
                format!("Name the wording you mean, as in `{id}@2#9f2c41`."),
            )
            .now(in_force(d)));
        }
        let fits = rev.n.is_none_or(|n| n == now.n)
            && rev.hash.as_ref().is_none_or(|h| now.hash.begins(h));
        if fits {
            return Ok(now.hash.clone());
        }
        Err(Refusal::new(
            Code::StaleRevision,
            format!("{id} has a new wording. Read it, then sign again."),
        )
        .now(in_force(d)))
    }

    fn check_wording(&self, wording: &Wording) -> Done {
        guard::text("wording", &wording.text, MAX_WORDING)?;
        guard::short("condition", wording.met.as_deref().unwrap_or(""), MAX_SHORT)?;
        let Some(contract) = &wording.contract else {
            return Ok(());
        };
        guard::short("shape", &contract.shape, MAX_WORDING)?;
        if contract.files.is_empty() || contract.files.len() > MAX_LIST {
            return no(Code::WrongUse, "A contract names the files it is in.");
        }
        contract.files.iter().try_for_each(|f| guard::path(f))?;
        contract.check.as_ref().map_or(Ok(()), guard::check)
    }

    pub fn next_decision(&self, contract: bool) -> DecisionId {
        let counts = &self.now.counts;
        if contract {
            DecisionId(format!("c{}", counts.contracts + 1))
        } else {
            DecisionId(format!("d{}", counts.decisions + 1))
        }
    }

    fn are_there(&self, ids: &[DecisionId]) -> Done {
        if ids.len() > MAX_LIST {
            return no(Code::TooLarge, "These are too many points to rest on.");
        }
        ids.iter().try_for_each(|id| self.decision(id).map(drop))
    }

    /// An agent may suggest a point, or put it into the plan where the policy
    /// lets it begin a topic.
    pub fn add(&mut self, point: Point) -> Done {
        guard::title(&point.title)?;
        self.are_there(&point.rests_on)?;
        if let Some(wording) = &point.wording {
            self.check_wording(wording)?;
        }
        let missing = |t: &TurnId| self.s().turn(t).is_none();
        if point.turns.len() > MAX_LIST || point.turns.iter().any(missing) {
            return no(Code::Unknown, "There is no such turn to make a point of.");
        }
        if !self.is_person() {
            if self.s().is_sealed() {
                return self.thinks_alone("Put it into your proposal.");
            }
            self.may_begin()?;
        }
        guard::parents(&point.parents)?;
        let suggested = !self.is_person() && !self.s().policy.is_free();
        let mut parents = point.parents;
        parents.extend(point.turns.iter().skip(1).map(|t| t.0.clone()));
        let contract = point.wording.as_ref().is_some_and(|w| w.contract.is_some());
        self.emit(Body::DecisionAdded {
            id: self.next_decision(contract),
            title: point.title,
            wording: point.wording,
            rests_on: point.rests_on,
            claims: Default::default(),
            joined: None,
            parents,
            turn: point.turns.into_iter().next(),
            origin: None,
            misses: Vec::new(),
            suggested,
        });
        Ok(())
    }

    /// A suggestion of someone else becomes a point of the plan when it is
    /// answered. In `Manual` only the person does that.
    pub fn take_up(&mut self, id: &DecisionId) -> Done {
        let d = self.decision(id)?;
        if !d.suggested {
            return Ok(());
        }
        let by = d.now().map(|r| &r.by).and_then(|b| b.as_seat());
        let by = by.or_else(|| d.turn.as_ref().and_then(|t| self.s().turn(t)?.by.as_seat()));
        if !self.is_person() {
            if self.s().policy == Policy::Manual {
                return no(Code::NeedsPerson, "The person has to take up this suggestion first.");
            }
            if by == self.who.as_seat() {
                return Ok(());
            }
        }
        self.linked(id.clone(), |b| {
            if let Body::Linked { suggested, .. } = b {
                *suggested = Some(false);
            }
        });
        Ok(())
    }

    pub fn linked(&mut self, decision: DecisionId, set: impl FnOnce(&mut Body)) {
        let mut body = Body::Linked {
            decision,
            rests_on: None,
            circle: None,
            wires: None,
            suggested: None,
            wants_evidence: None,
            concern: None,
        };
        set(&mut body);
        self.emit(body);
    }

    /// What the person decided an agent can object to, and not undo.
    fn may_change(&self, d: &Decision) -> Done {
        if !self.is_person() && d.ruling.as_ref().is_some_and(|r| r.yes) {
            return no(
                Code::NeedsPerson,
                "The person decided that. You may object with `stand`, or `ask`.",
            );
        }
        Ok(())
    }

    pub fn reword(
        &mut self,
        id: DecisionId,
        rev: &Rev,
        mut wording: Wording,
        title: Option<String>,
        parents: Vec<String>,
        idea: Option<Idea>,
    ) -> Done {
        let d = self.decision(&id)?;
        self.may_change(d)?;
        if d.now().is_some() {
            self.meant(&id, rev)?;
        }
        if d.replaced_by.is_some() || !d.split_into.is_empty() {
            return no(Code::WrongUse, "Something else stands for this point now.");
        }
        let topic = self.s().topic(&id);
        if !self.is_person() && (self.s().frozen || topic.frozen) {
            return no(Code::Frozen, "This is frozen by the person. Keep your words for later.");
        }
        if let Some(before) = d.now() {
            // What is not said stays as it was.
            wording.met = wording.met.or_else(|| before.wording.met.clone());
            wording.contract = wording.contract.or_else(|| before.wording.contract.clone());
        }
        if d.is_contract() != wording.contract.is_some() {
            return no(
                Code::WrongUse,
                "A contract has files and a shape, and a decision has none.",
            );
        }
        self.check_wording(&wording)?;
        guard::parents(&parents)?;
        if let Some(title) = &title {
            guard::title(title)?;
        }
        if let Some(idea) = &idea {
            guard::text("objection that is met", &idea.meets, MAX_SHORT)?;
            guard::short("needs", &idea.needs, MAX_SHORT)?;
            guard::short("cost", &idea.costs, MAX_SHORT)?;
        } else if topic.third && !self.is_person() {
            return no(
                Code::WrongUse,
                "Say of this idea which objection it meets, what it needs that neither had, and \
                 what it costs.",
            );
        }
        let same = d.now().is_some_and(|r| r.hash == wording.hash());
        if same && title.as_ref().is_none_or(|t| *t == d.title) {
            return no(Code::WrongUse, "That is the wording already. Sign it with `stand`.");
        }
        if !self.is_person() {
            self.take_up(&id)?;
        }
        let revision = wording.hash();
        self.emit(Body::Reworded { decision: id.clone(), wording, title, parents, idea });
        if self.is_person() && !same {
            // The words of the person are decided.
            self.emit(Body::Ruled { decision: id, revision, yes: true, later: false, why: None });
        }
        Ok(())
    }

    /// An interface that has to be another one while both build on it.
    pub fn change_contract(&mut self, id: DecisionId, wording: Wording, why: String) -> Done {
        guard::text("reason", &why, MAX_SHORT)?;
        let d = self.decision(&id)?;
        if !d.is_contract() {
            return no(Code::WrongUse, "That is no contract. Use `reword`.");
        }
        self.may_change(d)?;
        let now = d.now().map(|r| Rev::hash(&r.hash)).unwrap_or_default();
        self.emit(Body::Reopened { decision: id.clone(), why, refs: Vec::new() });
        self.reword(id, &now, wording, None, Vec::new(), None)
    }

    pub fn split(&mut self, id: DecisionId, into: Vec<Point>) -> Done {
        let d = self.decision(&id)?;
        self.may_change(d)?;
        if into.len() < 2 || into.len() > 9 {
            return no(Code::WrongUse, "A point is split into two to nine.");
        }
        let rests_on = d.rests_on.clone();
        let mut parts = Vec::new();
        for mut point in into {
            guard::title(&point.title)?;
            if let Some(wording) = &point.wording {
                self.check_wording(wording)?;
            }
            self.are_there(&point.rests_on)?;
            if point.rests_on.contains(&id) {
                return no(Code::WrongUse, "A part cannot rest on the whole.");
            }
            point.rests_on.extend(rests_on.iter().cloned());
            point.rests_on.sort();
            point.rests_on.dedup();
            let contract = point.wording.as_ref().is_some_and(|w| w.contract.is_some());
            let part = self.next_decision(contract);
            self.emit(Body::DecisionAdded {
                id: part.clone(),
                title: point.title,
                wording: point.wording,
                rests_on: point.rests_on,
                claims: Default::default(),
                joined: None,
                parents: vec![id.0.clone()],
                turn: None,
                origin: None,
                misses: Vec::new(),
                suggested: false,
            });
            parts.push(part);
        }
        self.emit(Body::Split { decision: id, into: parts });
        Ok(())
    }

    pub fn replace_by(&mut self, id: DecisionId, by: DecisionId) -> Done {
        self.may_change(self.decision(&id)?)?;
        self.decision(&by)?;
        self.no_circle(&id, std::slice::from_ref(&by))?;
        self.emit(Body::ReplacedBy { decision: id, by });
        Ok(())
    }

    fn no_circle(&self, id: &DecisionId, on: &[DecisionId]) -> Done {
        if above(self.s(), on).contains(id) {
            return no(Code::WrongUse, "Then each would rest on the other. That is a circle.");
        }
        Ok(())
    }

    pub fn link(&mut self, id: DecisionId, links: Links) -> Done {
        let d = self.decision(&id)?;
        let for_person = links.circle.is_some() || links.concern.is_some() || links.take_up;
        if for_person && !self.is_person() {
            return no(Code::NeedsPerson, "Only the person can do that.");
        }
        if links.rests_on.is_some() {
            self.may_change(d)?;
        }
        if let Some(on) = &links.rests_on {
            self.are_there(on)?;
            self.no_circle(&id, on)?;
        }
        if let Some(circle) = &links.circle
            && circle.iter().any(|s| self.s().seat(*s).is_none())
        {
            return no(Code::WrongUse, "One of these seats is not there.");
        }
        if let Some((seat, _)) = &links.concern
            && d.stance(*seat).is_none_or(|s| s.say.concern().is_none())
        {
            return no(Code::WrongUse, "That seat keeps no concern here.");
        }
        if links.wires.as_ref().is_some_and(|w| w.len() > MAX_LIST) {
            return no(Code::TooLarge, "These are too many wires.");
        }
        links.wires.iter().flatten().try_for_each(guard::watch)?;
        if links.take_up {
            self.take_up(&id)?;
        }
        let rest = Links { take_up: false, ..links };
        if rest != Links::default() {
            self.linked(id, |b| {
                if let Body::Linked { rests_on, circle, wires, concern, .. } = b {
                    *rests_on = rest.rests_on.map(|mut on| {
                        on.sort();
                        on.dedup();
                        on
                    });
                    (*circle, *wires, *concern) = (rest.circle, rest.wires, rest.concern);
                }
            });
        }
        Ok(())
    }

    /// An agent reopens what was only agreed, with a reason. For what the
    /// person decided or approved it may ask.
    pub fn reopen(&mut self, id: DecisionId, why: String, refs: Vec<Ref>) -> Done {
        guard::text("reason", &why, MAX_SHORT)?;
        self.cited(&refs)?;
        let d = self.decision(&id)?;
        if !self.is_person() {
            self.may_change(d)?;
            let approved = self.standing().is_good(id.as_str());
            if approved {
                return no(
                    Code::NeedsPerson,
                    "That is approved. `ask` the person; a contract is changed with `contract`.",
                );
            }
            if refs.is_empty() {
                return no(Code::WrongUse, "Name what speaks against it, with `because`.");
            }
        }
        if d.now().is_none() {
            return no(Code::WrongUse, "That point is open already.");
        }
        self.emit(Body::Reopened { decision: id, why, refs });
        Ok(())
    }

    pub fn stand(&mut self, id: DecisionId, rev: &Rev, given: Signature) -> Done {
        let seat = self.seat()?;
        let revision = self.meant(&id, rev)?;
        guard::short("reason", &given.why, MAX_SHORT)?;
        if let Some(concern) = given.say.concern() {
            guard::text("concern", &concern.text, MAX_SHORT)?;
        }
        self.cited(&given.because)?;
        let d = self.decision(&id)?;
        if d.replaced_by.is_some() || !d.split_into.is_empty() {
            return no(Code::WrongUse, "Something else stands for this point now.");
        }
        let before = d.stances.iter().rev().find(|s| s.seat == seat && !s.void);
        let moved = before.is_some_and(|b| b.say.word() != given.say.word());
        if given.reason.is_some_and(Because::needs_ref) && given.because.is_empty() {
            return no(Code::WrongUse, "For this reason name what it is, with `because`.");
        }
        // Allowed, and shown: a mind that changed without a reason.
        let reason = given.reason.or(match (moved, given.because.is_empty()) {
            (true, true) => Some(Because::NoReason),
            (true, false) => Some(Because::Evidence),
            (false, _) => None,
        });
        self.take_up(&id)?;
        let guided = self.s().advice(seat).next().is_some();
        let last = matches!(given.say, Say::Object { last: true });
        self.emit(Body::Stood {
            decision: id.clone(),
            revision,
            say: given.say,
            why: given.why,
            because: given.because,
            reason,
            confidence: given.confidence,
            guided,
        });
        if last && self.s().topic(&id).ended.is_none() {
            self.end_topic(&id, EndWhy::Final);
        }
        Ok(())
    }

    /// Something that was to hold the decision up has gone wrong. It does not
    /// reopen by itself: a test can fail for a hundred reasons.
    pub fn trip(&mut self, id: DecisionId, watch: Watch, why: String) -> Done {
        let d = self.decision(&id)?;
        if !d.wires.iter().any(|w| w.watch == watch) {
            return no(Code::Unknown, "There is no such wire.");
        }
        if d.shaken.is_none() {
            let why = why.chars().take(MAX_SHORT).collect();
            self.emit(Body::Tripped { decision: id, watch, why });
        }
        Ok(())
    }

    /// A decision of the memory in this plan: kept as it is, or put to the
    /// test again.
    pub fn recollect(
        &mut self,
        record: MemId,
        title: String,
        wording: Wording,
        keep: bool,
    ) -> Done {
        let title: String = title.chars().take(MAX_TITLE).collect();
        guard::title(&title)?;
        self.check_wording(&wording)?;
        let origin = record.0;
        if self.s().decisions.iter().any(|d| d.origin.as_deref() == Some(&origin)) {
            return no(Code::WrongUse, "That decision is in the plan already.");
        }
        let id = self.next_decision(wording.contract.is_some());
        let revision = wording.hash();
        self.emit(Body::DecisionAdded {
            id: id.clone(),
            title,
            wording: Some(wording),
            rests_on: Vec::new(),
            claims: Default::default(),
            joined: (!keep).then_some(Joined::Disputed { mistaken: false }),
            parents: Vec::new(),
            turn: None,
            origin: Some(origin),
            misses: Vec::new(),
            suggested: false,
        });
        if keep {
            self.emit(Body::Ruled { decision: id, revision, yes: true, later: false, why: None });
        }
        Ok(())
    }
}
