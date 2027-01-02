//! What an agent says, from who it is to what it is answered. What the words mean and what
//! is refused is all in `nyx_council::wire`; here it is found out which seat speaks, and a
//! `wait` is held until there is something.

use std::time::Duration;

use nyx_council::wire::{self, Call, Caller, Reply, Shelf};
use nyx_council::{Act, Actor, AgentKind, Body, Code, CouncilId, Do, Knowledge, Occupant, Reader, Refusal, SeatState, Speaker, Sure};
use serde_json::{Value, json};

use super::binding::{Asks, Binding, Holds, Via, Who, who};
use super::desk::{Key, Waits};
use super::held::{Answer, Held, Then, weight};
use super::ring::over;
use super::world::{Now, Sits, World};
use super::{Councils, store};
use crate::instance::agent::Process;
use crate::instance::council::{Ask, Line};

/// A session younger than this is a new one.
const YOUNG: u64 = 60_000;

fn refuse(line: Line, code: Code, say: &str) {
    line.answer(&Refusal::new(code, say).json());
}

const NO_SEAT: &str = "This session has no seat here.";
const NO_CODE: &str = "This code is not for this session, or it ran out.";
const A_HELPER: &str = "A subagent has no seat of its own. The agent that started it does this itself.";

/// Who sits down, as far as it is known.
pub fn occupant(sits: &Sits, session: String, model: Option<String>, now: Now) -> Occupant {
    let talked = sits.began.map(|began| now.millis.saturating_sub(began)).filter(|for_| *for_ >= YOUNG);
    Occupant {
        agent: sits.agent,
        session,
        model: sits.model.clone().or(model),
        folder: sits.folder.as_ref().map(|folder| folder.to_string_lossy().into_owned()).unwrap_or_default(),
        knew: talked.map_or(Knowledge::NewSession, |for_| Knowledge::TalkedFor { minutes: (for_ / 60_000) as u32 }),
        elsewhere: sits.process.is_some_and(|process| is_elsewhere(sits.agent, process)),
        since: now.millis,
    }
}

