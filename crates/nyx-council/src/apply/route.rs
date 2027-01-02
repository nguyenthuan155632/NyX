//! Who has to know of an event, and if an answer is due. An item has the
//! number of its event in its name, so a page in the log always means the same.

use crate::decision::Decision;
use crate::envelope::Asked;
use crate::event::{Body, Event};
use crate::ids::{DecisionId, ItemId, SeatId, TaskId};
use crate::inbox::{CancelWhy, Item, ItemState, Need, What};
use crate::limits::TALK_RESTS;
use crate::moves::waits_on;
use crate::state::State;
use crate::task::TaskState;
use crate::turn::{Turn, TurnKind};
use crate::work::{Fault, fault};

impl State {
    fn give(&mut self, event: &Event, seat: SeatId, need: Need, what: What) -> &mut Item {
        let inbox = self.inbox.entry(seat).or_default();
        let first = format!("i{}", event.seq);
        let more = inbox.items.iter().rev().take_while(|i| {
            i.id.0.strip_prefix(&first).is_some_and(|r| r.is_empty() || r.starts_with('.'))
        });
        let id = match more.count() {
            0 => first,
            n => format!("{first}.{}", n + 1),
        };
        let mut item = Item::new(ItemId(id), need, what);
        item.at = event.at;
        inbox.push(item);
        // It was just put there.
        let last = inbox.items.len() - 1;
        &mut inbox.items[last]
    }

    fn tell(&mut self, event: &Event, seats: &[SeatId], what: &What) {
        for seat in seats {
            self.give(event, *seat, Need::Read, what.clone());
        }
    }

    fn others(&self, event: &Event) -> Vec<SeatId> {
        let by = event.by.as_seat();
        self.members().into_iter().filter(|s| Some(*s) != by).collect()
    }

    /// Something that waits for a signature, standing for those of before.
    fn give_sign(&mut self, event: &Event, seat: SeatId, what: What) {
        let about = what.decision().cloned();
        let before = self.inbox.entry(seat).or_default().items.iter();
        let before: Vec<ItemId> = before
            .filter(|i| i.need == Need::Sign && i.is_due() && i.what.decision() == about.as_ref())
            .map(|i| i.id.clone())
            .collect();
        self.give(event, seat, Need::Sign, what).covers = before;
    }

    fn ask_to_sign(&mut self, event: &Event, d: &DecisionId) {
        let Some(asked) = self.decision(d).map(|d| self.asked_of(d)) else {
            return;
        };
        for seat in asked {
            self.give_sign(event, seat, What::Wording(d.clone()));
        }
    }

    /// Those that were settled and have to be said again, each once.
    fn ask_to_confirm(&mut self, event: &Event) {
        let open: Vec<(DecisionId, Vec<SeatId>)> = self
            .decisions
            .iter()
            .filter_map(|d| Some((d.id.clone(), d.confirm.as_ref()?.seats.clone())))
            .collect();
        for (id, seats) in open {
            for seat in seats {
                let asked = self.inbox.get(&seat).is_some_and(|i| {
                    i.items.iter().any(|i| i.is_due() && i.what == What::Confirm(id.clone()))
                });
                if !asked {
                    self.give_sign(event, seat, What::Confirm(id.clone()));
                }
            }
        }
    }

    /// What a seat had seen and is not asked any more it hears once. Where a
    /// newer one took its place that one says so.
    pub(super) fn tell_cancelled(
        &mut self,
        event: &Event,
        seat: SeatId,
        items: Vec<ItemId>,
        why: CancelWhy,
    ) {
        if !items.is_empty() && why != CancelWhy::Superseded {
            self.give(event, seat, Need::Read, What::Cancelled { items, why });
        }
    }

    fn done(&mut self, seat: SeatId, is: impl Fn(&Item) -> bool) {
        self.inbox.entry(seat).or_default().complete(is);
    }

    fn done_by_all(&mut self, is: impl Fn(&Item) -> bool) {
        self.inbox.values_mut().for_each(|i| i.complete(&is));
    }

