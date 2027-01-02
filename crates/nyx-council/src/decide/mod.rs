//! All the rules. What someone wants becomes events, or a refusal; nothing has
//! changed yet when this returns.
//!
//! The events are applied to a copy as they are made, so that each rule sees
//! what the one before it did, in exactly the way in which it will be when the
//! log is read again.

mod approve;
mod branches;
mod build;
mod envelopes;
mod follow;
mod members;
mod phase;
mod plan;
mod rows;
mod talk;
mod tasks;
mod think;

use std::collections::BTreeMap;

use serde_json::json;

use crate::act::{Act, Do, Whose};
use crate::actor::{Actor, Speaker};
use crate::council::Council;
use crate::decision::Decision;
use crate::event::{Body, Event, VERSION, Wants};
use crate::guard;
use crate::ids::{BranchId, DecisionId, Ids, Millis, OpId, SeatId, TaskId, WaitId};
use crate::limits::{DAY, percent};
use crate::ops::conflict;
use crate::refs::Ref;
use crate::refusal::{Code, Refusal, no};
use crate::seat::SeatState;
use crate::state::{Mode, State};
use crate::task::Task;

pub(crate) type Done = Result<(), Refusal>;

/// Characters of a reference, which can be an address of a page.
const MAX_REF: usize = 2000;
/// Acts of one seat that may wait for the person at the same time.
const MAX_UNSURE: usize = 20;

pub(crate) struct Work<'a> {
    /// The Council as it is after the events so far.
    pub now: Council,
    pub who: Actor,
    pub at: Millis,
    pub ids: &'a mut dyn Ids,
    pub branch: BranchId,
    pub again: bool,
    op: OpId,
    events: Vec<Event>,
}

impl Council {
    /// What `act` by `who` comes to. An operation that was done before comes to
    /// nothing: no events, and no refusal.
    ///
    /// Write [`Act::body`] first, then the events; then apply them, answer, and
    /// do what [`wants`](Self::wants) names.
    pub fn decide(
        &self,
        who: Actor,
        act: Act,
        at: Millis,
        ids: &mut dyn Ids,
    ) -> Result<Vec<Event>, Refusal> {
        if self.broken.is_some() {
            return no(Code::Unknown, "The log of this Council is damaged. It can only be read.");
        }
        if let Some(op) = &act.op {
            if !op.is_form() {
                return no(Code::WrongUse, "An `op` has 4 to 80 letters, digits, `_`, `-`, `.`.");
            }
            if let Some(seq) = self.done(op) {
                return if self.is_again(seq, &who, &act) {
                    Ok(Vec::new())
                } else {
                    Err(conflict())
                };
            }
        }
        if act.made.is_some_and(|made| at.saturating_sub(made) > DAY) {
            return no(Code::Old, "You tapped this yesterday. Do you still want it?");
        }
        let who = self.as_known(who, &act);
        let op = act.op.clone().unwrap_or_else(|| OpId::new(ids));
        let mut work = Work {
            now: self.clone(),
            who,
            at,
            ids,
            branch: act.branch.clone(),
            again: act.again,
            op,
            events: Vec::new(),
        };
        work.may(&act)?;
        if work.who.is_own_word() && act.what.binds() {
            work.wait_for_the_person(&act)?;
        } else {
            work.act(act.what)?;
            work.follow()?;
        }
        Ok(work.events)
    }

    /// A seat is not surer than the session that holds it, whatever is said of
    /// the one who asks.
    fn as_known(&self, mut who: Actor, act: &Act) -> Actor {
        if let Actor::Seat(speaker) = &mut who
            && !matches!(act.what, Do::Join { .. })
            && let Some(seat) = self.state(&act.branch).and_then(|s| s.seat(speaker.seat))
        {
            speaker.sure = speaker.sure.min(seat.sure);
        }
        who
    }
}

