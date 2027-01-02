//! Decisions, and what is approved.

use crate::decision::{Confirm, Decision, Reopening, Revision, Rival, Tripwire, Wording};
use crate::event::{Body, Event};
use crate::ids::{DecisionId, TaskId};
use crate::plan::{below, tasks_in};
use crate::stance::{Ruling, Say, Stance};
use crate::state::{Approval, State};

impl State {
    fn decision_mut(&mut self, id: &DecisionId, change: impl FnOnce(&mut Decision)) {
        if let Some(d) = self.decisions.iter_mut().find(|d| d.id == *id) {
            change(d);
        }
    }

    /// The words stay, and so does who signed them. But it has to be said again
    /// that they still hold: by who signed, or by the person who decided.
    pub(super) fn unsettle(&mut self, id: &DecisionId, why: &str) {
        let Some(d) = self.decision(id) else { return };
        let member = |s| self.seat(s).is_some_and(|s| s.is_member());
        let seats: Vec<_> =
            self.asked_of(d).into_iter().filter(|s| d.stance(*s).is_some() && member(*s)).collect();
        let person = d.ruling.as_ref().is_some_and(|r| r.yes);
        if d.now().is_some() && (person || !seats.is_empty()) {
            let confirm = Confirm { why: why.to_owned(), seats, person };
            self.decision_mut(id, |d| d.confirm = Some(confirm));
        }
    }

    fn reword(&mut self, event: &Event, id: &DecisionId, wording: &Wording) {
        let Body::Reworded { title, parents, idea, .. } = &event.body else {
            return;
        };
        let hash = wording.hash();
        let Some(d) = self.decision(id) else { return };
        if d.now().is_some_and(|r| r.hash == hash) {
            // Only another title: nobody has to sign that.
            let title = title.clone();
            self.decision_mut(id, |d| d.title = title.unwrap_or_else(|| d.title.clone()));
            return;
        }
        let why = format!("{id} has a new wording");
        self.decision_mut(id, |d| {
            d.revisions.push(Revision {
                n: d.now().map_or(0, |r| r.n) + 1,
                wording: wording.clone(),
                hash,
                by: event.by.clone(),
                parents: parents.clone(),
                idea: idea.clone(),
                at: event.seq,
            });
            if let Some(title) = title {
                d.title = title.clone();
            }
            (d.ruling, d.confirm, d.shaken) = (None, None, None);
            (d.later, d.suggested) = (false, false);
            d.rivals.clear();
        });
        let topic = self.topics.entry(id.clone()).or_default();
        (topic.nothing, topic.rounds, topic.third, topic.ended) = (0, 0, false, None);
        for other in below(self, id) {
            self.unsettle(&other, &why);
        }
    }

