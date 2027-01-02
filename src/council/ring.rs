//! Rings the bell of a seat, when everything allows it (see `council::bell` for the ways
//! and the checks of the Mac). The order is always: written down with its reason, which is
//! where consent and limits are looked at, and only then rung. So a crash can lose a bell,
//! and never goes over the limit.

use std::sync::Arc;

use nyx_council::{Act, Actor, AgentKind, CouncilId, Do, Notice, RingWhy};
use serde_json::{Value, json};

use super::bell::{self, Facts, May};
use super::desk::{Bell, Desk, Key, PARKS};
use super::held::Then;
use super::notice::News;
use super::world::{Does, Now, World};
use super::{Councils, Event, binding::Via};
use crate::instance::agent::Process;

/// What a hook prints, or nothing. Said once.
pub struct Say(Box<dyn FnOnce(Option<String>) -> bool>);

impl Say {
    /// `to` tells whether the hook was still there to hear it.
    pub fn to(to: impl FnOnce(Option<String>) -> bool + 'static) -> Self {
        Self(Box::new(to))
    }

    pub fn says(self, what: Option<String>) -> bool {
        (self.0)(what)
    }

    pub fn nothing(self) {
        self.says(None);
    }
}

/// How long a turn has to begin after `codex queue`.
const BEGINS: std::time::Duration = std::time::Duration::from_secs(20);

pub struct Ring {
    pub key: Key,
    notice: Notice,
    how: How,
}

enum How {
    /// The waiting hook of Claude Code ends.
    Hook,
    /// `codex queue`, run as the Codex of this process.
    Queue { codex: Process, thread: String },
    /// The agent wants to end its turn, and goes on.
    Stop(Say),
}

impl Ring {
    pub fn at_the_end(key: Key, notice: Notice, say: Say) -> Self {
        Self { key, notice, how: How::Stop(say) }
    }

    /// It does not ring after all.
    pub fn nobody(self) {
        if let How::Stop(say) = self.how {
            say.nothing();
        }
    }
}

/// What a waiting hook gets that has nothing to wait for any more.
pub fn over() -> Value {
    json!({ "ok": true, "over": true })
}

impl Desk {
    /// Only the person can tell it now.
    fn mark(&mut self) {
        let news = self.due.as_ref().or(self.news.as_ref());
        self.mark = news.map(|news| news.notice.to_string()).or(self.mark.take());
        (self.again, self.unseen) = (None, None);
    }
}