    /// What `seat` published answers what was asked of it there.
    fn answered(&mut self, seat: SeatId, about: Option<&DecisionId>) {
        let turns: Vec<_> =
            self.turns.iter().filter(|t| t.about.as_ref() == about).map(|t| t.id.clone()).collect();
        self.done(seat, |i| match &i.what {
            What::Turn(id) => turns.contains(id),
            What::Point(d) | What::Reopened(d) => Some(d) == about,
            What::Note(_) => true,
            _ => false,
        });
    }

    fn route_turn(&mut self, event: &Event, turn: &Turn) {
        if let Some(seat) = turn.by.as_seat() {
            self.answered(seat, turn.about.as_ref());
            if turn.assigned {
                let sides: Vec<_> = self
                    .envelopes
                    .iter()
                    .filter(|e| e.asks == Asked::Sides && e.about == turn.about)
                    .map(|e| e.id.clone())
                    .collect();
                self.done(seat, |i| matches!(&i.what, What::Asked(e) if sides.contains(e)));
            }
        }
        if turn.kind == TurnKind::GoOn && turn.text.is_empty() {
            let Some(next) = self.talk.next.or_else(|| self.members().first().copied()) else {
                return;
            };
            self.ask_turn(event, next, turn);
            return;
        }
        let next = match &turn.about {
            Some(d) => self.topics.get(d).and_then(|t| t.next),
            None => self.talk.next,
        };
        let rests = turn.about.is_none() && self.talk.since_person >= TALK_RESTS;
        for seat in self.others(event) {
            // A word of the person to all waits for an answer of each.
            let asked = next == Some(seat) || (next.is_none() && turn.by.is_person());
            let need = if asked && !rests && !turn.assigned { Need::Answer } else { Need::Read };
            let what = What::Turn(turn.id.clone());
            if need == Need::Answer {
                self.ask_turn(event, seat, turn);
            } else {
                self.give(event, seat, need, what);
            }
        }
    }

    /// Within a topic only one turn at a time waits for a seat, and over all
    /// topics only one is to be answered now.
    fn ask_turn(&mut self, event: &Event, seat: SeatId, turn: &Turn) {
        // The id says the topic: a long talk is not walked for each word.
        let topic = super::topic_of(&turn.id).0;
        let same = |i: &Item| i.what.turn().is_some_and(|t| super::topic_of(t).0 == topic);
        let inbox = self.inbox.entry(seat).or_default();
        let old: Vec<ItemId> =
            inbox.items.iter().filter(|i| i.is_open() && same(i)).map(|i| i.id.clone()).collect();
        // One of another topic waits, but for a word of the person.
        let mut other = inbox
            .items
            .iter_mut()
            .filter(|i| i.is_due() && i.what.turn().is_some() && !old.contains(&i.id));
        let first = other.next();
        let behind = first.is_some() && !turn.by.is_person();
        if let Some(first) = first.filter(|_| !behind) {
            first.behind = true;
        }
        let item = self.give(event, seat, Need::Answer, What::Turn(turn.id.clone()));
        (item.covers, item.behind) = (old, behind);
    }

