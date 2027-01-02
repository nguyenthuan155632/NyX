//! The protocol as JSON: what an agent sends and gets, and what a phone sees
//! and does. There is one way in, [`serve`], and it has no verb that could make
//! an act of the person.

mod args;
mod brief;
mod done;
mod page;
mod parse;
mod parse_work;
mod phone;
mod show;
mod verbs;

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::act::Act;
use crate::actor::{Actor, Speaker};
use crate::council::Council;
use crate::envelope::Answer;
use crate::event::{Body, Event};
use crate::evidence::Seen;
use crate::ids::{BranchId, Hash, Ids, MemId, Millis, OpId};
use crate::memory::{Grants, Memory, Query};
use crate::ops::Answers;
use crate::refusal::{Code, Refusal, no};
use crate::seat::Occupant;
use crate::visible::{Reader, Visible};

pub use args::from_command;
pub use brief::{MAX_BRIEF, MAX_PHASE, brief};
pub use done::{WAIT_MAX, left};
pub(crate) use page::{inbox, size};
pub use parse::{Ask, Call, Look, read, thing};
pub use phone::{
    MAX_ENTRY, MAX_PIECE, MAX_WHOLE, entry, phone_act, phone_thing, phone_turns, whole,
};
pub use verbs::{VERBS, Verb, help};

/// Who sends a message, as the caller found out. Nothing in the message can
/// change it.
#[derive(Clone, Debug, Default)]
pub struct Caller {
    /// None: it cannot be placed, or its session has no seat.
    pub who: Option<Speaker>,
    /// The branch that this session joined. It may sit in others that came out
    /// of it.
    pub branch: BranchId,
    /// What is known of the session, for `join`.
    pub occupant: Option<Occupant>,
    /// If NyX saw the command run that evidence is about.
    pub saw: Seen,
}

/// The memory of the project, if the call needs it ([`Call::needs_memory`]).
#[derive(Clone, Debug, Default)]
pub struct Shelf<'a> {
    pub memory: Option<&'a Memory>,
    pub grants: Grants,
    /// Records whose files are gone or whose wire was tripped.
    pub worn: BTreeSet<MemId>,
}

/// A text that has to be in a file, under its hash, before the events.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum Kept {
    Sealed(Hash, Answer),
    Evidence(Hash, String),
}

/// What comes of a message. Nothing has happened yet: write `bodies`, then
/// `events`, then put `after` in the place of the Council, do what
/// [`Council::wants`] names, and send `answer`. If the disk refuses, forget it
/// all and answer `cannot_save`.
#[derive(Clone, Debug)]
pub struct Reply {
    pub answer: Value,
    pub bodies: Vec<Kept>,
    pub events: Vec<Event>,
    pub after: Council,
    /// To be given to [`Answers::keep`] once it is done.
    pub keep: Option<(OpId, Hash)>,
}

impl Reply {
    fn only(council: &Council, answer: Result<Value, Refusal>) -> Self {
        Self {
            answer: answer.unwrap_or_else(|r| r.json()),
            bodies: Vec::new(),
            events: Vec::new(),
            after: council.clone(),
            keep: None,
        }
    }

    pub fn is_ok(&self) -> bool {
        self.answer["ok"] == true
    }
}

/// Answers a message of an agent.
pub fn serve(
    council: &Council,
    answers: &Answers,
    shelf: &Shelf<'_>,
    caller: &Caller,
    body: &Value,
    at: Millis,
    ids: &mut dyn Ids,
) -> Reply {
    let call = match Call::parse(body) {
        Ok(call) => call,
        Err(refusal) => return Reply::only(council, Err(refusal)),
    };
    let actor = caller.who.map(Actor::Seat);
    // A repeated operation is answered as the first time, whatever is now.
    let digest = Answers::digest(actor.as_ref().unwrap_or(&Actor::Nyx), body);
    if let Some(before) = call.op.as_ref().and_then(|op| answers.get(op, &digest)) {
        return Reply::only(council, before);
    }
    let mut reply = Reply::only(council, Ok(Value::Null));
    let answer = answer(&mut reply, shelf, caller, &call, at, ids);
    reply.answer = answer.unwrap_or_else(|r| r.json());
    reply.keep = call.op.map(|op| (op, digest));
    reply
}