impl Work<'_> {
    // What is there.

    /// The branch that is acted in, as it is now.
    pub fn s(&self) -> &State {
        self.now.state(&self.branch).unwrap_or_else(|| self.now.main())
    }

    pub fn seat(&self) -> Result<SeatId, Refusal> {
        self.who.as_seat().ok_or_else(|| Refusal::new(Code::NotAllowed, "Only a seat does that."))
    }

    pub fn is_person(&self) -> bool {
        self.who.is_person()
    }

    /// A decision of this branch. One of another is named as that.
    pub fn decision(&self, id: &DecisionId) -> Result<&Decision, Refusal> {
        if let Some(d) = self.s().decision(id) {
            return Ok(d);
        }
        let elsewhere = self
            .now
            .branches
            .iter()
            .find(|b| self.now.state(&b.id).is_some_and(|s| s.decision(id).is_some()));
        match elsewhere {
            Some(b) => no(
                Code::WrongBranch,
                format!("{id} is in the branch {}. Name it with `branch`.", b.id),
            ),
            None => {
                no(Code::Unknown, "There is no such point. Look at `brief` for those there are.")
            }
        }
    }

    pub fn task(&self, id: &TaskId) -> Result<&Task, Refusal> {
        self.s().task(id).ok_or_else(|| {
            Refusal::new(Code::Unknown, "There is no such task. Look at `task list`.")
        })
    }

    /// Everything that is cited is there, and none of it is an assigned turn
    /// put forward as an opinion. What is private to another is not there.
    pub fn cited(&self, refs: &[Ref]) -> Done {
        let by = self.who.as_seat();
        let known = by.filter(|_| !self.who.is_own_word());
        if refs.len() > crate::limits::MAX_LIST {
            return no(Code::TooLarge, "These are too many references.");
        }
        for one in refs {
            let hidden = match one {
                Ref::Evidence(e) => {
                    let private = self.s().evidence(e).filter(|e| e.private);
                    private.is_some_and(|e| known.is_none() && by.is_some() || e.by != by)
                }
                Ref::Claim(c) => {
                    let held = self.s().held_back(c);
                    held.is_some_and(|s| by.is_some() && known != Some(s))
                }
                _ => false,
            };
            if hidden || !self.s().has(one) {
                return no(Code::Unknown, "One of the references is to nothing that is here.");
            }
            if let Ref::Turn(t) = one
                && self.s().turn(t).is_some_and(|t| t.assigned)
            {
                return no(
                    Code::Assigned,
                    "That turn was assigned: it is not the opinion of who wrote it.",
                );
            }
            if let Some(file) = one.file() {
                guard::path(file)?;
            }
            guard::short("reference", &one.to_string(), MAX_REF)?;
        }
        Ok(())
    }

    /// How much of the time is used, in percent.
    pub fn used(&self) -> u32 {
        percent(self.now.worked.until(self.at), self.s().budget.minutes)
    }

    /// At the end of the budget nothing new begins. What runs may end.
    pub fn may_begin(&self) -> Done {
        if self.used() >= 100 && !self.is_person() {
            return no(
                Code::Limit,
                "The time of this Council is used up. Finish what is open; the person is asked.",
            );
        }
        Ok(())
    }

    // What happens.

    pub fn emit(&mut self, body: Body) {
        self.emit_by(self.who.clone(), body);
    }

    pub fn by_rule(&mut self, body: Body) {
        self.emit_by(Actor::Nyx, body);
    }

    pub fn emit_by(&mut self, by: Actor, body: Body) {
        let event = Event {
            v: VERSION,
            seq: self.now.seq.saturating_add(1),
            at: self.at,
            by: by.as_written(),
            op: self.op.clone(),
            branch: self.branch.clone(),
            body,
        };
        self.now.apply(&event);
        self.events.push(event);
    }

    /// The same in another branch.
    pub fn in_branch(&mut self, branch: &BranchId, act: impl FnOnce(&mut Self)) {
        let own = std::mem::replace(&mut self.branch, branch.clone());
        act(self);
        self.branch = own;
    }

    // Who may.

    fn may(&self, act: &Act) -> Done {
        let what = &act.what;
        let begins = matches!(what, Do::Create(_));
        if self.now.start.is_none() != begins {
            return no(Code::NotMember, "There is no such Council.");
        }
        let person_only =
            || no(Code::NeedsPerson, "Only the person can do that. Ask with `ask` if you need it.");
        match (what.whose(), &self.who) {
            (Whose::Person | Whose::Mac | Whose::PersonOrNyx, Actor::Seat(_)) => {
                return person_only();
            }
            (Whose::Person | Whose::Mac, Actor::Nyx) => return person_only(),
            (Whose::Mac, Actor::Person(p)) if p.is_phone() => {
                return no(Code::NotAllowed, "That is done on the Mac.");
            }
            (Whose::Seat, Actor::Person(_)) => {
                return no(Code::NotAllowed, "That is for an agent. You decide instead.");
            }
            (Whose::Seat | Whose::SeatOrPerson, Actor::Nyx)
            | (Whose::Nyx, Actor::Seat(_) | Actor::Person(_)) => {
                return no(Code::NotAllowed, "That is not for you to do.");
            }
            _ => {}
        }
        if let Actor::Seat(speaker) = &self.who {
            self.may_speak(speaker, what)?;
        }
        if begins {
            return Ok(());
        }
        let Some(branch) = self.now.branch(&act.branch) else {
            return no(Code::WrongBranch, "There is no such branch. Look at `branches`.");
        };
        // What was seen is taken in also afterwards, or it would be lost.
        let only_seen =
            what.whose() == Whose::Nyx && !matches!(what, Do::Ring { .. } | Do::CommitBegin { .. });
        if self.now.closed && !only_seen {
            return no(Code::Closed, "This Council is closed.");
        }
        if only_seen {
            return Ok(());
        }
        if branch.is_over() {
            return no(Code::Closed, "This branch was set aside.");
        }
        let talks =
            self.who.as_seat().is_some() && !matches!(what, Do::Inbox { .. } | Do::Ack { .. });
        if talks && matches!(branch.state, crate::branch::BranchState::Resting) {
            return no(Code::Frozen, "This branch rests while you talk in another one.");
        }
        if self.now.paused && !goes_on_in_a_pause(what) {
            return no(Code::Paused, "Paused by the person. Finish this step and stop.");
        }
        Ok(())
    }

    fn may_speak(&self, speaker: &Speaker, what: &Do) -> Done {
        let state = self.now.state(&self.branch).unwrap_or_else(|| self.now.main());
        let seat = state.seat(speaker.seat);
        let here = match what {
            Do::Join { .. } => seat.is_some_and(|s| s.state != SeatState::Left),
            _ => seat.is_some_and(|s| s.is_present()),
        };
        if !here {
            return no(Code::NotMember, "This session has no seat here.");
        }
        if speaker.helper && what.needs_the_agent() {
            return no(
                Code::NotYou,
                "A subagent has not read what it would sign. The agent itself has to do it.",
            );
        }
        if matches!(what, Do::Recall { .. }) && (speaker.helper || !speaker.sure.is_sure()) {
            return no(Code::NotAllowed, "The memory of this project is not open to you.");
        }
        // One session talks in all of these, and was told something in each.
        let all = self.now.sharing(&self.branch, speaker.seat);
        let all = all.iter().filter_map(|b| self.now.state(b));
        if !matches!(what, Do::Ask { .. }) && guard::quotes(all, speaker.seat, what) {
            return no(
                Code::QuotesPrivate,
                "That has words that are not for everyone. Say it in your own words.",
            );
        }
        let apart = state.mode == Mode::Blind && state.blind.as_ref().is_none_or(|b| !b.is_open());
        if apart && tells_others(what) {
            return no(Code::NotAllowed, "You work alone here. Nothing is said to the other.");
        }
        Ok(())
    }

    /// Someone known by its own word only: kept until the person says who it
    /// was. Nothing is said of what would become of it, as that could give
    /// something private away.
    fn wait_for_the_person(&mut self, act: &Act) -> Done {
        let seat = self.seat()?;
        if self.s().unsure.iter().filter(|u| u.seat == seat).count() >= MAX_UNSURE {
            return no(Code::Limit, "Too much waits for the person already.");
        }
        let wants = match &act.what {
            Do::Seal { envelope, answer: Some(answer) } => {
                Wants::Seal { envelope: envelope.clone(), hash: answer.hash() }
            }
            _ => {
                let mut act = act.clone();
                act.op = None;
                Wants::Act(act)
            }
        };
        let id = WaitId(format!("u{}", self.now.counts.waits + 1));
        self.emit(Body::Unsure { id, seat, wants: Box::new(wants) });
        Ok(())
    }

    pub fn act(&mut self, what: Do) -> Done {
        match what {
            Do::Create(start) => self.create(start),
            Do::Invite { seat, agent } => self.invite(seat, agent),
            Do::Vouch { id, yes } => self.vouch(&id, yes),
            Do::Replace { seat, agent } => self.replace(seat, agent),
            Do::Detach { seat } => self.leave(seat),
            Do::Leave => self.leave(self.seat()?),
            Do::Join { code, occupant } => self.join(&code, occupant),
            Do::Lost { seat, why } => self.lost(seat, &why),
            Do::Returned { seat, session, sure } => self.returned(seat, &session, sure),
            Do::Anew { seat, occupant, sure } => self.anew(seat, occupant, sure),
            Do::Known { seat, sure } => self.known(seat, sure),
            Do::Objective { text } => self.objective(text),
            Do::Mode { mode } => self.mode(mode),
            Do::Policy { policy, budget } => self.policy(policy, budget),
            Do::Wakes { allowed, limit, seats } => self.wakes(allowed, limit, seats),
            Do::Pause => self.pause(false),
            Do::Interrupt => self.pause(true),
            Do::Resume => self.resume(),
            Do::Close { anyway } => self.close(anyway),
            Do::Ring { seats, why, cents, used_up } => self.ring(&seats, why, cents, used_up),

            Do::Reveal { envelope, hold_back } => self.reveal(&envelope, hold_back),
            Do::GiveUp { envelope } => self.give_up(&envelope),
            Do::AskSealed { asks, about, question, from, opens } => {
                self.ask_sealed(asks, about, question, from, opens)
            }
            Do::Seal { envelope, answer } => self.seal(&envelope, answer),
            Do::Judge { winner, why } => self.judge(winner, why),
            Do::SwitchSides { decision } => self.switch_sides(decision),
            Do::ThirdIdea { decision } => self.third_idea(decision),
            Do::WantEvidence { decision } => self.want_evidence(decision),
            Do::Challenge => self.challenge(),

            Do::Say(words) => self.say(words),
            Do::Ask { text, about } => self.ask(text, about),
            Do::Whisper { to, text, about } => self.whisper(to, text, about),
            Do::Typed { seat } => self.typed(seat),
            Do::Publish { id, text } => self.publish(id, text),
            Do::Mark { turn, idea } => self.mark(turn, idea),
            Do::Freeze { decision, on } => self.freeze(decision, on),

            Do::Add(point) => self.add(point),
            Do::Reword { decision, revision, wording, title, parents, idea } => {
                self.reword(decision, &revision, wording, title, parents, idea)
            }
            Do::ChangeContract { decision, wording, why } => {
                self.change_contract(decision, wording, why)
            }
            Do::Split { decision, into } => self.split(decision, into),
            Do::ReplaceBy { decision, by } => self.replace_by(decision, by),
            Do::Link { decision, links } => self.link(decision, links),
            Do::Reopen { decision, why, refs } => self.reopen(decision, why, refs),
            Do::Stand { decision, revision, signature } => {
                self.stand(decision, &revision, signature)
            }
            Do::Trip { decision, watch, why } => self.trip(decision, watch, why),

            Do::Rule { decision, revision, yes, why } => self.rule(decision, &revision, yes, why),
            Do::Later { decision } => self.later(decision),
            Do::Confirm { decision, revision } => self.confirm(decision, &revision),
            Do::Approve { plan, without } => self.approve(&plan, &without),
            Do::SetChecks { checks } => self.set_checks(checks),
            Do::NameTarget { name, tip, contains_base, files } => {
                self.name_target(name, tip, contains_base, files)
            }
            Do::TargetMoved { tip, files, rewritten, base } => {
                self.target_moved(tip, files, rewritten, base)
            }
            Do::Recollect { record, title, wording, keep } => {
                self.recollect(record, title, wording, keep)
            }
            Do::Recall { records } => self.recall(records),
            Do::Kept { records } => {
                self.emit(Body::Kept { records });
                Ok(())
            }

            Do::Attach(evidence) => self.attach(evidence),
            Do::Draft(experiment) => self.draft(experiment),
            Do::SignExperiment { id, would } => self.sign_experiment(&id, would),
            Do::BeginExperiment { id } => self.begin_experiment(&id),
            Do::EndExperiment { id, ran } => self.end_experiment(&id, ran),

            Do::AddTask(task) => self.add_task(task),
            Do::Area { task, area, owner } => self.area(task, area, owner),
            Do::Take { task } => self.take(task),
            Do::Progress { task, text } => self.progress(task, text),
            Do::Done { task, files } => self.task_done(task, files),
            Do::Drop { task } => self.drop_task(task),
            Do::Stray { task, files } => self.stray(task, files),

            Do::TreeMade { seat, path, branch, from } => {
                self.emit(Body::TreeMade { seat, path, branch, from });
                Ok(())
            }
            Do::TreeRemoved { seat, path } => {
                self.emit(Body::TreeRemoved { seat, path });
                Ok(())
            }
            Do::ApproveCommit { task, parent, files, message } => {
                self.approve_commit(task, parent, files, message)
            }
            Do::CommitBegin { task, parent, files, tree } => {
                self.commit_begin(task, parent, &files, tree)
            }
            Do::CommitEnd { task, made, why, found } => self.commit_end(task, made, why, found),
            Do::CommitSeen { task, made } => self.commit_seen(task, made),
            Do::JoinBegin { branches } => self.join_begin(branches),
            Do::JoinEnd { commit, conflicts, repairs, found } => {
                self.join_end(commit, conflicts, repairs, found)
            }
            Do::ReviewBegin { review, task, by } => self.review_begin(review, task, by),
            Do::ReviewEnd { review, open } => self.review_end(review, open),
            Do::Land(landing) => self.land(landing),
            Do::Landed { landing, found } => self.landed(landing, found),
            Do::LandFailed { why } => self.land_failed(why),

            Do::Fork { name, parent, at, from, who } => self.fork(name, parent, at, from, who),
            Do::Rest { branch, rests } => self.rest(branch, rests),
            Do::Archive { branch, why, merged } => self.archive(branch, why, merged),
            Do::TakeOver { from, decision, with } => self.take_over(from, decision, with),

            Do::Inbox { ack } => self.inbox(ack),
            Do::Ack { page } => self.ack(&page),
        }
    }
}