    pub(super) fn route(&mut self, event: &Event) {
        let others = self.others(event);
        match &event.body {
            Body::ObjectiveChanged { .. } => {
                self.tell(event, &others, &What::Objective);
                let closed: Vec<_> = self
                    .envelopes
                    .iter()
                    .filter(|e| e.is_closed() && !e.earlier.is_empty())
                    .map(|e| (e.id.clone(), e.earlier.keys().copied().collect::<Vec<_>>()))
                    .collect();
                for (id, seats) in closed {
                    for seat in seats {
                        self.give(event, seat, Need::Answer, What::Asked(id.clone()));
                    }
                }
                self.ask_to_confirm(event);
            }
            Body::AskedFor { id, asks, from, .. } if *asks != Asked::Judgement => {
                for seat in from {
                    self.give(event, *seat, Need::Answer, What::Asked(id.clone()));
                }
            }
            Body::SealedUp { envelope, seat: Some(seat), .. } => {
                self.done(*seat, |i| {
                    matches!(&i.what, What::Asked(e) if e == envelope)
                        || matches!(i.what, What::Note(_))
                });
            }
            Body::OpenedUp { envelope, answers, dropped, .. } => {
                if self.envelope(envelope).is_some_and(|e| e.asks == Asked::Whose) {
                    self.give_back(event);
                }
                // Who did not answer is not asked any more.
                self.done_by_all(|i| matches!(&i.what, What::Asked(e) if e == envelope));
                // Sides were taken in turns: there is nothing in it to read.
                if !dropped && !answers.is_empty() {
                    self.tell(event, &others, &What::Opened(envelope.clone()));
                }
            }
            Body::DecisionAdded { id, wording, suggested, claims, parents, turn, .. } => {
                if *suggested {
                    self.tell(event, &others, &What::Point(id.clone()));
                } else if wording.is_some() {
                    self.ask_to_sign(event, id);
                } else {
                    // Who said it first begins, as the older claim stands
                    // first; of a point of the person, whoever comes first.
                    let said = turn.as_ref().and_then(|t| self.turn(t)?.by.as_seat());
                    let older = parents.first().and_then(|p| self.claim(p)).map(|c| c.0);
                    let claimed = older.or(claims.keys().next().copied());
                    let first = said.or(claimed).or(others.first().copied());
                    for seat in self.others(event) {
                        let need = if Some(seat) == first { Need::Answer } else { Need::Read };
                        self.give(event, seat, need, What::Point(id.clone()));
                    }
                }
            }
            Body::Reworded { decision, .. } => {
                let same = self
                    .decision(decision)
                    .is_some_and(|d| d.now().is_none_or(|r| r.at != event.seq));
                if same {
                    self.tell(event, &others, &What::Linked(decision.clone()));
                } else {
                    if let Some(seat) = event.by.as_seat() {
                        self.answered(seat, Some(decision));
                    }
                    self.ask_to_sign(event, decision);
                    self.ask_to_confirm(event);
                }
            }
            Body::Split { decision, .. } | Body::ReplacedBy { decision, .. } => {
                self.tell(event, &others, &What::Linked(decision.clone()));
                self.ask_to_confirm(event);
            }
            Body::Linked { decision, rests_on, .. } => {
                if rests_on.is_some() {
                    self.ask_to_confirm(event);
                }
                self.tell(event, &others, &What::Linked(decision.clone()));
            }
            Body::Stood { decision, .. } => {
                let Some(seat) = event.by.as_seat() else {
                    return;
                };
                let stands = |i: &Item| match &i.what {
                    What::Wording(d) | What::Confirm(d) | What::Reopened(d) => d == decision,
                    What::Note(_) => true,
                    _ => false,
                };
                self.done(seat, stands);
                let what = if self.is_settled(decision) {
                    What::Settled(decision.clone())
                } else {
                    What::Stood { decision: decision.clone(), seat }
                };
                self.tell(event, &others, &what);
            }
            Body::Ruled { decision, later, .. } => {
                let what = if *later {
                    What::Later(decision.clone())
                } else {
                    What::Ruled(decision.clone())
                };
                self.tell(event, &others, &what);
            }
            Body::Confirmed { decision, .. } => {
                self.tell(event, &others, &What::Settled(decision.clone()));
            }
            Body::Reopened { decision, .. } => {
                let asked = self.decision(decision).map(|d| self.asked_of(d)).unwrap_or_default();
                for seat in asked.into_iter().filter(|s| Some(*s) != event.by.as_seat()) {
                    self.give(event, seat, Need::Answer, What::Reopened(decision.clone()));
                }
            }
            Body::Tripped { decision, .. } => {
                self.tell(event, &others, &What::Shaken(decision.clone()));
            }
            Body::TakenOver { into, rival: Some(_), .. } => {
                self.tell(event, &others, &What::Linked(into.clone()));
            }
            Body::Said { turn } => self.route_turn(event, turn),
            Body::Noted { id, seat, asks: false, text: Some(_), .. } => {
                self.give(event, *seat, Need::Answer, What::Note(id.clone())).private = true;
            }
            Body::Published { id, .. } => {
                let what = if id.starts_with('w') {
                    What::Shared(id.as_str().into())
                } else {
                    What::Evidence(id.as_str().into())
                };
                self.tell(event, &others, &what);
            }
            Body::Frozen { decision, .. } => {
                self.tell(event, &others, &What::Frozen(decision.clone()));
            }
            Body::TopicEnded { decision, .. } => {
                let all = self.members();
                self.done_by_all(
                    |i| matches!(&i.what, What::Point(d) | What::Reopened(d) if d == decision),
                );
                self.tell(event, &all, &What::Ended(decision.clone()));
            }
            Body::Attached { evidence } if !evidence.private => {
                if evidence.checks.is_some() {
                    self.done_by_all(|i| i.what == What::Checks);
                    self.give_back(event);
                }
                self.tell(event, &others, &What::Evidence(evidence.id.clone()));
            }
            Body::ExperimentDrafted { experiment } => {
                for seat in self.experimenters(&experiment.about) {
                    self.give(event, seat, Need::Sign, What::Experiment(experiment.id.clone()));
                }
            }
            Body::ExperimentSigned { id, seat, .. } => {
                self.done(*seat, |i| i.what == What::Experiment(id.clone()));
                let all = self.experiment(id).map(|x| self.experimenters(&x.about).len());
                if self.experiment(id).map(|x| x.signed.len()) == all {
                    self.tell(event, &others, &What::Experiment(id.clone()));
                }
            }
            Body::ExperimentEnded { id, .. } => {
                self.tell(event, &others, &What::Experiment(id.clone()));
            }
            Body::Lost { seat, .. } | Body::Left { seat } | Body::Replaced { seat, .. } => {
                let here: Vec<_> = self.members().into_iter().filter(|s| s != seat).collect();
                self.tell(event, &here, &What::Gone(*seat));
            }
            Body::JoinedIn { seat, .. } | Body::Returned { seat, .. } => {
                let again = self.seat(*seat).is_some_and(|s| s.occupants.len() > 1);
                if again || matches!(event.body, Body::Returned { .. }) {
                    let here: Vec<_> = self.members().into_iter().filter(|s| s != seat).collect();
                    self.tell(event, &here, &What::Back(*seat));
                }
            }
            _ => self.route_build(event, &others),
        }
    }

