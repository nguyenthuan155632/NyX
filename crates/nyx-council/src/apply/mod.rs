//! What each event does to the state. There are no rules in here: what stands
//! in the log happened.

mod build;
mod fork;
mod members;
mod plan;
mod route;
mod talk;

use std::sync::Arc;

use crate::branch::BranchState;
use crate::council::{Council, Counts};
use crate::envelope::{Asked, Envelope, Opened};
use crate::event::{Body, Event};
use crate::evidence::Experiment;
use crate::ids::{BranchId, TurnId};
use crate::limits::{Rung, Wakes};
use crate::state::{Objective, State};

pub(crate) fn event(council: &mut Council, event: &Event) {
    let head = &mut council.head;
    head.seq = event.seq;
    head.ops.entry(event.op.clone()).or_insert(event.seq);
    count(&mut head.counts, &event.body);
    let mut touched = vec![event.branch.clone()];
    match &event.body {
        Body::Created { council: id, start, .. } => {
            head.id = id.clone();
            head.wakes =
                Wakes { allowed: start.wakes, limit: start.wake_limit, ..Wakes::default() };
            head.worked.go_on(event.at);
            head.start = Some(start.clone());
        }
        Body::WakesSet { allowed, limit, seats } => {
            head.wakes.allowed = allowed.unwrap_or(head.wakes.allowed);
            head.wakes.limit = limit.unwrap_or(head.wakes.limit);
            if let Some(seats) = seats {
                head.wakes.seats = seats.clone();
            }
            // Asked again, and answered.
            if *allowed == Some(true) || seats.is_some() {
                head.wakes.new.clear();
            }
        }
        Body::Rung { seat, why } => head.wakes.used.push(Rung {
            seat: *seat,
            branch: event.branch.clone(),
            why: *why,
            at: event.seq,
            time: event.at,
        }),
        Body::Paused { interrupted } => {
            head.paused = true;
            head.interrupted = *interrupted;
            head.worked.stop(event.at);
        }
        Body::Resumed {} => {
            (head.paused, head.interrupted) = (false, false);
            head.worked.go_on(event.at);
        }
        Body::Closed {} => {
            head.closed = true;
            head.worked.stop(event.at);
        }
        Body::Replaced { seat, .. } => {
            if !head.wakes.new.contains(seat) {
                head.wakes.new.push(*seat);
            }
            touched = head.sharing(&event.branch, *seat);
        }
        Body::Invited { seat, .. }
        | Body::JoinedIn { seat, .. }
        | Body::SureChanged { seat, .. }
        | Body::Lost { seat, .. }
        | Body::Returned { seat, .. }
        | Body::Left { seat } => touched = head.sharing(&event.branch, *seat),
        Body::Forked { fork } => {
            let wanted = council.only.as_ref().is_none_or(|o| o.contains(&fork.id));
            let state = if wanted { fork::state(council, fork) } else { State::default() };
            council.head.states.insert(fork.id.clone(), Arc::new(state));
            council.head.branches.push(fork.clone());
        }
        Body::BranchRested { id, rests } => {
            let state = if *rests { BranchState::Resting } else { BranchState::Open };
            set_branch(council, id, state);
        }
        Body::BranchArchived { id, why, merged } => {
            let state =
                if *merged { BranchState::Merged } else { BranchState::Archived(why.clone()) };
            set_branch(council, id, state);
        }
        _ => {}
    }
    for id in touched {
        if let Some(state) = council.head.states.get_mut(&id) {
            Arc::make_mut(state).apply(event);
        }
    }
}

fn set_branch(council: &mut Council, id: &BranchId, state: BranchState) {
    if let Some(branch) = council.head.branches.iter_mut().find(|b| b.id == *id) {
        branch.state = state;
    }
}

/// The number in a name. One that no name can have counts as none, or there
/// would be no number behind it.
fn number(id: &str) -> u32 {
    let n = id.trim_start_matches(|c: char| !c.is_ascii_digit());
    if n.len() > 6 { 0 } else { n.parse().unwrap_or(0) }
}

fn count(counts: &mut Counts, body: &Body) {
    let most = |n: &mut u32, id: &str| *n = (*n).max(number(id));
    match body {
        Body::DecisionAdded { id, .. } if id.0.starts_with('c') => {
            most(&mut counts.contracts, &id.0);
        }
        Body::DecisionAdded { id, .. } => most(&mut counts.decisions, &id.0),
        Body::TaskAdded { task } => most(&mut counts.tasks, &task.id.0),
        Body::Attached { evidence } => most(&mut counts.evidence, &evidence.id.0),
        Body::ExperimentDrafted { experiment } => {
            most(&mut counts.experiments, &experiment.id.0);
        }
        Body::AskedFor { id, .. } => most(&mut counts.envelopes, &id.0),
        Body::Noted { id, .. } => most(&mut counts.notes, &id.0),
        Body::Unsure { id, .. } => most(&mut counts.waits, &id.0),
        Body::Forked { fork } => most(&mut counts.branches, &fork.id.0),
        Body::Said { turn } => {
            let (topic, n) = topic_of(&turn.id);
            let n = number(n);
            let most = counts.turns.entry(topic.to_owned()).or_default();
            *most = (*most).max(n);
        }
        _ => {}
    }
}

