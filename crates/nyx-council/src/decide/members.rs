//! The Council itself and its seats.

use crate::act::{Act, Do, Start};
use crate::actor::Actor;
use crate::blind;
use crate::decide::{Done, Work, goes_on_in_a_pause};
use crate::event::{Body, Wants};
use crate::guard;
use crate::ids::{CouncilId, SeatId, WaitId, code};
use crate::inbox::CancelWhy;
use crate::limits::{Budget, INVITATION, MAX_NOTE, MAX_SEATS, MIN_SEATS, NoWake, Policy, RingWhy};
use crate::refusal::{Code, Refusal, no};
use crate::seat::{AgentKind, Occupant, SeatState, Sure};
use crate::state::Mode;

/// Most wake-ups that can be allowed.
const MAX_WAKES: u32 = 1000;

impl Work<'_> {
    pub fn create(&mut self, start: Start) -> Done {
        guard::text("objective", &start.objective, MAX_NOTE)?;
        if !(MIN_SEATS..=MAX_SEATS).contains(&start.seats.len()) {
            return no(Code::WrongUse, "A Council has two to five seats.");
        }
        check_budget(&start.budget)?;
        if start.wake_limit > MAX_WAKES {
            return no(Code::WrongUse, "That is more wake-ups than anyone can pay for.");
        }
        let seats: Vec<_> = (0..start.seats.len()).filter_map(SeatId::nth).collect();
        let (letters, order) = if start.mode == Mode::Blind {
            blind::draw(self.ids, &seats)
        } else {
            Default::default()
        };
        let agents = start.seats.clone();
        let council = CouncilId::new(self.ids);
        self.emit(Body::Created { council, start: Box::new(start), letters, order });
        for (seat, agent) in seats.into_iter().zip(agents) {
            self.send_invitation(seat, agent);
        }
        Ok(())
    }

    fn send_invitation(&mut self, seat: SeatId, agent: AgentKind) {
        let code = code(self.ids);
        self.emit(Body::Invited { seat, agent, code, until: self.at.saturating_add(INVITATION) });
    }

    pub fn invite(&mut self, seat: SeatId, agent: Option<AgentKind>) -> Done {
        match self.s().seat(seat) {
            Some(s) if s.is_present() => {
                no(Code::WrongUse, "Someone sits there. Replace it, if that is meant.")
            }
            Some(s) => {
                // Who left comes back as someone new: its place was given up.
                let agent = agent.unwrap_or(s.agent);
                self.send_invitation(seat, agent);
                Ok(())
            }
            None => {
                let next = SeatId::nth(self.s().seats.len());
                let Some(agent) = agent.filter(|_| next == Some(seat)) else {
                    return no(Code::WrongUse, "Name the next free seat and its program.");
                };
                self.send_invitation(seat, agent);
                Ok(())
            }
        }
    }

    pub fn join(&mut self, given: &str, occupant: Occupant) -> Done {
        let seat = self.seat()?;
        let wrong = || no(Code::NotMember, "This code is not for this session, or it ran out.");
        let Some(s) = self.s().seat(seat) else {
            return wrong();
        };
        if s.is_present() && s.occupant().is_some_and(|o| o.session == occupant.session) {
            // It asks again, and is answered again.
            return Ok(());
        }
        let Some(invitation) = &s.invitation else {
            return wrong();
        };
        let fits = invitation.code.eq_ignore_ascii_case(given.trim())
            && self.at <= invitation.until
            && s.agent == occupant.agent;
        if !fits {
            return wrong();
        }
        let sure = match &self.who {
            Actor::Seat(s) => s.sure,
            _ => Sure::Typed,
        };
        self.emit(Body::JoinedIn { seat, occupant, sure });
        Ok(())
    }

    pub fn vouch(&mut self, id: &WaitId, yes: bool) -> Done {
        let found = self.s().unsure.iter().find(|u| u.id == *id).cloned();
        let Some(unsure) = found else {
            return no(Code::Unknown, "Nothing waits under this name any more.");
        };
        let kept = match &unsure.wants {
            Wants::Act(act) => goes_on_in_a_pause(&act.what),
            Wants::Seal { .. } => false,
        };
        if yes && self.now.paused && !kept {
            return no(Code::Paused, "It is paused. Let it go on, then say who that was.");
        }
        self.emit(Body::Vouched { id: id.clone(), yes });
        if !yes {
            return Ok(());
        }
        let act = match unsure.wants {
            Wants::Act(act) => act,
            Wants::Seal { envelope, hash } => match self.now.kept_apart.get(&hash) {
                Some(answer) => {
                    Act::new(Do::Seal { envelope, answer: Some(answer.clone()) }).on(&self.branch)
                }
                None => {
                    return no(Code::Unknown, "Its words are gone. It has to send them again.");
                }
            },
        };
        // For this one act it counts as known. It opens no reading.
        let person = std::mem::replace(&mut self.who, Actor::seat(unsure.seat));
        let done = self.act(act.what);
        self.who = person;
        done
    }

    pub fn replace(&mut self, seat: SeatId, agent: AgentKind) -> Done {
        let Some(s) = self.s().seat(seat) else {
            return no(Code::WrongUse, "There is no such seat.");
        };
        if s.occupants.is_empty() {
            self.send_invitation(seat, agent);
            return Ok(());
        }
        self.emit(Body::Replaced { seat, agent, why: "by the person".to_owned() });
        self.send_invitation(seat, agent);
        Ok(())
    }

    pub fn leave(&mut self, seat: SeatId) -> Done {
        if !self.s().seat(seat).is_some_and(|s| s.is_member()) {
            return no(Code::WrongUse, "Nobody sits there.");
        }
        self.emit(Body::Left { seat });
        Ok(())
    }

    pub fn lost(&mut self, seat: SeatId, why: &str) -> Done {
        if self.s().seat(seat).is_some_and(|s| s.is_present()) {
            self.emit(Body::Lost { seat, why: why.to_owned() });
        }
        Ok(())
    }

    pub fn returned(&mut self, seat: SeatId, session: &str, sure: Sure) -> Done {
        let Some(s) = self.s().seat(seat) else {
            return no(Code::NotMember, "There is no such seat.");
        };
        let same = s.occupant().is_some_and(|o| o.session == session);
        if s.state != SeatState::Gone || !same {
            return no(Code::NotMember, "This session does not hold the seat.");
        }
        self.emit(Body::Returned { seat, sure });
        Ok(())
    }

    pub fn anew(&mut self, seat: SeatId, occupant: Occupant, sure: Sure) -> Done {
        let Some(s) = self.s().seat(seat).filter(|s| s.is_present()) else {
            return no(Code::NotMember, "Nobody sits there.");
        };
        if s.occupant().is_some_and(|o| o.session == occupant.session) {
            return Ok(());
        }
        let why = "a new conversation".to_owned();
        self.emit(Body::Replaced { seat, agent: occupant.agent, why });
        self.emit(Body::JoinedIn { seat, occupant, sure });
        Ok(())
    }

    pub fn known(&mut self, seat: SeatId, sure: Sure) -> Done {
        match self.s().seat(seat) {
            Some(s) if s.sure != sure => self.emit(Body::SureChanged { seat, sure }),
            Some(_) => {}
            None => return no(Code::NotMember, "There is no such seat."),
        }
        Ok(())
    }

    pub fn objective(&mut self, text: String) -> Done {
        guard::text("objective", &text, MAX_NOTE)?;
        if self.s().objective().is_some_and(|o| o.text == text) {
            return no(Code::WrongUse, "That is the objective already.");
        }
        self.emit(Body::ObjectiveChanged { text });
        Ok(())
    }

    pub fn mode(&mut self, mode: Mode) -> Done {
        if self.s().mode == mode {
            return no(Code::WrongUse, "It is in this mode already.");
        }
        let seats: Vec<_> = self.s().members();
        let (letters, order) =
            if mode == Mode::Blind { blind::draw(self.ids, &seats) } else { Default::default() };
        self.emit(Body::ModeChanged { mode, letters, order });
        if mode == Mode::Blind {
            self.begin_blind();
        }
        Ok(())
    }

    pub fn policy(&mut self, policy: Option<Policy>, budget: Option<Budget>) -> Done {
        let now = (self.s().policy, self.s().budget.clone());
        let new = (policy.unwrap_or(now.0), budget.unwrap_or_else(|| now.1.clone()));
        check_budget(&new.1)?;
        if now == new {
            return no(Code::WrongUse, "It is so already.");
        }
        self.emit(Body::PolicyChanged { policy: new.0, budget: new.1 });
        Ok(())
    }

    pub fn wakes(
        &mut self,
        allowed: Option<bool>,
        limit: Option<u32>,
        seats: Option<Vec<SeatId>>,
    ) -> Done {
        if limit.is_some_and(|l| l > MAX_WAKES) {
            return no(Code::WrongUse, "That is more wake-ups than anyone can pay for.");
        }
        if allowed.is_none() && limit.is_none() && seats.is_none() {
            return no(Code::WrongUse, "Say what of it changes.");
        }
        self.emit(Body::WakesSet { allowed, limit, seats });
        Ok(())
    }

    pub fn pause(&mut self, interrupted: bool) -> Done {
        if interrupted {
            // Programs do not outlive NyX, in no branch.
            let branches: Vec<_> = self.now.branches.iter().map(|b| b.id.clone()).collect();
            for branch in branches {
                self.in_branch(&branch, |work| {
                    for seat in work.s().members() {
                        // Nobody who was there is missed, and who was not
                        // there is not lost once more.
                        drop(work.lost(seat, "NyX ended"));
                    }
                });
            }
        }
        if !self.now.paused {
            self.emit(Body::Paused { interrupted });
        }
        Ok(())
    }

    pub fn resume(&mut self) -> Done {
        if !self.now.paused {
            return no(Code::WrongUse, "It is not paused.");
        }
        self.emit(Body::Resumed {});
        Ok(())
    }

    pub fn close(&mut self, anyway: bool) -> Done {
        let open = self.now.branches.iter().filter(|b| !b.id.is_main() && !b.is_over());
        let open: Vec<_> = open.map(|b| b.id.clone()).collect();
        if !open.is_empty() && !anyway {
            return Err(Refusal::new(
                Code::Held,
                "Branches are open. Take over what is to stay, or close it all the same.",
            )
            .now(serde_json::json!({ "branches": open })));
        }
        let all: Vec<_> = self.now.branches.iter().map(|b| b.id.clone()).collect();
        for branch in all {
            self.in_branch(&branch, |work| work.cancel_all(CancelWhy::Closed));
        }
        self.emit(Body::Closed {});
        Ok(())
    }

    /// Nobody is asked anything any more in this branch.
    pub fn cancel_all(&mut self, why: CancelWhy) {
        let due: Vec<(SeatId, Vec<_>)> = self
            .s()
            .inbox
            .iter()
            .map(|(seat, i)| {
                (*seat, i.items.iter().filter(|i| i.is_open()).map(|i| i.id.clone()).collect())
            })
            .collect();
        for (seat, items) in due {
            if !items.is_empty() {
                self.by_rule(Body::Cancelled { seat, items, why });
            }
        }
    }

    /// A wake-up begins a turn that costs tokens. So it needs the consent of
    /// the person, and one that is left. It is on the disk before it rings:
    /// a crash can lose a bell, and never goes over the limit.
    pub fn ring(
        &mut self,
        seats: &[SeatId],
        why: RingWhy,
        cents: Option<u32>,
        used_up: bool,
    ) -> Done {
        if seats.iter().any(|s| !self.s().seat(*s).is_some_and(|s| s.is_member())) {
            return no(Code::NotMember, "Nobody sits there.");
        }
        if self.s().policy == Policy::Manual {
            return no(Code::NotAllowed, "Nobody is woken in this Council: the person goes there.");
        }
        self.now.wakes.may(seats, self.at).or_else(|why| match why {
            NoWake::NoConsent => no(Code::NotAllowed, "The person did not allow to wake them."),
            NoWake::Limit => no(Code::Limit, "All wake-ups of this Council are used."),
            NoWake::AnHour(_) => no(Code::Limit, "It was woken six times in this hour."),
        })?;
        let over = cents.zip(self.s().budget.cents).is_some_and(|(used, most)| used >= most);
        if self.used() >= 100 || over || used_up {
            return no(Code::Limit, "Another budget is used up, so nobody is woken.");
        }
        for (i, seat) in seats.iter().enumerate() {
            if seats[..i].contains(seat) {
                continue;
            }
            self.emit(Body::Rung { seat: *seat, why });
        }
        Ok(())
    }
}

fn check_budget(b: &Budget) -> Done {
    let fine = (1..=50).contains(&b.turns)
        && (1..=20).contains(&b.rounds)
        && (1..=7 * 24 * 60).contains(&b.minutes)
        && b.experiments <= 10
        && b.remind >= 1
        && b.give_up >= b.remind;
    if fine { Ok(()) } else { no(Code::WrongUse, "One of these limits makes no sense.") }
}