    /// The checks failed: who made it repairs it.
    fn give_back(&mut self, event: &Event) {
        let Some(Fault::Of(tasks)) = fault(self) else { return };
        for task in tasks {
            if let Some(owner) = self.task(&task).and_then(|t| t.owner) {
                let what = What::Repair { review: String::new(), task };
                self.give(event, owner, Need::Do, what);
            }
        }
    }

    fn experimenters(&self, about: &DecisionId) -> Vec<SeatId> {
        self.decision(about).map_or_else(|| self.members(), |d: &Decision| self.asked_of(d))
    }

    fn route_build(&mut self, event: &Event, others: &[SeatId]) {
        match &event.body {
            Body::TaskChanged { task, state: TaskState::Done | TaskState::Dropped, .. } => {
                self.done_by_all(|i| match &i.what {
                    What::Task(t) | What::Conflict(t) => t == task,
                    What::Repair { task: t, .. } => t == task,
                    _ => false,
                });
                self.tell(event, others, &What::TaskDone(task.clone()));
            }
            Body::Strayed { task, .. } => {
                if let Some(owner) = self.task(task).and_then(|t| t.owner) {
                    self.give(event, owner, Need::Read, What::Strayed(task.clone()));
                }
            }
            Body::Approved { .. } | Body::Renewed { .. } => {
                self.tell(event, others, &What::Approved);
            }
            Body::TargetMoved { .. } | Body::TargetNamed { .. } => {
                self.tell(event, others, &What::Target);
            }
            Body::JoinBegan { .. } => self.done_by_all(|i| {
                matches!(i.what, What::Conflict(_) | What::Repair { .. } | What::Checks)
            }),
            Body::JoinEnded { commit: Some(_), .. } => {
                if self.checks.is_empty() {
                    return;
                }
                // One is enough to run the checks; it is whoever is there.
                let here = self.seats.iter().find(|s| s.is_present()).map(|s| s.id);
                if let Some(seat) = here {
                    self.give(event, seat, Need::Do, What::Checks);
                }
            }
            Body::JoinEnded { commit: None, repairs: Some(seat), .. } => {
                let mine = |t: &&crate::task::Task| t.owner == Some(*seat);
                if let Some(task) = self.tasks.iter().filter(mine).map(|t| t.id.clone()).next_back()
                {
                    self.give(event, *seat, Need::Do, What::Conflict(task));
                }
            }
            Body::ReviewBegan { review, task, by } => {
                let what = What::Review { review: review.clone(), task: task.clone() };
                self.give(event, *by, Need::Do, what);
            }
            Body::ReviewEnded { review, .. } => {
                self.done_by_all(
                    |i| matches!(&i.what, What::Review { review: r, .. } if r == review),
                );
                // Nobody hears what was found before all are done.
                if self.reviews.iter().any(|r| r.open.is_none()) {
                    return;
                }
                let open: Vec<_> =
                    self.reviews.iter().filter(|r| r.open.unwrap_or(0) > 0).cloned().collect();
                for r in open {
                    if let Some(owner) = self.task(&r.task).and_then(|t| t.owner) {
                        let what = What::Repair { review: r.review, task: r.task };
                        self.give(event, owner, Need::Do, what);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn tell_held(&mut self, event: &Event, task: &TaskId) {
        if let Some(owner) = self.task(task).and_then(|t| t.owner) {
            self.give(event, owner, Need::Read, What::Held(task.clone()));
        }
    }

    /// It was held, and goes on. What it has to do was never answered, so it is
    /// enough to say that the way is free.
    pub(super) fn tell_goes_on(&mut self, event: &Event, task: &TaskId) {
        if let Some(owner) = self.task(task).and_then(|t| t.owner) {
            self.give(event, owner, Need::Read, What::Task(task.clone()));
        }
    }

    /// The turn that waits behind one that was answered comes to the front: the
    /// person's first, then that on which the most depends, then the oldest.
    pub(super) fn next_turns(&mut self, event: &Event) {
        for seat in self.members() {
            let Some(inbox) = self.inbox.get(&seat).filter(|i| i.turn().is_none()) else {
                continue;
            };
            let waits = inbox.items.iter().filter(|i| i.behind && i.is_open());
            let order = waits.map(|i| {
                let turn = i.what.turn().and_then(|t| self.turn(t));
                let by_person = turn.is_some_and(|t| t.by.is_person());
                let about = turn.and_then(|t| t.about.as_ref());
                (by_person, about.map_or(0, |d| waits_on(self, d).count()), i.id.clone())
            });
            // `max` takes the last of those that are the same.
            let Some((.., id)) = order.rev().max_by_key(|(p, n, _)| (*p, *n)) else {
                continue;
            };
            let inbox = self.inbox.entry(seat).or_default();
            for item in inbox.items.iter_mut().filter(|i| i.id == id) {
                (item.behind, item.turned, item.at) = (false, event.seq, event.at);
                (item.state, item.typed) = (ItemState::Available, ItemState::Available);
            }
        }
    }

    /// A task that may begin, once.
    pub(super) fn tell_ready(&mut self, event: &Event, task: &TaskId) {
        let Some(owner) = self.task(task).and_then(|t| t.owner) else {
            return;
        };
        let what = What::Task(task.clone());
        let known = self
            .inbox
            .get(&owner)
            .is_some_and(|i| i.items.iter().any(|i| i.is_due() && i.what == what));
        if !known {
            self.give(event, owner, Need::Do, what);
        }
    }
}