/// The topic and the number of `d3.7` or `m12`.
fn topic_of(id: &TurnId) -> (&str, &str) {
    let first = id.0.chars().next().map_or(0, char::len_utf8);
    id.0.split_once('.').unwrap_or_else(|| id.0.split_at(first))
}

impl State {
    fn apply(&mut self, event: &Event) {
        let seq = event.seq;
        match &event.body {
            Body::Created { start, letters, order, .. } => {
                self.begin(start, event);
                self.set_blind(letters, order);
            }
            Body::ObjectiveChanged { text } => {
                let n = self.objective_n() + 1;
                self.objective.push(Objective { n, text: text.clone(), at: seq });
                for envelope in self.envelopes.iter_mut().filter(|e| e.is_closed()) {
                    let sealed = std::mem::take(&mut envelope.sealed);
                    envelope.earlier.extend(sealed);
                }
                let all: Vec<_> = self.decisions.iter().map(|d| d.id.clone()).collect();
                all.iter().for_each(|d| self.unsettle(d, "the objective changed"));
            }
            Body::ModeChanged { mode, letters, order } => {
                self.mode = *mode;
                self.set_blind(letters, order);
            }
            Body::PolicyChanged { policy, budget } => {
                self.policy = *policy;
                self.budget = budget.clone();
            }
            Body::PhaseBegan { to } => self.phase = *to,
            Body::Closed {} => self.phase = crate::state::Phase::Closed,
            Body::AskedFor { id, asks, about, from, opens, question, each, round } => {
                self.envelopes.push(Envelope {
                    id: id.clone(),
                    asks: *asks,
                    about: about.clone(),
                    from: from.clone(),
                    opens: *opens,
                    question: question.clone(),
                    each: each.clone(),
                    round: *round,
                    sealed: Default::default(),
                    earlier: Default::default(),
                    opened: None,
                    answers: Default::default(),
                    held_back: Default::default(),
                    dropped: false,
                    at: seq,
                    time: event.at,
                });
                if *asks == Asked::Challenge {
                    self.challenged = Some(seq);
                }
                self.was_asked(*asks, about.as_ref(), from);
            }
            Body::SealedUp { .. } => self.was_sealed(event),
            Body::OpenedUp { envelope, missing, answers, late, dropped } => {
                let Some(e) = self.envelopes.iter_mut().find(|e| e.id == *envelope) else {
                    return;
                };
                if *dropped {
                    e.dropped = true;
                } else {
                    e.answers.extend(answers.iter().map(|(s, a)| (*s, a.clone())));
                    if !late {
                        e.opened = Some(Opened {
                            at: seq,
                            by: event.by.clone(),
                            missing: missing.clone(),
                        });
                    }
                }
            }
            Body::HeldBack { envelope, seat, claims } => {
                if let Some(e) = self.envelopes.iter_mut().find(|e| e.id == *envelope) {
                    e.held_back.insert(*seat, claims.clone());
                }
            }
            Body::Attached { evidence } => {
                let mut evidence = evidence.clone();
                evidence.at = seq;
                evidence.own_word = event.by.is_own_word();
                if let (Some(run), Some(joined)) = (&evidence.checks, &mut self.joined)
                    && run.commit == joined.commit
                {
                    joined.passed = Some(run.passed);
                    self.join_failed = if run.passed { 0 } else { self.join_failed + 1 };
                }
                for d in &mut self.decisions {
                    if evidence.about.contains(&d.id) && !evidence.private {
                        d.wants_evidence = false;
                    }
                }
                self.evidence.push(evidence);
            }
            Body::ExperimentDrafted { experiment } => self.experiments.push(experiment.clone()),
            Body::ExperimentSigned { id, seat, would } => self.experiment_mut(id.as_str(), |x| {
                x.signed.insert(*seat, would.clone());
            }),
            Body::ExperimentBegan { id, seat } => {
                self.experiment_mut(id.as_str(), |x| x.running = Some(*seat));
            }
            Body::ExperimentEnded { id, seat, ran } => self.experiment_mut(id.as_str(), |x| {
                x.running = None;
                x.results.insert(*seat, ran.clone());
            }),
            Body::Recalled { records } => {
                let seat = event.by.as_seat();
                let read = records.iter().filter_map(|r| Some((seat?, r.clone())));
                self.recalled.extend(read);
            }
            Body::Kept { records } => self.kept.extend(records.iter().cloned()),
            Body::Delivered { seat, page, items, typed } => {
                self.inbox.entry(*seat).or_default().deliver(page, items, *typed);
            }
            Body::Acknowledged { seat, page, typed } => {
                self.inbox.entry(*seat).or_default().acknowledge(page, *typed);
            }
            Body::Cancelled { seat, items, why } => {
                let seen = self.inbox.entry(*seat).or_default().cancel(items, *why);
                self.tell_cancelled(event, *seat, seen, *why);
            }
            _ => {
                self.apply_members(event);
                self.apply_plan(event);
                self.apply_talk(event);
                self.apply_build(event);
            }
        }
        self.route(event);
        self.hold_back(event);
        self.next_turns(event);
    }

    fn experiment_mut(&mut self, id: &str, change: impl FnOnce(&mut Experiment)) {
        if let Some(x) = self.experiments.iter_mut().find(|x| x.id.as_str() == id) {
            change(x);
        }
    }
}
