//! Begins a Council. The window will call [`Councils::begin`] with what was chosen in the
//! start; until it is there, `nyx council new` of the person does.

use std::path::PathBuf;

use nyx_council::{Act, Actor, Budget, Code, Do, Millis, OpId, Policy, Refusal, SeatId, Start};
use serde_json::json;

use super::held::{Answer, Held, Place, Then};
use super::serve::invitations;
use super::world::{Now, World};
use super::{Councils, store};
use crate::instance::council::Line;

/// What the settings say of a start. That it may wake agents is none of it.
#[derive(Clone, Debug)]
pub struct Offers {
    pub policy: Policy,
    /// So many times, where the person allows it and says no number.
    pub wakes: u32,
    pub budget: Budget,
}

impl Default for Offers {
    fn default() -> Self {
        Self { policy: Policy::default(), wakes: nyx_council::WAKES, budget: Budget::default() }
    }
}

pub struct Begin {
    pub start: Start,
    /// Where the agent of each seat is, in the order of `start.seats`.
    pub places: Vec<Place>,
    pub folder: PathBuf,
    pub op: Option<OpId>,
}

impl Councils {
    pub fn begin(&mut self, begin: Begin, line: Line, now: Now, world: &dyn World) {
        if let Err(refusal) = self.can_begin(&begin, world) {
            return line.answer(&refusal.json());
        }
        // The same command sent again, which did not hear the answer.
        let again = begin.op.as_ref().and_then(|op| self.open.iter().find(|(_, held)| held.now.ops.get(op) == Some(&1)));
        if let Some((id, _)) = again {
            return line.answer(&json!({ "ok": true, "again": true, "council": id }));
        }
        let Begin { start, places, folder, op } = begin;
        let held = Held::new(folder.to_string_lossy().into_owned());
        let act = Act { op, ..Act::new(Do::Create(start)) };
        let reply = match held.decide(Actor::window(), act, now.millis, &mut super::random) {
            Ok(reply) => reply,
            Err(refusal) => return line.answer(&refusal.json()),
        };
        let id = reply.after.id.clone();
        let mut seats = invitations(&reply);
        for (seat, place) in seats.iter_mut().zip(&places) {
            match place {
                Place::Pane(pane) => seat["pane"] = (*pane).into(),
                Place::New => seat["new"] = true.into(),
            }
        }
        let places = places.into_iter().enumerate().filter_map(|(n, place)| Some(((nyx_council::BranchId::main(), SeatId::nth(n)?), place))).collect();
        let value = json!({ "ok": true, "council": id, "seats": seats });
        self.open.insert(id.clone(), held);
        self.submit(&id, reply, Then { places, answer: Some(Answer::to(line, value)), ..Then::default() }, now, world);
    }

    fn can_begin(&self, begin: &Begin, world: &dyn World) -> Result<(), Refusal> {
        let wrong = |why: String| Err(Refusal::new(Code::WrongUse, why));
        if begin.places.len() != begin.start.seats.len() {
            return wrong("Each seat needs a place.".into());
        }
        if self.size >= store::MOST_OF_ALL {
            return Err(Refusal::new(Code::Limit, "All Councils together have 2 GB, which is the most. Delete one that is closed first."));
        }
        for (n, (place, agent)) in begin.places.iter().zip(&begin.start.seats).enumerate() {
            let Place::Pane(pane) = place else { continue };
            if begin.places[..n].contains(place) {
                return wrong(format!("Pane {pane} can have one seat only."));
            }
            self.can_sit(*pane, *agent, world)?;
        }
        Ok(())
    }

    /// If the agent in `pane` can be invited.
    pub(super) fn can_sit(&self, pane: u64, agent: nyx_council::AgentKind, world: &dyn World) -> Result<(), Refusal> {
        if world.sits(pane).is_none_or(|sits| sits.agent != agent) {
            return Err(Refusal::new(Code::WrongUse, format!("There is no {} in pane {pane}. `nyx council panes` lists them.", agent.name())));
        }
        if !self.desks(|desk| desk.pane == Some(pane) && desk.binding.is_some()).is_empty() {
            return Err(Refusal::new(Code::WrongUse, format!("The agent in pane {pane} has a seat already, and can have only one.")));
        }
        Ok(())
    }

    /// The agent that [`super::Out::Start`] asked for runs in `pane`, or could not be
    /// started. Its invitation stays, so the person can pass it on.
    pub fn started(&mut self, id: &nyx_council::CouncilId, key: &super::desk::Key, pane: Option<u64>, sentence: String) {
        if let Some(desk) = self.open.get_mut(id).and_then(|held| held.desks.get_mut(key)) {
            desk.pane = pane;
            desk.mark = pane.is_none().then_some(sentence);
        }
    }
}

/// How long ago, for the person.
pub fn ago(at: Millis, now: Millis) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes} min ago"),
        60..2880 => format!("{} h ago", minutes / 60),
        _ => format!("{} days ago", minutes / 1440),
    }
}