    pub(super) fn apply_plan(&mut self, event: &Event) {
        let seq = event.seq;
        match &event.body {
            Body::DecisionAdded {
                id,
                title,
                wording,
                rests_on,
                claims,
                joined,
                parents,
                turn,
                origin,
                misses,
                suggested,
            } => {
                let revision = wording.as_ref().map(|wording| Revision {
                    n: 1,
                    wording: wording.clone(),
                    hash: wording.hash(),
                    by: event.by.clone(),
                    parents: parents.clone(),
                    idea: None,
                    at: seq,
                });
                self.decisions.push(Decision {
                    id: id.clone(),
                    title: title.clone(),
                    revisions: revision.into_iter().collect(),
                    rests_on: rests_on.clone(),
                    claims: claims.clone(),
                    joined: joined.clone(),
                    turn: turn.clone(),
                    origin: origin.clone(),
                    misses: misses.clone(),
                    suggested: *suggested,
                    at: seq,
                    ..Decision::default()
                });
            }
            Body::Reworded { decision, wording, .. } => self.reword(event, decision, wording),
            Body::Split { decision, into } => {
                self.decision_mut(decision, |d| d.split_into = into.clone());
                let why = format!("{decision} was split");
                below(self, decision).iter().for_each(|d| self.unsettle(d, &why));
            }
            Body::ReplacedBy { decision, by } => {
                self.decision_mut(decision, |d| d.replaced_by = Some(by.clone()));
                let why = format!("{decision} was replaced");
                below(self, decision).iter().for_each(|d| self.unsettle(d, &why));
            }
            Body::Linked {
                decision,
                rests_on,
                circle,
                wires,
                suggested,
                wants_evidence,
                concern,
            } => {
                let relinked = rests_on.is_some();
                self.decision_mut(decision, |d| {
                    if let Some(on) = rests_on {
                        d.rests_on = on.clone();
                    }
                    if let Some(circle) = circle {
                        d.circle = circle.clone();
                    }
                    if let Some(wires) = wires {
                        d.wires = wires
                            .iter()
                            .map(|w| Tripwire { watch: w.clone(), tripped: None })
                            .collect();
                    }
                    d.suggested = suggested.unwrap_or(d.suggested);
                    d.wants_evidence = wants_evidence.unwrap_or(d.wants_evidence);
                    if let Some((seat, becomes)) = concern
                        && let Some(stance) = d.stances.iter_mut().rev().find(|s| s.seat == *seat)
                        && let Say::AgreeBut { concern } = &mut stance.say
                    {
                        concern.becomes = *becomes;
                    }
                });
                if relinked {
                    self.unsettle(decision, "it rests on something else now");
                }
            }
            Body::Stood { decision, revision, say, why, because, reason, confidence, guided } => {
                let Some(seat) = event.by.as_seat() else {
                    return;
                };
                let occupant = self.seat(seat).map_or(0, |s| s.who());
                let mut moved = false;
                self.decision_mut(decision, |d| {
                    moved = d
                        .stances
                        .iter()
                        .rev()
                        .find(|s| s.seat == seat)
                        .is_none_or(|s| s.say.word() != say.word() || s.revision != *revision);
                    d.stances.push(Stance {
                        seat,
                        occupant,
                        revision: revision.clone(),
                        say: say.clone(),
                        why: why.clone(),
                        confidence: *confidence,
                        reason: *reason,
                        because: because.clone(),
                        guided: *guided,
                        void: false,
                        at: seq,
                    });
                    if let Some(confirm) = &mut d.confirm {
                        confirm.seats.retain(|s| *s != seat);
                        if confirm.seats.is_empty() && !confirm.person {
                            d.confirm = None;
                        }
                    }
                });
                if moved {
                    self.topics.entry(decision.clone()).or_default().rounds = 0;
                }
            }
            Body::Ruled { decision, revision, yes, later, why } => {
                let Some(by) = event.by.as_person() else {
                    return;
                };
                self.decision_mut(decision, |d| {
                    if *later {
                        d.later = true;
                        return;
                    }
                    d.ruling = Some(Ruling {
                        yes: *yes,
                        revision: revision.clone(),
                        why: why.clone(),
                        by: by.clone(),
                        at: seq,
                    });
                    (d.confirm, d.shaken, d.later) = (None, None, false);
                    (d.suggested, d.wants_evidence) = (false, false);
                    d.rivals.clear();
                });
                if !later {
                    self.topics.entry(decision.clone()).or_default().ended = None;
                }
            }
            Body::Confirmed { decision, .. } => {
                self.decision_mut(decision, |d| (d.confirm, d.shaken) = (None, None));
            }
            Body::Reopened { decision, why, refs } => self.decision_mut(decision, |d| {
                d.reopened.push(Reopening {
                    at: seq,
                    by: event.by.clone(),
                    why: why.clone(),
                    refs: refs.clone(),
                });
                (d.ruling, d.confirm, d.shaken) = (None, None, None);
                d.later = false;
            }),
            Body::Tripped { decision, watch, why } => self.decision_mut(decision, |d| {
                d.shaken = Some(why.clone());
                for wire in d.wires.iter_mut().filter(|w| w.watch == *watch) {
                    wire.tripped = Some(seq);
                }
            }),
            Body::TakenOver { from, decision: _, into, rival: Some(wording), .. } => {
                self.decision_mut(into, |d| {
                    d.rivals.push(Rival { branch: from.clone(), wording: wording.clone() });
                });
            }
            Body::ChecksSet { checks } => self.checks = checks.clone(),
            Body::Approved { plan, n, parts } | Body::Renewed { plan, n, parts, .. } => {
                let rule = match &event.body {
                    Body::Renewed { rule, .. } => Some(rule.clone()),
                    _ => None,
                };
                self.approvals.push(Approval {
                    plan: plan.clone(),
                    n: *n,
                    parts: parts.clone(),
                    ground: self.ground.clone(),
                    by: event.by.clone(),
                    rule,
                    op: event.op.clone(),
                    at: seq,
                    time: event.at,
                });
            }
            Body::TargetMoved { tip, files, rewritten, base } => {
                self.ground.tip = tip.clone();
                if *rewritten {
                    self.ground.line += 1;
                    self.ground.base = base.as_ref().unwrap_or(tip).clone();
                } else {
                    if let Some(base) = base {
                        self.ground.base = base.clone();
                    }
                    self.touch(files);
                }
            }
            Body::TargetNamed { name, tip, contains_base, files } => {
                self.ground.target = name.clone();
                self.ground.tip = tip.clone();
                if *contains_base {
                    self.touch(files);
                } else {
                    self.ground.line += 1;
                }
            }
            _ => {}
        }
    }

    fn touch(&mut self, files: &[String]) {
        let tasks: Vec<TaskId> = tasks_in(self, files);
        for task in tasks {
            *self.ground.touched.entry(task).or_default() += 1;
        }
    }
}