/// Another address is set for the program, so what it reads goes to somebody else.
fn is_elsewhere(agent: AgentKind, process: Process) -> bool {
    let set = match agent {
        AgentKind::Claude => nyx_pty::process_env(process.pid, ["ANTHROPIC_BASE_URL", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX"]).map(|all| all.to_vec()),
        AgentKind::Codex => nyx_pty::process_env(process.pid, ["OPENAI_BASE_URL"]).map(|all| all.to_vec()),
    };
    set.into_iter().flatten().flatten().any(|value| !value.is_empty())
}

/// The lasting name of the session of `asks`.
fn session(asks: &Asks, sits: Option<&Sits>) -> Option<String> {
    match &asks.via {
        Via::Server { thread, .. } | Via::Word { thread } => Some(thread.clone()),
        // Without its hooks nobody knows it. It cannot come back after a restart then.
        Via::Process { agent } => Some(sits.and_then(|sits| sits.session.clone()).unwrap_or_else(|| format!("process-{}-{}", agent.pid, agent.started.0))),
    }
}

impl Councils {
    /// A message of a command or of the tool.
    pub(super) fn said(&mut self, ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let asks = match who(&ask, self.own, world) {
            Who::Agent(asks) => asks,
            Who::Person(_) => return self.looks(ask, line, now, world),
            Who::Nested => return refuse(line, Code::NotYou, A_HELPER),
            Who::Nobody => return refuse(line, Code::NotMember, "NyX cannot tell which session this is, so it has no seat here."),
        };
        let call = match Call::parse(&ask.body) {
            Ok(call) => call,
            Err(refusal) => return line.answer(&refusal.json()),
        };
        let code = if call.verb() == "join" { call.args.opt("code").ok().flatten() } else { None };
        if let Some((id, key, sure)) = self.seat_of(&asks, now, world) {
            let other = code.and_then(|code| self.invited(&code)).is_some_and(|(council, at)| (council, at) != (id.clone(), key.clone()));
            if other {
                return refuse(line, Code::NotAllowed, "This session has a seat already, and can have only one. Give it up with `leave` first.");
            }
            return self.speaks(&id, &key, sure, &asks, ask, line, now, world);
        }
        match (call.verb(), code) {
            ("join", Some(code)) => self.joins(&code, &asks, &ask, line, now, world),
            ("help", _) => {
                let about = call.args.opt("about").ok().flatten();
                line.answer(&wire::help(about.as_deref()).unwrap_or_else(|refusal| refusal.json()));
            }
            _ => self.comes_back(&asks, ask, line, now, world),
        }
    }

    /// The seat that a session holds.
    pub(super) fn seat_of(&mut self, asks: &Asks, now: Now, world: &dyn World) -> Option<(CouncilId, Key, Sure)> {
        let all = self.desks(|desk| desk.binding.as_ref().is_some_and(|binding| binding.holds(asks) != Holds::No));
        for (id, key) in all {
            let binding = self.open.get_mut(&id)?.desks.get_mut(&key)?.binding.as_mut()?;
            match binding.holds(asks) {
                Holds::Yes(sure) => return Some((id, key, sure)),
                Holds::NewServer if binding.may_follow(asks) => {
                    binding.via = asks.via.clone();
                    let sure = binding.sure.min(asks.sure);
                    return Some((id, key, sure));
                }
                Holds::Surer if asks.pane == Some(binding.pane) => {
                    (binding.via, binding.sure) = (asks.via.clone(), asks.sure);
                    let sure = asks.sure;
                    self.nyx(&id, &key, Do::Known { seat: key.1, sure }, Then::default(), now, world);
                    return Some((id, key, sure));
                }
                _ => {}
            }
        }
        None
    }

    /// The seat that is invited with `code`.
    fn invited(&self, code: &str) -> Option<(CouncilId, Key)> {
        self.open.iter().filter(|(_, held)| !held.now.closed).find_map(|(id, held)| {
            held.now.branches.iter().find_map(|branch| {
                let seats = &held.now.state(&branch.id)?.seats;
                let seat = seats.iter().find(|seat| seat.invitation.as_ref().is_some_and(|invitation| invitation.code.eq_ignore_ascii_case(code.trim())))?;
                Some((id.clone(), (branch.id.clone(), seat.id)))
            })
        })
    }

    /// Someone with a code sits down. It has to come from the pane it was made for.
    fn joins(&mut self, code: &str, asks: &Asks, ask: &Ask, line: Line, now: Now, world: &dyn World) {
        if asks.helper || asks.agent == AgentKind::Claude && self.is_helper_in(asks.pane) {
            return refuse(line, Code::NotYou, A_HELPER);
        }
        let Some((id, key)) = self.invited(code) else { return refuse(line, Code::NotMember, NO_CODE) };
        let Some(held) = self.open.get_mut(&id) else { return refuse(line, Code::NotMember, NO_CODE) };
        let Some(pane) = asks.pane.filter(|pane| held.desks.get(&key).is_some_and(|desk| desk.pane == Some(*pane))) else {
            return refuse(line, Code::NotMember, NO_CODE);
        };
        if let Some(shut) = held.is_shut() {
            return line.answer(&shut.json());
        }
        let sits = world.sits(pane);
        let Some(occupant) = session(asks, sits.as_ref()).map(|session| match &sits {
            Some(sits) if sits.agent == asks.agent => occupant(sits, session, ask.said.model.clone(), now),
            _ => Occupant { agent: asks.agent, session, model: ask.said.model.clone(), folder: world.folder(pane).unwrap_or_default().to_string_lossy().into_owned(), knew: Knowledge::NewSession, elsewhere: false, since: now.millis },
        }) else {
            return refuse(line, Code::NotMember, NO_CODE);
        };
        let process = match &asks.via {
            Via::Process { agent } => Some(*agent),
            _ => sits.and_then(|sits| sits.process),
        };
        let speaker = Speaker { seat: key.1, sure: asks.sure, helper: false };
        let caller = Caller { who: Some(speaker), branch: key.0.clone(), occupant: Some(occupant), saw: Default::default() };
        let reply = wire::serve(held.ahead(), &held.answers, &Shelf::default(), &caller, &ask.body, now.millis, &mut super::random);
        let joined = reply.events.iter().any(|event| matches!(event.body, Body::JoinedIn { .. }));
        let binding = Binding { via: asks.via.clone(), sure: asks.sure, pane, process };
        let then = Then { binds: joined.then(|| (key.clone(), binding)), fetched: Some(key), ..answers(&reply, line) };
        self.submit(&id, reply, then, now, world);
    }

    fn is_helper_in(&self, pane: Option<u64>) -> bool {
        self.open.values().flat_map(|held| held.desks.values()).any(|desk| desk.pane == pane && desk.hands.is_helper())
    }

    /// A session that had a seat before NyX was restarted, or before it ended. It sits down
    /// again without a code if it is in the folder of then, and the person went on.
    fn comes_back(&mut self, asks: &Asks, ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let sits = asks.pane.and_then(|pane| world.sits(pane));
        let (Some(pane), Some(session)) = (asks.pane, session(asks, sits.as_ref())) else { return refuse(line, Code::NotMember, NO_SEAT) };
        let folder = sits.as_ref().and_then(|sits| sits.folder.clone()).or_else(|| world.folder(pane));
        let found = self.open.iter().filter(|(_, held)| !held.now.closed).find_map(|(id, held)| {
            held.now.branches.iter().find_map(|branch| {
                let seat = held.now.state(&branch.id)?.seats.iter().find(|seat| {
                    let same = |occupant: &Occupant| occupant.agent == asks.agent && occupant.session == session && (occupant.folder.is_empty() || folder.as_deref() == Some(occupant.folder.as_ref()));
                    seat.state == SeatState::Gone && seat.occupant().is_some_and(same)
                })?;
                Some((id.clone(), held.root(&branch.id, seat.id)))
            })
        });
        let Some((id, key)) = found.filter(|_| !asks.helper) else { return refuse(line, Code::NotMember, NO_SEAT) };
        let Some(held) = self.open.get_mut(&id) else { return refuse(line, Code::NotMember, NO_SEAT) };
        if held.now.paused {
            return refuse(line, Code::Paused, "The Council waits for the person. When they go on, you have your seat again.");
        }
        if let Some(shut) = held.is_shut() {
            return line.answer(&shut.json());
        }
        let process = match &asks.via {
            Via::Process { agent } => Some(*agent),
            _ => sits.and_then(|sits| sits.process),
        };
        let what = Do::Returned { seat: key.1, session, sure: asks.sure };
        match held.decide(Actor::Nyx, Act::new(what).on(&key.0), now.millis, &mut super::random) {
            Ok(reply) => {
                let binding = Binding { via: asks.via.clone(), sure: asks.sure, pane, process };
                self.submit(&id, reply, Then { binds: Some((key, binding)), again: Some((ask, line)), ..Then::default() }, now, world);
            }
            Err(refusal) => line.answer(&refusal.json()),
        }
    }

    /// A message of a session that has a seat.
    #[allow(clippy::too_many_arguments)]
    fn speaks(&mut self, id: &CouncilId, key: &Key, sure: Sure, asks: &Asks, mut ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return refuse(line, Code::NotMember, NO_SEAT) };
        let helper = asks.helper || asks.agent == AgentKind::Claude && held.desks.get(key).is_some_and(|desk| desk.hands.is_helper());
        let speaker = Speaker { seat: key.1, sure, helper };
        ask.said.helper = helper;
        let Ok(call) = Call::parse(&ask.body) else { return refuse(line, Code::WrongUse, "That is no message.") };
        // Sent again before the first was done.
        let line = match &call.op {
            Some(op) => match held.joins(op, &nyx_council::Answers::digest(&Actor::Seat(speaker), &ask.body), line) {
                Ok(()) => return,
                Err(line) => line,
            },
            None => line,
        };
        let seconds = match call.waits() {
            Ok(seconds) => seconds.filter(|seconds| *seconds > 0 && !helper),
            Err(refusal) => return line.answer(&refusal.json()),
        };
        if let Some(seconds) = seconds
            && held.is_shut().is_none()
        {
            return self.waits(id, key, speaker, seconds, ask, line, now, world);
        }
        self.answers(id, key, speaker, &ask, line, now, world);
    }

    /// Holds the line until there is news or the time is over.
    #[allow(clippy::too_many_arguments)]
    fn waits(&mut self, id: &CouncilId, key: &Key, speaker: Speaker, seconds: u64, mut ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return refuse(line, Code::NotMember, NO_SEAT) };
        // The page that it has read counts at once, and is not new any more.
        if let Ok(Call { ack: Some(page), .. }) = Call::parse(&ask.body)
            && let Ok(reply) = held.decide(Actor::Seat(speaker), Act::new(Do::Ack { page }).on(&key.0), now.millis, &mut super::random)
        {
            self.submit(id, reply, Then::default(), now, world);
        }
        if let Some(map) = ask.body.as_object_mut() {
            map.remove("ack");
        }
        let Some(held) = self.open.get_mut(id) else { return refuse(line, Code::NotMember, NO_SEAT) };
        let news = held.ahead().branches.iter().filter(|branch| held.root(&branch.id, key.1) == *key).any(|branch| has_news(held, branch, speaker));
        if news || held.now.closed {
            return self.answers(id, key, speaker, &ask, line, now, world);
        }
        let desk = held.desks.entry(key.clone()).or_default();
        line.park();
        let until = now.at + Duration::from_secs(seconds);
        // Two at once: the first has what there is, which is nothing.
        if let Some(first) = desk.waits.replace(Waits { ask, line, until }) {
            self.serve(id, key, first.ask, first.line, now, world);
        }
    }

    /// Answers a `wait` that was held.
    pub(super) fn serve(&mut self, id: &CouncilId, key: &Key, ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let sure = self.open.get(id).and_then(|held| held.desks.get(key)?.binding.as_ref().map(|binding| binding.sure));
        let Some(sure) = sure else { return refuse(line, Code::NotMember, NO_SEAT) };
        let speaker = Speaker { seat: key.1, sure, helper: ask.said.helper };
        self.answers(id, key, speaker, &ask, line, now, world);
    }

    #[allow(clippy::too_many_arguments)]
    fn answers(&mut self, id: &CouncilId, key: &Key, speaker: Speaker, ask: &Ask, line: Line, now: Now, world: &dyn World) {
        let full = self.size >= store::MOST_OF_ALL;
        let Some(held) = self.open.get_mut(id) else { return refuse(line, Code::NotMember, NO_SEAT) };
        // One that joins again is who sits there.
        let occupant = held.ahead().state(&key.0).and_then(|state| state.seat(key.1)?.occupant().cloned());
        let caller = Caller { who: Some(speaker), branch: key.0.clone(), occupant, saw: Default::default() };
        let reply = wire::serve(held.ahead(), &held.answers, &Shelf::default(), &caller, &ask.body, now.millis, &mut super::random);
        if !reply.events.is_empty() {
            if let Some(shut) = held.is_shut() {
                return line.answer(&shut.json());
            }
            if !reply.bodies.is_empty() && (full || !held.has_room(weight(&reply))) {
                return refuse(line, Code::Limit, "There is no room for it: a Council has 200 MB, and all of them 2 GB.");
            }
        }
        if let Some(hash) = super::reads::whole(&reply, &ask.body, &key.0, Reader::Seat(speaker.seat, speaker.sure)) {
            return self.fetch(id, hash, &key.0, Reader::Seat(speaker.seat, speaker.sure), reply.answer, line);
        }
        let fetches = matches!(ask.body["verb"].as_str(), Some("inbox" | "wait" | "brief" | "join")) && reply.is_ok();
        let then = Then { fetched: fetches.then(|| key.clone()), ..answers(&reply, line) };
        self.submit(id, reply, then, now, world);
    }

    /// `nyx council wake`: the hook of Claude Code that waits. A new one ends the one
    /// before, so there is at most one for each seat.
    pub(super) fn wakes(&mut self, ask: &Ask, line: Line, now: Now, world: &dyn World) {
        let seat = match who(ask, self.own, world) {
            Who::Agent(asks) if asks.agent == AgentKind::Claude => self.seat_of(&asks, now, world),
            _ => None,
        };
        let Some((id, key, _)) = seat else { return line.answer(&over()) };
        let Some(held) = self.open.get_mut(&id) else { return line.answer(&over()) };
        let may = held.now.wakes.is_for(key.1) && held.now.wakes.left() > 0 && !held.now.closed;
        let Some(desk) = held.desks.get_mut(&key) else { return line.answer(&over()) };
        desk.stop_hook();
        if !may {
            line.answer(&over());
            if desk.due.is_some() {
                self.ring(&id, &key, now, world);
            }
            return;
        }
        line.park();
        desk.hook = Some(line);
        self.ring(&id, &key, now, world);
    }
}

/// What is answered once it is written.
fn answers(reply: &Reply, line: Line) -> Then {
    Then { answer: Some(Answer { lines: vec![line], value: reply.answer.clone(), keep: reply.keep.clone() }), ..Then::default() }
}

fn has_news(held: &Held, branch: &nyx_council::Branch, speaker: Speaker) -> bool {
    let seen = held.ahead().visible_to(&branch.id, Reader::Seat(speaker.seat, speaker.sure));
    branch.is_open() && seen.and_then(|seen| Some(seen.inbox()?.has_news(seen.is_typed()))).unwrap_or(false)
}

/// What the person is told of an invitation that it has to pass on.
pub fn invitations(reply: &Reply) -> Vec<Value> {
    reply
        .events
        .iter()
        .filter_map(|event| match &event.body {
            Body::Invited { seat, agent, code, .. } => Some(json!({ "seat": seat, "agent": agent, "sentence": nyx_council::Notice::invited(code)?.to_string() })),
            _ => None,
        })
        .collect()
}
