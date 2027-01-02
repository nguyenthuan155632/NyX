//! What follows when an envelope opens, and what most of the work is now.

use crate::actor::Actor;
use crate::decide::Work;
use crate::decision::Decision;
use crate::envelope::{Answer, Asked, Envelope};
use crate::event::Body;
use crate::ids::{DecisionId, EnvelopeId};
use crate::limits::Policy;
use crate::seat::SeatState;
use crate::state::{Mode, Phase};
use crate::task::{Task, TaskState};

/// Reviews of what the other one made, before the person looks.
const REVIEW_ROUNDS: u32 = 2;
/// How often a position, or an objection, is put again that was not given
/// fairly.
const PUT_AGAIN: usize = 2;

impl Work<'_> {
    pub fn opened(&mut self, id: &EnvelopeId) {
        let Some(e) = self.s().envelope(id).cloned() else {
            return;
        };
        match e.asks {
            Asked::Proposal => self.proposals_opened(&e),
            Asked::Map => self.join_maps(&e),
            Asked::Split => self.join_splits(&e),
            Asked::Opinion => self.opinions_opened(&e),
            Asked::Sides => {
                if let Some(d) = e.about {
                    let from = e.from;
                    let question = "You defended the side of the other. What do you think \
                                    yourself now?";
                    self.ask_by_rule(Asked::Opinion, Some(d), from, question);
                }
            }
            Asked::Position | Asked::Objection => {
                let question = if e.asks == Asked::Position {
                    "Is your position given fairly, as it stands there?"
                } else {
                    "Is the objection to your side one that you understand, and that is meant so?"
                };
                if !e.answers.is_empty() {
                    self.ask_by_rule(Asked::Fair, e.about, e.from, question);
                }
            }
            Asked::Fair => self.fair_opened(&e),
            _ => {}
        }
    }

    fn proposals_opened(&mut self, e: &Envelope) {
        if self.s().mode == Mode::Blind {
            return;
        }
        if e.answers.len() < 2 {
            self.rows_of_one(e);
            return;
        }
        let from = e.answers.keys().copied().collect();
        let question = "How do the claims of the others stand to yours?";
        self.ask_by_rule(Asked::Map, None, from, question);
    }

    /// Only what each says now, for itself, is a stance. It was sealed, and so
    /// it counts from here on.
    fn opinions_opened(&mut self, e: &Envelope) {
        let Some(id) = &e.about else { return };
        for (seat, answer) in &e.answers {
            let Answer::Opinion { why, confidence, say: Some(say), reason, because, .. } = answer
            else {
                continue;
            };
            let Some(now) = self.s().decision(id).and_then(Decision::now) else {
                continue;
            };
            // It was about another wording.
            if e.sealed.get(seat).is_none_or(|s| s.at < now.at) {
                continue;
            }
            let revision = now.hash.clone();
            let knew = e.sealed.get(seat).map(|s| s.knew);
            self.emit_by(
                Actor::seat(*seat),
                Body::Stood {
                    decision: id.clone(),
                    revision,
                    say: say.clone(),
                    why: why.chars().take(crate::limits::MAX_SHORT).collect(),
                    because: because.clone(),
                    reason: *reason,
                    confidence: *confidence,
                    guided: knew.is_some_and(|k| k.advice),
                },
            );
        }
        let used = self.s().topic(id).rounds;
        let settled = self.s().is_settled(id);
        if used >= self.s().budget.rounds && !settled && self.s().topic(id).ended.is_none() {
            self.end_topic(id, crate::turn::EndWhy::Rounds);
        }
    }

    /// What was put before this, and if it is put once more.
    fn fair_opened(&mut self, e: &Envelope) {
        let all_fair = e.answers.values().all(|a| matches!(a, Answer::Fair { fair: true, .. }));
        let put = self.s().envelopes.iter().filter(|o| {
            o.at < e.at
                && o.about == e.about
                && matches!(o.asks, Asked::Position | Asked::Objection)
        });
        let put: Vec<Asked> = put.map(|o| o.asks).collect();
        let Some(last) = put.last().copied() else {
            return;
        };
        let times = put.iter().rev().take_while(|a| **a == last).count();
        if all_fair || times >= PUT_AGAIN {
            return;
        }
        let question = "It was not understood as it was meant. Put it again.";
        self.ask_by_rule(last, e.about.clone(), e.from.clone(), question);
    }

    fn tasks_left(&self) -> impl Iterator<Item = &Task> {
        self.s().tasks.iter().filter(|t| !t.is_over() && t.state != TaskState::Dropped)
    }

    /// What most of the work is now. `None`: as it was.
    fn phase_now(&self) -> Option<Phase> {
        let s = self.s();
        let phase = s.phase;
        match phase {
            Phase::Closed => return None,
            Phase::Forming => {
                let members: Vec<_> = s.seats.iter().filter(|s| s.is_member()).collect();
                let here = members.iter().filter(|s| s.state == SeatState::Present).count();
                return (here == members.len() && here > 0)
                    .then(|| if self.begins_alone() { Phase::Alone } else { Phase::Talking });
            }
            _ => {}
        }
        if s.mode == Mode::Blind {
            let results = s.envelopes.iter().any(|e| e.asks == Asked::Review && e.is_open());
            return Some(match (results, s.blind.as_ref().is_some_and(|b| b.is_open())) {
                (false, _) => Phase::Alone,
                (true, false) => Phase::Judging,
                (true, true) => Phase::Result,
            });
        }
        if s.is_sealed() {
            return Some(Phase::Alone);
        }
        if s.waiting(Asked::Map).is_some() {
            return Some(Phase::Revealed);
        }
        if s.landed.is_some() {
            return Some(Phase::Result);
        }
        if s.joining.is_some() {
            return Some(Phase::Joining);
        }
        let look = self.look();
        if let Some(joined) = &s.joined
            && self.tasks_left().next().is_none()
        {
            if joined.passed == Some(false) {
                return Some(Phase::Building);
            }
            if !s.is_checked() {
                return Some(Phase::Joining);
            }
            if s.reviews.iter().any(|r| r.open.is_none())
                || (s.reviews.is_empty() && self.can_review())
            {
                return Some(Phase::Review);
            }
            let open = s.reviews.iter().any(|r| r.open.unwrap_or(0) > 0);
            let repaired = s.review_rounds >= REVIEW_ROUNDS;
            return Some(if open && !repaired { Phase::Building } else { Phase::Result });
        }
        let approved = |t: &&Task| look.is_approved(&t.id);
        let builds = s.mode == Mode::Build && s.approval().is_some();
        if builds && self.tasks_left().any(|t| approved(&t) && !look.waits(&t.id)) {
            return Some(Phase::Building);
        }
        let rows: Vec<&Decision> = s.decisions.iter().filter(|d| s.is_in_plan(d)).collect();
        if rows.is_empty() || rows.iter().any(|d| !d.later && look.is_open(&d.id)) {
            return Some(Phase::Talking);
        }
        if self.standing().is_valid() {
            let tasks = s.tasks.iter().any(|t| t.state != TaskState::Dropped);
            return Some(match (s.mode, tasks) {
                (Mode::Build, true) => Phase::Building,
                (Mode::Build, false) => Phase::Approval,
                _ => Phase::Result,
            });
        }
        Some(Phase::Approval)
    }

    fn begins_alone(&self) -> bool {
        let chosen = self.now.start.as_ref().and_then(|s| s.alone);
        // A branch goes on with what is known, and begins with talk.
        self.branch.is_main() && chosen.unwrap_or(self.s().mode.begins_alone())
    }

    fn can_review(&self) -> bool {
        let owners: std::collections::BTreeSet<_> = self
            .s()
            .tasks
            .iter()
            .filter(|t| t.state == TaskState::Joined)
            .filter_map(|t| t.owner)
            .collect();
        self.s().members().iter().any(|m| owners.iter().any(|o| o != m))
    }

    /// Says what most of the work is now, if that changed, with what begins
    /// with it.
    pub fn next_phase(&mut self) -> bool {
        let Some(to) = self.phase_now().filter(|p| *p != self.s().phase) else {
            return false;
        };
        let from = self.s().phase;
        self.by_rule(Body::PhaseBegan { to });
        match to {
            Phase::Alone if from == Phase::Forming => {
                if self.s().mode == Mode::Blind {
                    self.begin_blind();
                } else {
                    let all = self.s().members();
                    self.ask_by_rule(Asked::Proposal, None, all, "");
                }
            }
            Phase::Judging if self.s().waiting(Asked::Judgement).is_none() => {
                self.ask_by_rule(Asked::Judgement, None, Vec::new(), "Which result is better?");
            }
            Phase::Approval => self.before_the_approval(),
            _ => {}
        }
        true
    }

    /// The work is cut by each alone, and what had been disputed is thought
    /// over once by each alone.
    fn before_the_approval(&mut self) {
        let s = self.s();
        if s.policy == Policy::Manual || self.used() >= 100 {
            return;
        }
        let all = s.members();
        let cut = s.envelopes.iter().any(|e| e.asks == Asked::Split && !e.dropped);
        if s.mode == Mode::Build && s.tasks.is_empty() && !cut {
            self.ask_by_rule(Asked::Split, None, all.clone(), "How would you cut the work?");
        }
        for d in crate::moves::to_reconsider(self.s()) {
            let question = "Would you decide this again?";
            self.ask_by_rule(Asked::Reconsider, Some(d), all.clone(), question);
        }
    }

    /// Opens what is full, as far as the policy lets NyX do that.
    pub fn open_full(&mut self) -> bool {
        let s = self.s();
        let gone = |seat| !s.seat(seat).is_some_and(|s| s.is_member());
        let full = s.envelopes.iter().filter(|e| e.is_closed()).find(|e| {
            if e.asks == Asked::Sides {
                let topic = e.about.as_ref().map(|d| s.topic(d)).unwrap_or_default();
                return topic.sides.iter().all(|s| gone(*s));
            }
            // In `Manual` the person opens the proposals.
            if e.asks == Asked::Proposal && s.policy == Policy::Manual {
                return false;
            }
            // Who left is not waited for. But who has an answer from before
            // the objective changed has to say first if it still holds.
            let all = e
                .from
                .iter()
                .all(|s| e.sealed.contains_key(s) || gone(*s) && !e.earlier.contains_key(s));
            // Words that were lost are sent again, or the person does without.
            !e.sealed.is_empty()
                && !self.now.is_lost(e)
                && (e.is_full() || (e.opens == crate::envelope::Opens::AllIn && all))
        });
        let Some(id) = full.map(|e| e.id.clone()) else {
            return false;
        };
        let who = std::mem::replace(&mut self.who, Actor::Nyx);
        // Nothing is held back, so there is nothing that can be refused.
        let done = self.open(&id, &Default::default());
        self.who = who;
        done.is_ok()
    }

    /// A point that the talk does not settle: everyone puts its position once
    /// more, in two sentences, for the person.
    pub fn end_topic(&mut self, id: &DecisionId, why: crate::turn::EndWhy) {
        self.by_rule(Body::TopicEnded { decision: id.clone(), why });
        let s = self.s();
        let Some(d) = s.decision(id) else { return };
        let asked = s.waiting(Asked::Position).is_some_and(|e| e.about.as_ref() == Some(id));
        if asked || s.word(d).is_settled() {
            return;
        }
        let from: Vec<_> = s.asked_of(d).into_iter().filter(|m| s.members().contains(m)).collect();
        if !from.is_empty() {
            let question = "The talk about this ends here, and the person decides. Say your \
                            position in two sentences, with your strongest evidence, what would \
                            change your mind, and what it costs if it is wrong.";
            self.ask_by_rule(Asked::Position, Some(id.clone()), from, question);
        }
    }
}
