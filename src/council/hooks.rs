//! What the hooks of an agent with a seat are answered. They run for NyX anyway, and tell
//! what the agent does; here one may print a sentence, or refuse to open a file. For a pane
//! without a seat none of this is asked, and its hooks get what they always got.

use nyx_agents::{HookEvent, Kind};
use nyx_council::{Act, Actor, CouncilId, Do};
use serde_json::json;

use super::binding::{Binding, Via};
use super::desk::{Bell, Key, PARKS};
use super::held::Then;
use super::notice::{BRIEF, SEALED};
use super::ring::{Ring, Say};
use super::world::{Now, World};
use super::{Councils, fence, serve};
use crate::instance::agent::Process;

/// A hook of the agent in a pane.
pub struct Hook<'a> {
    pub pane: u64,
    pub event: &'a HookEvent,
    pub process: Option<Process>,
    /// It goes on already because a hook said so.
    pub goes_on: bool,
}

/// What is put to what the model reads.
fn beside(event: &str, sentence: &str) -> Option<String> {
    Some(json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": sentence } }).to_string())
}

fn refuses() -> Option<String> {
    Some(json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": SEALED } }).to_string())
}

impl Councils {
    /// The seat of the agent in `pane`.
    fn seat_in(&self, pane: u64, process: Option<Process>) -> Option<(CouncilId, Key)> {
        let sits = |binding: &Binding| binding.process.is_none() || process.is_none() || binding.process == process;
        self.desks(|desk| desk.pane == Some(pane) && desk.binding.as_ref().is_some_and(sits)).into_iter().next()
    }

    /// Takes in what a hook says, and gives `say` what it prints.
    pub fn hook(&mut self, hook: &Hook<'_>, now: Now, world: &dyn World, say: Say) {
        let Hook { pane, event, process, goes_on } = *hook;
        let Some((id, key)) = self.seat_in(pane, process) else { return say.nothing() };
        let Some(held) = self.open.get_mut(&id) else { return say.nothing() };
        let Some(desk) = held.desks.get_mut(&key) else { return say.nothing() };
        let of = event.subagent.as_ref().map(|sub| sub.id.as_str());
        if let (Some(Via::Server { thread, .. } | Via::Word { thread }), false) = (desk.binding.as_ref().map(|binding| &binding.via), matches!(event.kind, Kind::SessionStart { .. }))
            && *thread != event.session_id
        {
            // Another session of the same Codex.
            return say.nothing();
        }
        match &event.kind {
            Kind::ToolStarting { tool, input, tool_use_id } => {
                desk.hands.starts(tool_use_id.as_deref(), of, fence::speaks(input));
                let sealed = held.now.state(&key.0).is_some_and(|state| state.is_sealed());
                let stops = sealed && !held.now.closed && fence::stops(tool, input, event.cwd.as_deref(), &fence::Places::of(held, &key, &self.root));
                say.says(stops.then(refuses).flatten());
            }
            Kind::ToolDone { failed, tool_use_id, .. } => {
                desk.hands.ends(tool_use_id.as_deref(), of);
                // One that failed has an event of another name.
                let Some(news) = desk.news.take_if(|_| of.is_none() && !failed) else { return say.nothing() };
                if say.says(beside("PostToolUse", &news.notice.to_string())) {
                    desk.mark = None;
                } else {
                    // The hook did not wait for it.
                    desk.news = Some(news);
                }
            }
            Kind::SubagentStopped => {
                desk.hands.rests(of);
                say.nothing();
            }
            Kind::TurnEnded { .. } | Kind::TurnFailed | Kind::Interrupted { .. } if of.is_none() => {
                desk.hands.rests(None);
                let ends = matches!(event.kind, Kind::TurnEnded { .. });
                self.turn_ends(&id, &key, ends && !goes_on, now, world, say);
            }
            Kind::PromptSubmitted { prompt } if of.is_none() => {
                // The turn that begins fetches by itself.
                desk.stop_hook();
                desk.queued = None;
                desk.bell = match desk.bell {
                    Bell::Rings { .. } => Bell::Rings { began: true },
                    _ => Bell::Rests,
                };
                desk.mark = None;
                say.nothing();
                if nyx_council::is_typed(prompt) {
                    self.nyx(&id, &key, Do::Typed { seat: key.1 }, Then::default(), now, world);
                }
            }
            Kind::SessionStart { source } if of.is_none() => {
                let known = held.now.state(&key.0).and_then(|state| state.seat(key.1)).and_then(|seat| seat.occupant());
                let other = known.is_some_and(|known| known.session != event.session_id) && !event.session_id.is_empty();
                say.says(matches!(source.as_str(), "compact" | "resume" | "clear").then(|| beside("SessionStart", BRIEF)).flatten());
                if other {
                    self.someone_new(&id, &key, event, now, world);
                }
            }
            Kind::SessionEnded { reason } if of.is_none() => {
                say.nothing();
                // With `/clear` and `/resume` another conversation follows in the same program.
                if !matches!(reason.as_deref(), Some("clear" | "resume")) {
                    self.nyx(&id, &key, Do::Lost { seat: key.1, why: "its session ended".into() }, Then::default(), now, world);
                }
            }
            _ => say.nothing(),
        }
    }

    /// The agent ends its turn. It goes on if an answer is due that it has not looked at,
    /// and it may be woken.
    fn turn_ends(&mut self, id: &CouncilId, key: &Key, may: bool, now: Now, world: &dyn World, say: Say) {
        let Some(held) = self.open.get_mut(id) else { return say.nothing() };
        let shut = held.is_shut().is_some() || held.now.paused || held.now.closed;
        let allowed = held.now.wakes.may(&[key.1], now.millis).is_ok();
        let agent = held.now.state(&key.0).and_then(|state| state.seat(key.1)).map(|seat| seat.agent);
        let Some(desk) = held.desks.get_mut(key) else { return say.nothing() };
        if desk.due.is_none() {
            return say.nothing();
        }
        let used_up = agent.is_some_and(|agent| world.used_up(agent));
        match desk.due.clone() {
            Some(due) if may && allowed && !shut && !used_up && desk.bell == Bell::Rests => {
                let ring = Ring::at_the_end(key.clone(), due.notice, say);
                self.write_ring(id, ring, due.wake.unwrap_or_default(), used_up, now, world);
            }
            _ => {
                // Its hook that waits comes in a moment, or the pane says that it rests.
                desk.again = Some(now.at + PARKS);
                say.nothing();
            }
        }
    }

    /// Another conversation in the same program: nothing that was signed is its own.
    fn someone_new(&mut self, id: &CouncilId, key: &Key, event: &HookEvent, now: Now, world: &dyn World) {
        let Some(binding) = self.open.get(id).and_then(|held| held.desks.get(key)?.binding.clone()) else { return };
        let via = match binding.via {
            Via::Process { agent } => Via::Process { agent },
            // Its server is not known before it calls.
            Via::Server { .. } => Via::Server { server: None, thread: event.session_id.clone() },
            Via::Word { .. } => Via::Word { thread: event.session_id.clone() },
        };
        let Some(sits) = world.sits(binding.pane) else { return };
        let mut occupant = serve::occupant(&sits, event.session_id.clone(), None, now);
        occupant.knew = nyx_council::Knowledge::NewSession;
        let sure = binding.sure;
        let then = Then { binds: Some((key.clone(), Binding { via, ..binding })), ..Then::default() };
        self.nyx(id, key, Do::Anew { seat: key.1, occupant, sure }, then, now, world);
    }

    /// Something that NyX saw. It is in the log, and nobody waits for it.
    pub(super) fn nyx(&mut self, id: &CouncilId, key: &Key, what: Do, then: Then, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id).filter(|held| held.is_shut().is_none()) else { return };
        if let Ok(reply) = held.decide(Actor::Nyx, Act::new(what).on(&key.0), now.millis, &mut super::random) {
            self.submit(id, reply, then, now, world);
        }
    }
}