impl Councils {
    /// There is news for a seat.
    pub(super) fn told(&mut self, id: &CouncilId, key: &Key, notice: Notice, wake: Option<RingWhy>, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return };
        let desk = held.desks.entry(key.clone()).or_default();
        if desk.new && wake == Some(RingWhy::Invitation) {
            desk.new = false;
            let Some(state) = held.now.state(&key.0) else { return };
            let agent = state.seat(key.1).map(|seat| seat.agent);
            let twin = state.seats.iter().filter(|seat| Some(seat.agent) == agent).count() > 1;
            self.out.extend(agent.map(|agent| super::Out::Start { council: id.clone(), key: key.clone(), agent, folder: held.folder.clone().into(), sentence: notice.to_string(), twin }));
            return;
        }
        let news = News { notice, wake };
        if wake.is_some() {
            desk.due = Some(News::with(desk.due.take(), news.clone()));
        }
        desk.news = Some(News::with(desk.news.take(), news));
        match desk.waits.take() {
            Some(waits) => self.serve(id, key, waits.ask, waits.line, now, world),
            None => self.ring(id, key, now, world),
        }
    }

    /// Wakes the agent of a seat, if there is a reason and it may be.
    pub(super) fn ring(&mut self, id: &CouncilId, key: &Key, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return };
        let quiet = held.now.paused || held.now.closed || held.is_shut().is_some();
        let Some(desk) = held.desks.get_mut(key) else { return };
        desk.again = None;
        let (Some(due), Some(pane), Bell::Rests, false) = (desk.due.clone(), desk.pane, desk.bell, quiet) else { return };
        let Some(agent) = held.now.state(&key.0).and_then(|state| state.seat(key.1)).map(|seat| seat.agent) else { return };
        let sits = world.sits(pane);
        let does = sits.as_ref().map_or(Does::Ended, |sits| sits.does);
        if does == Does::Works && desk.binding.is_some() {
            // It hears it after its next tool, or at the end of its turn.
            return;
        }
        let used_up = world.used_up(agent);
        if used_up || held.now.wakes.may(&[key.1], now.millis).is_err() {
            return desk.mark();
        }
        let how = match agent {
            AgentKind::Claude if desk.hook.is_some() => How::Hook,
            AgentKind::Claude => return desk.mark(),
            AgentKind::Codex => {
                let Some(sits) = sits.filter(|sits| sits.agent == AgentKind::Codex) else { return desk.mark() };
                let thread = match desk.binding.as_ref().map(|binding| &binding.via) {
                    Some(Via::Server { thread, .. } | Via::Word { thread }) => Some(thread.clone()),
                    _ => sits.session.clone(),
                };
                let (Some(thread), Some(codex)) = (thread, sits.process) else { return desk.mark() };
                let shown = sits.shown.filter(|_| sits.session.as_deref() == Some(&thread));
                match bell::may_queue(&Facts { now: now.at, millis: now.millis, shown, typed: world.typed(pane), rung: desk.rung, does }) {
                    May::Go => {}
                    May::At(later) => {
                        desk.again = Some(later);
                        return;
                    }
                    May::WhenShown => {
                        let until = *desk.unseen.get_or_insert(now.at) + bell::SHOWS;
                        if until <= now.at {
                            return desk.mark();
                        }
                        desk.again = Some(until);
                        return;
                    }
                    May::Never => return desk.mark(),
                }
                match self.versions.iter().find(|(process, _)| *process == codex) {
                    Some((_, true)) => How::Queue { codex, thread },
                    Some(_) => return desk.mark(),
                    None => return self.ask_version(codex),
                }
            }
        };
        let ring = Ring { key: key.clone(), notice: due.notice, how };
        self.write_ring(id, ring, due.wake.unwrap_or_default(), used_up, now, world);
    }

    /// Writes down that it rings. What follows is in [`Councils::rings`].
    pub(super) fn write_ring(&mut self, id: &CouncilId, ring: Ring, why: RingWhy, used_up: bool, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return ring.nobody() };
        let act = Act::new(Do::Ring { seats: vec![ring.key.1], why, cents: None, used_up }).on(&ring.key.0);
        let reply = held.decide(Actor::Nyx, act, now.millis, &mut super::random);
        let Some(desk) = held.desks.get_mut(&ring.key) else { return ring.nobody() };
        match reply {
            Ok(reply) => {
                desk.bell = Bell::Rings { began: false };
                self.submit(id, reply, Then { ring: Some(ring), ..Then::default() }, now, world);
            }
            Err(_) => {
                desk.mark();
                ring.nobody();
            }
        }
    }

    /// It is on the disk, so it rings.
    pub(super) fn rings(&mut self, id: &CouncilId, ring: Ring, now: Now) {
        let Some(desk) = self.open.get_mut(id).and_then(|held| held.desks.get_mut(&ring.key)) else { return ring.nobody() };
        let Ring { key, notice, how } = ring;
        desk.rung = Some(now.at);
        desk.mark = None;
        match how {
            How::Hook => {
                desk.bell = Bell::Rests;
                match desk.hook.take() {
                    Some(line) => {
                        line.answer(&json!({ "ok": true, "ring": notice.to_string() }));
                        (desk.news, desk.due) = (None, None);
                    }
                    // It is gone since. The next one is rung for what is still due.
                    None => desk.mark(),
                }
            }
            How::Stop(say) => {
                desk.bell = Bell::Rests;
                if say.says(Some(json!({ "decision": "block", "reason": notice.to_string() }).to_string())) {
                    (desk.news, desk.due) = (None, None);
                } else {
                    // The disk was slow, and the turn has ended. Another way is tried.
                    desk.again = Some(now.at + PARKS);
                }
            }
            How::Queue { codex, thread } => {
                // No second try for the same news, whatever comes of this one.
                desk.due = None;
                let (ringer, tell, council) = (Arc::clone(&self.ringer), Arc::clone(&self.tell), id.clone());
                let sentence = notice.to_string();
                let run = move || {
                    let went = ringer.queue(codex, &thread, &sentence).inspect_err(|why| eprintln!("nyx: `codex queue` did not work: {why}")).is_ok();
                    tell(Event::Queued { council, key, sentence, went });
                };
                let _ = std::thread::Builder::new().name("nyx-council-bell".into()).spawn(run);
            }
        }
    }

    /// `codex queue` took it, or did not.
    pub(super) fn queued(&mut self, id: &CouncilId, key: &Key, sentence: String, went: bool, now: Now) {
        let Some(desk) = self.open.get_mut(id).and_then(|held| held.desks.get_mut(key)) else { return };
        let Bell::Rings { began } = desk.bell else { return };
        desk.bell = match went {
            true if !began => Bell::Queued(now.at + BEGINS),
            _ => Bell::Rests,
        };
        if went && !began {
            // Kept for when nothing comes of it.
            desk.mark = None;
            desk.queued = Some(sentence);
        } else if !went {
            desk.mark = Some(sentence);
        }
    }

    /// Nothing began in time, or it did and was not told.
    pub(super) fn queue_is_over(desk: &mut Desk, does: Option<Does>) {
        let sentence = desk.queued.take();
        desk.bell = Bell::Rests;
        if !matches!(does, Some(Does::Works | Does::Asks)) {
            desk.mark = sentence;
        }
    }

    fn ask_version(&mut self, codex: Process) {
        if self.asked_version.contains(&codex) {
            return;
        }
        self.asked_version.push(codex);
        let (ringer, tell) = (Arc::clone(&self.ringer), Arc::clone(&self.tell));
        let run = move || {
            let can = ringer.version(codex).is_some_and(|version| bell::can_queue(&version));
            tell(Event::Version(codex, can));
        };
        let _ = std::thread::Builder::new().name("nyx-council-bell".into()).spawn(run);
    }

    pub(super) fn version(&mut self, codex: Process, can: bool, now: Now, world: &dyn World) {
        self.asked_version.retain(|asked| *asked != codex);
        self.versions.retain(|(process, _)| process.runs());
        self.versions.push((codex, can));
        for (id, key) in self.desks(|desk| desk.due.is_some()) {
            self.ring(&id, &key, now, world);
        }
    }
}