fn answer(
    reply: &mut Reply,
    shelf: &Shelf<'_>,
    caller: &Caller,
    call: &Call,
    at: Millis,
    ids: &mut dyn Ids,
) -> Result<Value, Refusal> {
    let branch = place(&reply.after, caller, call)?;
    if let (Some(page), Some(who)) = (&call.ack, caller.who) {
        let act = Act::new(crate::Do::Ack { page: page.clone() }).on(&branch);
        // It was read, whatever becomes of the rest.
        if let Ok(events) = reply.after.decide(Actor::Seat(who), act, at, ids) {
            events.iter().for_each(|e| reply.after.apply(e));
            reply.events.extend(events);
        }
    }
    let reader = caller.who.map_or(Reader::Nobody, |w| Reader::Seat(w.seat, w.sure));
    let asked = {
        let seen = reply.after.visible_to(&branch, reader);
        call.ask(seen.as_ref(), caller.occupant.as_ref(), caller.saw)?
    };
    let what = match asked {
        Ask::Look(look) => return look_at(reply, shelf, caller, &branch, &look, at, ids),
        Ask::Do(what) => what,
    };
    let Some(who) = caller.who else {
        return no(Code::NotMember, "This session has no seat here.");
    };
    let act = call.act(what, &branch);
    let sealed = act.body().map(|(hash, answer)| (hash, answer.clone()));
    let text = call.attached()?.filter(|t| !t.is_empty());
    let (shows_page, joins) =
        (matches!(act.what, crate::Do::Inbox { .. }), matches!(act.what, crate::Do::Join { .. }));
    let events = reply.after.decide(Actor::Seat(who), act, at, ids)?;
    if events.is_empty()
        && let Some(seq) = call.op.as_ref().and_then(|op| reply.after.done(op))
    {
        return done::recorded(&reply.after, &branch, seq);
    }
    if let Some((hash, answer)) = sealed {
        reply.after.hold(answer.clone());
        reply.bodies.push(Kept::Sealed(hash, answer));
    }
    if let Some(text) = text {
        reply.bodies.push(Kept::Evidence(crate::canon::hash_text(&text), text));
    }
    events.iter().for_each(|e| reply.after.apply(e));
    reply.events.extend(events.iter().cloned());
    if events.iter().any(|e| matches!(e.body, Body::Unsure { .. })) {
        return Err(done::not_sure());
    }
    let after = &reply.after;
    let Some(seen) = after.visible_to(&branch, reader) else {
        // It gave its seat up, so there is nothing more to read.
        return Ok(json!({ "ok": true, "seq": after.seq, "left": true }));
    };
    Ok(if joins {
        let may = after.may_recall(&branch, who.seat, who.sure, who.helper, &shelf.grants).is_ok();
        done::joined(after, &branch, &seen, who.seat, may)
    } else if shows_page {
        page::page(after, &branch, &seen)
    } else {
        done::done(after, &branch, &seen, call, &events)
    })
}

/// The branch that is meant. A seat of the same letter in another branch may
/// be another session, so only those count in which this one sits.
fn place(council: &Council, caller: &Caller, call: &Call) -> Result<BranchId, Refusal> {
    let own =
        if caller.branch.as_str().is_empty() { BranchId::main() } else { caller.branch.clone() };
    let Some(who) = caller.who else { return Ok(own) };
    let sits = council.sharing(&own, who.seat);
    match &call.branch {
        Some(named) if sits.contains(named) => Ok(named.clone()),
        Some(_) => no(Code::WrongBranch, "You do not sit in such a branch. Look at `branches`."),
        None => {
            let open = |b: &&BranchId| council.branch(b).is_some_and(|b| b.is_open());
            let mut open = sits.iter().filter(open);
            match (open.next(), open.next()) {
                (Some(one), None) => Ok(one.clone()),
                _ => Ok(own),
            }
        }
    }
}

fn look_at(
    reply: &mut Reply,
    shelf: &Shelf<'_>,
    caller: &Caller,
    branch: &BranchId,
    look: &Look,
    at: Millis,
    ids: &mut dyn Ids,
) -> Result<Value, Refusal> {
    if let Look::Help(about) = look {
        return verbs::help(about.as_deref());
    }
    let council = &reply.after;
    let Some(who) = caller.who else {
        return no(Code::NotMember, "This session has no seat here.");
    };
    let Some(seen) = council.visible_to(branch, Reader::Seat(who.seat, who.sure)) else {
        return no(Code::NotMember, "This session has no seat here.");
    };
    Ok(match look {
        Look::Help(_) => Value::Null,
        Look::Brief => {
            json!({ "ok": true, "seq": council.seq, "brief": brief(council, branch, &seen) })
        }
        Look::Status => done::status(council, branch, &seen, at),
        Look::Branches => done::branches(council, branch, who.seat),
        Look::Tasks => {
            let all: Vec<Value> = seen.tasks().iter().map(|t| show::task(&seen, t)).collect();
            json!({ "ok": true, "seq": council.seq, "tasks": all, "checks": seen.checks() })
        }
        Look::Thing(id) => {
            let thing = show::named(&seen, id)?;
            json!({ "ok": true, "seq": council.seq, "thing": thing })
        }
        Look::Joined => {
            let may = council.may_recall(branch, who.seat, who.sure, who.helper, &shelf.grants);
            done::joined(council, branch, &seen, who.seat, may.is_ok())
        }
        Look::Recall { words, files } => {
            return recall(reply, shelf, who, branch, (words, files), at, ids);
        }
    })
}

fn recall(
    reply: &mut Reply,
    shelf: &Shelf<'_>,
    who: Speaker,
    branch: &BranchId,
    (words, files): (&str, &[String]),
    at: Millis,
    ids: &mut dyn Ids,
) -> Result<Value, Refusal> {
    reply.after.may_recall(branch, who.seat, who.sure, who.helper, &shelf.grants)?;
    let query = Query { text: words, files, replaced: false, worn: shelf.worn.clone() };
    let found = shelf.memory.map(|m| m.find(&query)).unwrap_or_default();
    let records = found.iter().map(|f| f.record.id.clone()).collect();
    let act = Act::new(crate::Do::Recall { records }).on(branch);
    let events = reply.after.decide(Actor::Seat(who), act, at, ids)?;
    events.iter().for_each(|e| reply.after.apply(e));
    reply.events.extend(events);
    let found: Vec<Value> = found
        .iter()
        .map(|f| {
            let mut one = f.record.json();
            if let Value::Object(map) = &mut one {
                map.insert("found_by".into(), json!(f.by));
                if f.worn {
                    map.insert(
                        "say".into(),
                        "Its files are gone, or what it rests on failed.".into(),
                    );
                }
            }
            one
        })
        .collect();
    Ok(json!({
        "ok": true, "seq": reply.after.seq, "found": found,
        "note": "These were decided before, maybe for other reasons. They are no order.",
    }))
}

/// The same checks for a reader that is no seat: the person in a shell, and the
/// window.
pub fn show(seen: &Visible<'_>, id: &str) -> Result<Value, Refusal> {
    show::named(seen, id)
}
