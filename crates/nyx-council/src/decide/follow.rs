//! What follows by rule from what was just done, and pages of the inbox.

use std::collections::BTreeMap;

use crate::actor::Actor;
use crate::decide::{Done, Work};
use crate::envelope::Asked;
use crate::event::Body;
use crate::ids::{DecisionId, ItemId, PageId, SeatId};
use crate::inbox::{CancelWhy, What};
use crate::limits::NOTHING_NEW;
use crate::refusal::Refusal;
use crate::state::Phase;
use crate::turn::{EndWhy, TurnKind};
use crate::visible::Reader;

/// Steps that can follow from one act. There are never that many; but a rule
/// that is wrong must not hang the app.
const STEPS: usize = 40;

impl Work<'_> {
    pub fn follow(&mut self) -> Result<(), Refusal> {
        let quiet = self.events.iter().all(|e| {
            matches!(e.body, Body::Delivered { .. } | Body::Acknowledged { .. } | Body::Rung { .. })
        });
        if quiet || self.now.closed {
            return Ok(());
        }
        let mut branches: Vec<_> = self.events.iter().map(|e| e.branch.clone()).collect();
        // A session that came or went did so in all branches it talks in.
        branches.extend(self.now.branches.iter().map(|b| b.id.clone()).filter(|b| {
            self.now.branch(b).is_some_and(|b| !b.is_over())
                && self.events.iter().any(|e| {
                    matches!(
                        e.body,
                        Body::JoinedIn { .. } | Body::Left { .. } | Body::Replaced { .. }
                    )
                })
        }));
        branches.sort();
        branches.dedup();
        for branch in branches {
            self.in_branch(&branch, |work| {
                for _ in 0..STEPS {
                    let more = work.end_topics()
                        || work.give_up_the_cut()
                        || work.open_full()
                        || work.renew()
                        || work.next_phase();
                    if !more {
                        break;
                    }
                }
                work.clear_up();
            });
        }
        Ok(())
    }

    /// How the work is cut is asked of a whole plan, and only as long as nobody
    /// has said it.
    fn give_up_the_cut(&mut self) -> bool {
        let s = self.s();
        let over = s.phase == Phase::Talking || !s.tasks.is_empty();
        let Some(id) = s.waiting(Asked::Split).filter(|_| over).map(|e| e.id.clone()) else {
            return false;
        };
        let who = std::mem::replace(&mut self.who, Actor::Nyx);
        // It is closed, or it would not have been found.
        let done = self.give_up(&id).is_ok();
        self.who = who;
        done
    }

    /// Ends the talk about a point by its limits.
    fn end_topics(&mut self) -> bool {
        let said = self.events.iter().rev().find_map(|e| match &e.body {
            Body::Said { turn } if e.branch == self.branch => Some(turn.clone()),
            _ => None,
        });
        let Some(turn) = said.filter(|t| !t.by.is_person() && !t.assigned) else {
            return false;
        };
        let Some(id) = &turn.about else { return false };
        let s = self.s();
        let topic = s.topic(id);
        let Some(d) = s.decision(id) else {
            return false;
        };
        if topic.ended.is_some() {
            return false;
        }
        let same = s.turns.iter().rev().skip(1).any(|t| {
            t.about == turn.about
                && t.by == turn.by
                && crate::guard::same_words(&t.text, &turn.text)
        });
        let most = self.turns_in(id);
        let here = |seat: &SeatId| s.seat(*seat).is_some_and(|s| s.is_present());
        let used = |seat: &SeatId| topic.used.get(seat).copied().unwrap_or(0) >= most;
        let why = if topic.nothing >= NOTHING_NEW {
            EndWhy::NothingNew
        } else if same {
            EndWhy::SameText
        } else if s.asked_of(d).iter().filter(|s| here(s)).all(used) {
            EndWhy::Turns
        } else {
            return false;
        };
        let id = id.clone();
        self.end_topic(&id, why);
        true
    }

    /// Takes back what nobody has to answer any more.
    fn clear_up(&mut self) {
        let s = self.s();
        let over = |id: &DecisionId| {
            s.decision(id).is_some_and(|d| {
                let word = s.word(d);
                word.is_settled() || d.later || !s.is_in_plan(d) && !d.suggested
            })
        };
        let about = |turn: &crate::ids::TurnId| s.turn(turn).and_then(|t| t.about.as_ref());
        let mut out: BTreeMap<(SeatId, u8), Vec<ItemId>> = BTreeMap::new();
        for (seat, inbox) in &s.inbox {
            let newer: Vec<&ItemId> =
                inbox.items.iter().filter(|i| i.is_open()).flat_map(|i| &i.covers).collect();
            for item in inbox.items.iter().filter(|i| i.is_open()) {
                let why = if newer.contains(&&item.id) {
                    Some(CancelWhy::Superseded)
                } else {
                    match &item.what {
                        What::Wording(d) | What::Point(d) | What::Reopened(d) if over(d) => {
                            Some(CancelWhy::Decided)
                        }
                        What::Confirm(d) => {
                            let waits = s.decision(d).and_then(|d| d.confirm.as_ref());
                            let asked = waits.is_some_and(|c| c.seats.contains(seat));
                            (!asked).then_some(CancelWhy::NotNeeded)
                        }
                        What::Turn(t) => match about(t) {
                            Some(d) if over(d) => Some(CancelWhy::Decided),
                            Some(d) if s.topic(d).ended.is_some() => Some(CancelWhy::NotNeeded),
                            None if s.turn(t).is_none_or(|t| t.kind != TurnKind::GoOn)
                                && s.talk.since_person >= crate::limits::TALK_RESTS =>
                            {
                                Some(CancelWhy::NotNeeded)
                            }
                            _ => None,
                        },
                        What::Experiment(x) => s
                            .experiment(x)
                            .is_some_and(|x| x.running.is_some() || x.is_over())
                            .then_some(CancelWhy::NotNeeded),
                        _ => None,
                    }
                };
                if let Some(why) = why {
                    out.entry((*seat, why as u8)).or_default().push(item.id.clone());
                }
            }
        }
        for ((seat, why), items) in out {
            let all = [CancelWhy::Superseded, CancelWhy::Decided, CancelWhy::NotNeeded];
            let why = all.into_iter().find(|w| *w as u8 == why).unwrap_or(CancelWhy::NotNeeded);
            self.by_rule(Body::Cancelled { seat, items, why });
        }
    }

    /// The page that is open, once more; or the next one. Asking marks nothing
    /// as read.
    pub fn inbox(&mut self, ack: Option<PageId>) -> Done {
        if let Some(page) = ack {
            self.ack(&page)?;
        }
        let seat = self.seat()?;
        let Some((typed, reader)) = self.lane(seat) else {
            return Ok(());
        };
        let Some(visible) = self.now.visible_to(&self.branch, reader) else {
            return Ok(());
        };
        let inbox = crate::wire::inbox(&visible);
        // One in which all is answered is not given again.
        let (page, items) = match inbox.page(typed).filter(|p| inbox.is_live(p, typed)) {
            Some(page) => (page.id.clone(), page.items.clone()),
            None => {
                let items = inbox.pick(typed, |item| crate::wire::size(&visible, item));
                if items.is_empty() {
                    return Ok(());
                }
                let lane = if typed { "w" } else { "" };
                (PageId(format!("pg_{}{seat}{lane}", self.now.seq + 1)), items)
            }
        };
        self.emit(Body::Delivered { seat, page, items, typed });
        Ok(())
    }

    /// A page belongs to one binding: who is known by its own word only has
    /// other pages than the seat itself. One that is not open is not asked
    /// about: it was acknowledged before.
    pub fn ack(&mut self, page: &PageId) -> Done {
        let seat = self.seat()?;
        let Some((typed, _)) = self.lane(seat) else {
            return Ok(());
        };
        let open = self.s().inbox.get(&seat).and_then(|i| i.page(typed));
        if open.is_some_and(|p| p.id == *page) {
            self.emit(Body::Acknowledged { seat, page: page.clone(), typed });
        }
        Ok(())
    }

    fn lane(&self, seat: SeatId) -> Option<(bool, Reader)> {
        let crate::Actor::Seat(speaker) = &self.who else {
            return None;
        };
        let known = speaker.sure.is_sure() && self.s().seat(seat).is_some_and(|s| s.sure.is_sure());
        Some((!known, Reader::Seat(seat, speaker.sure)))
    }
}
