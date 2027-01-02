//! Who sits where.

use std::collections::BTreeMap;

use crate::act::Start;
use crate::blind::Blind;
use crate::event::{Body, Event};
use crate::ids::SeatId;
use crate::seat::{Invitation, Seat, SeatState, Sure};
use crate::state::{Objective, State, Unsure};

impl State {
    pub(super) fn begin(&mut self, start: &Start, event: &Event) {
        self.mode = start.mode;
        self.policy = start.policy;
        self.budget = start.budget.clone();
        self.commits_for_seats = start.commits_for_seats;
        self.ground = start.ground.clone();
        self.objective = vec![Objective { n: 1, text: start.objective.clone(), at: event.seq }];
        self.seats = start
            .seats
            .iter()
            .enumerate()
            .filter_map(|(n, agent)| {
                Some(Seat {
                    id: SeatId::nth(n)?,
                    agent: *agent,
                    state: SeatState::Invited,
                    occupants: Vec::new(),
                    sure: Sure::Client,
                    invitation: None,
                })
            })
            .collect();
    }

    pub(super) fn set_blind(&mut self, letters: &BTreeMap<SeatId, String>, order: &[SeatId]) {
        if !letters.is_empty() {
            self.blind =
                Some(Blind { letters: letters.clone(), order: order.to_vec(), judged: Vec::new() });
        }
    }

    fn seat_mut(&mut self, id: SeatId, change: impl FnOnce(&mut Seat)) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.id == id) {
            change(seat);
        }
    }

    pub(super) fn apply_members(&mut self, event: &Event) {
        match &event.body {
            Body::Invited { seat, agent, code, until } => {
                if self.seat(*seat).is_none() {
                    self.seats.push(Seat {
                        id: *seat,
                        agent: *agent,
                        state: SeatState::Invited,
                        occupants: Vec::new(),
                        sure: Sure::Client,
                        invitation: None,
                    });
                }
                self.seat_mut(*seat, |s| {
                    s.agent = *agent;
                    s.invitation = Some(Invitation { code: code.clone(), until: *until });
                    if s.state == SeatState::Left {
                        s.state = SeatState::Invited;
                    }
                });
            }
            Body::JoinedIn { seat, occupant, sure } => {
                let mut occupant = occupant.clone();
                occupant.since = event.at;
                let again = self.seat(*seat).is_some_and(|s| !s.occupants.is_empty());
                self.seat_mut(*seat, |s| {
                    s.occupants.push(occupant);
                    s.state = SeatState::Present;
                    s.sure = *sure;
                    s.invitation = None;
                });
                if again {
                    self.inbox.entry(*seat).or_default().anew();
                }
            }
            Body::SureChanged { seat, sure } => self.seat_mut(*seat, |s| s.sure = *sure),
            Body::Unsure { id, seat, wants } => self.unsure.push(Unsure {
                id: id.clone(),
                seat: *seat,
                wants: (**wants).clone(),
                at: event.seq,
            }),
            Body::Vouched { id, .. } => self.unsure.retain(|u| u.id != *id),
            Body::Lost { seat, .. } => {
                self.seat_mut(*seat, |s| s.state = SeatState::Gone);
                self.takes_back_its_turn(*seat);
            }
            Body::Returned { seat, sure } => self.seat_mut(*seat, |s| {
                s.state = SeatState::Present;
                s.sure = *sure;
            }),
            Body::Replaced { seat, agent, .. } => {
                // Its successor did not sign: what was open needs a new word,
                // what was settled stays.
                self.take_back_open(*seat);
                self.seat_mut(*seat, |s| {
                    s.agent = *agent;
                    s.state = SeatState::Invited;
                    s.invitation = None;
                });
                self.unsure.retain(|u| u.seat != *seat);
                self.takes_back_its_turn(*seat);
            }
            Body::Left { seat } => {
                self.seat_mut(*seat, |s| {
                    s.state = SeatState::Left;
                    s.invitation = None;
                });
                self.unsure.retain(|u| u.seat != *seat);
                self.takes_back_its_turn(*seat);
                for d in &mut self.decisions {
                    let confirm = d.confirm.as_mut();
                    let empty = confirm.is_some_and(|c| {
                        c.seats.retain(|s| s != seat);
                        c.seats.is_empty() && !c.person
                    });
                    // Nobody is left who could say that it holds.
                    if empty {
                        d.confirm = Some(crate::decision::Confirm {
                            why: "who signed it has left".to_owned(),
                            seats: Vec::new(),
                            person: true,
                        });
                    }
                }
                let inbox = self.inbox.entry(*seat).or_default();
                (inbox.open, inbox.typed) = (None, None);
            }
            _ => {}
        }
    }

    /// What `seat` signed counts no more where nothing is settled yet.
    pub(super) fn take_back_open(&mut self, seat: SeatId) {
        let open = self.decisions.iter().filter(|d| !self.word(d).is_settled());
        let open: Vec<_> = open.map(|d| d.id.clone()).collect();
        for d in self.decisions.iter_mut().filter(|d| open.contains(&d.id)) {
            for s in d.stances.iter_mut().filter(|s| s.seat == seat) {
                s.void = true;
            }
        }
    }

    fn takes_back_its_turn(&mut self, seat: SeatId) {
        for topic in self.topics.values_mut().filter(|t| t.next == Some(seat)) {
            topic.next = None;
        }
        if self.talk.next == Some(seat) {
            self.talk.next = None;
        }
        for x in self.experiments.iter_mut().filter(|x| x.running == Some(seat)) {
            x.running = None;
        }
    }
}
