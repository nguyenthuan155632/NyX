//! Turns, notes and envelopes: who has the turn, and what was used up.

use crate::envelope::{Answer, Asked, Sealed};
use crate::event::{Body, Event};
use crate::ids::{DecisionId, SeatId};
use crate::state::State;
use crate::turn::{Brings, Note, Turn};

impl State {
    /// Who writes after `author` when nobody is addressed: the other one; of
    /// several, who has waited longest.
    fn waited_longest(&self, about: Option<&DecisionId>, author: SeatId) -> Option<SeatId> {
        let circle = match about.and_then(|d| self.decision(d)) {
            Some(d) => self.asked_of(d),
            None => self.members(),
        };
        let here = |s: &SeatId| self.seat(*s).is_some_and(|s| s.is_present());
        circle.into_iter().filter(|s| *s != author && here(s)).min_by_key(|s| {
            let last = self.turns.iter().rev();
            let mut last = last.filter(|t| t.about.as_ref() == about && t.by.as_seat() == Some(*s));
            (last.next().map_or(0, |t| t.at), *s)
        })
    }

    fn say(&mut self, event: &Event, turn: &Turn) {
        let mut turn = turn.clone();
        (turn.at, turn.time) = (event.seq, event.at);
        let author = turn.by.as_seat();
        let next = match author {
            Some(seat) => turn
                .to
                .filter(|t| *t != seat)
                .or_else(|| self.waited_longest(turn.about.as_ref(), seat)),
            None => turn.to,
        };
        match &turn.about {
            Some(about) => {
                let topic = self.topics.entry(about.clone()).or_default();
                match author {
                    Some(seat) => {
                        *topic.used.entry(seat).or_default() += 1;
                        let nothing = turn.brings == Brings::Nothing && !turn.assigned;
                        topic.nothing = if nothing { topic.nothing + 1 } else { 0 };
                        topic.sides.retain(|s| *s != seat || !turn.assigned);
                    }
                    None => {
                        topic.used.clear();
                        topic.nothing = 0;
                        topic.ended = None;
                    }
                }
                topic.next = next;
            }
            None => {
                self.talk.since_person =
                    if author.is_some() { self.talk.since_person + 1 } else { 0 };
                self.talk.next = next;
            }
        }
        self.turns.push(turn);
    }

    pub(super) fn apply_talk(&mut self, event: &Event) {
        match &event.body {
            Body::Said { turn } => self.say(event, turn),
            Body::Marked { turn, idea } => {
                if let Some(t) = self.turns.iter_mut().find(|t| t.id == *turn) {
                    t.idea = *idea;
                }
            }
            Body::Noted { id, seat, asks, text, about } => {
                let occupant = self.seat(*seat).map_or(0, |s| s.who());
                self.notes.push(Note {
                    id: id.clone(),
                    seat: *seat,
                    asks: *asks,
                    text: text.clone(),
                    about: about.clone(),
                    shared: None,
                    occupant,
                    at: event.seq,
                });
            }
            Body::Published { id, text } => {
                if let Some(note) = self.notes.iter_mut().find(|n| n.id.as_str() == id) {
                    let new = text.clone().or_else(|| note.text.clone());
                    // What all have read once stays theirs.
                    note.shared = match (note.shared.take(), new) {
                        (Some(old), Some(new)) if old.contains(&new) => Some(old),
                        (Some(old), Some(new)) if !new.contains(&old) => {
                            Some(format!("{old}\n{new}"))
                        }
                        (old, new) => new.or(old),
                    };
                }
                if let Some(e) = self.evidence.iter_mut().find(|e| e.id.as_str() == id) {
                    e.private = false;
                }
            }
            Body::Frozen { decision, on } => match decision {
                Some(d) => self.topics.entry(d.clone()).or_default().frozen = *on,
                None => self.frozen = *on,
            },
            Body::TopicEnded { decision, why } => {
                let topic = self.topics.entry(decision.clone()).or_default();
                topic.ended = Some(*why);
                topic.next = None;
            }
            _ => {}
        }
    }

    /// What an envelope does to the topic it is about.
    pub(super) fn was_asked(&mut self, asks: Asked, about: Option<&DecisionId>, from: &[SeatId]) {
        let Some(about) = about else { return };
        let topic = self.topics.entry(about.clone()).or_default();
        match asks {
            Asked::Sides => {
                topic.sides = from.to_vec();
                topic.switched = true;
            }
            Asked::Opinion => topic.rounds += 1,
            Asked::Objection => {
                // They talk again, two turns each.
                topic.third = true;
                topic.ended = None;
                topic.nothing = 0;
                topic.used.clear();
            }
            _ => {}
        }
    }

    pub(super) fn was_sealed(&mut self, event: &Event) {
        let Body::SealedUp { envelope, seat, hash, knew, answer } = &event.body else {
            return;
        };
        let objective = self.objective_n();
        if let Some(Answer::Judgement { winner, why }) = answer.as_deref()
            && let Some(blind) = &mut self.blind
        {
            blind.judged.push((winner.clone(), why.clone()));
        }
        let Some(e) = self.envelopes.iter_mut().find(|e| e.id == *envelope) else {
            return;
        };
        if let Some(seat) = seat {
            let before = e.sealed.get(seat).or_else(|| e.earlier.get(seat));
            let again = before.map_or(0, |s| s.again + 1);
            e.earlier.remove(seat);
            e.sealed.insert(
                *seat,
                Sealed { hash: hash.clone(), knew: *knew, objective, again, at: event.seq },
            );
        }
    }
}