/// If others read words of the one who does it. A bare signature has none.
fn tells_others(what: &Do) -> bool {
    match what {
        Do::Attach(e) => !e.private,
        Do::Stand { signature: s, .. } => {
            !s.why.is_empty() || !s.because.is_empty() || s.say.concern().is_some()
        }
        Do::Say(_)
        | Do::Reword { .. }
        | Do::Add(_)
        | Do::Split { .. }
        | Do::ReplaceBy { .. }
        | Do::Link { .. }
        | Do::Reopen { .. }
        | Do::ChangeContract { .. }
        | Do::AddTask(_)
        | Do::Area { .. }
        | Do::SetChecks { .. }
        | Do::Draft(_)
        | Do::SignExperiment { .. } => true,
        _ => false,
    }
}

/// What may be done while the Council is paused: what the person sets, and what
/// an agent needs to end its step.
pub(crate) fn goes_on_in_a_pause(what: &Do) -> bool {
    match what.whose() {
        Whose::Person => !matches!(
            what,
            Do::Whisper { .. }
                | Do::Approve { .. }
                | Do::SwitchSides { .. }
                | Do::ThirdIdea { .. }
                | Do::WantEvidence { .. }
                | Do::Challenge
                | Do::Land(_)
        ),
        Whose::Mac => !matches!(what, Do::ApproveCommit { .. }),
        // An agent that comes back has to find its seat, and one may always
        // leave it or say how far it came.
        Whose::Seat => {
            matches!(what, Do::Join { .. } | Do::Leave | Do::Progress { .. } | Do::Ask { .. })
                || matches!(what, Do::Ack { .. } | Do::EndExperiment { .. })
        }
        Whose::PersonOrNyx => matches!(what, Do::Reveal { .. }),
        Whose::SeatOrPerson | Whose::Nyx => false,
    }
}

/// What a wording in force looks like in a refusal.
pub(crate) fn in_force(d: &Decision) -> serde_json::Value {
    json!({ "revision": d.name(), "text": d.text() })
}

pub(crate) type PerSeat<T> = BTreeMap<SeatId, T>;
