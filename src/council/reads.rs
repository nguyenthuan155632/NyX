//! What the person reads of Councils in a shell: `list`, `status`, `read`, `log`, `export`
//! and `panes`. None of it changes anything.

use nyx_council::wire::{self, Reply};
use nyx_council::{Actor, Body, BranchId, Code, CouncilId, Hash, Reader, Refusal, SeatId};
use serde_json::{Value, json};

use super::begin::ago;
use super::held::Held;
use super::world::{Does, Now, World};
use super::writer::Job;
use super::which::Pick;
use super::{Councils, Fetch, export};
use crate::instance::council::{Ask, Line};

/// Most events that `log` gives at once.
const LINES: usize = 500;

/// Something of it was left out: all in all, or in the fields it names.
fn is_cut(thing: &Value) -> bool {
    thing["cut"] == true || thing["cut"].as_array().is_some_and(|fields| !fields.is_empty())
}

/// What of `reply` is only the beginning of a text, by the hash of the whole.
pub fn whole(reply: &Reply, body: &Value, branch: &BranchId, reader: Reader) -> Option<Hash> {
    let evidence = match body["verb"].as_str()? {
        "read" => &reply.answer["thing"],
        "evidence" if body["do"] == "show" => &reply.answer["thing"],
        _ => return None,
    };
    if !is_cut(evidence) {
        return None;
    }
    let seen = reply.after.visible_to(branch, reader)?;
    let id = nyx_council::EvidenceId::from(evidence["id"].as_str()?);
    seen.piece(&id)?.body.as_ref().map(|body| body.hash.clone())
}

fn events(held: &Held, from: u64) -> Vec<Value> {
    let who = |actor: &Actor| match actor {
        Actor::Seat(speaker) => speaker.seat.to_string(),
        Actor::Person(person) => format!("you, {}", person.place()),
        Actor::Nyx => "NyX".into(),
    };
    let log = held.now.log();
    let first = if from > 0 { from } else { held.now.seq.saturating_sub(LINES as u64 - 1) };
    log.events()
        .filter(|event| event.seq >= first)
        .take(LINES)
        .map(|event| {
            let mut what = serde_json::to_value(&event.body).unwrap_or_default();
            // Whoever has the code and the pane could sit down with it.
            if matches!(event.body, Body::Invited { .. })
                && let Some(invited) = what.as_object_mut().and_then(|map| map.values_mut().next()).and_then(Value::as_object_mut)
            {
                invited.remove("code");
            }
            json!({ "seq": event.seq, "at": event.at, "by": who(&event.by), "branch": event.branch, "what": what })
        })
        .collect()
}

fn status(held: &Held, branch: &BranchId, now: Now) -> Option<Value> {
    let council = &held.now;
    let seen = council.visible_to(branch, Reader::Person)?;
    let seat = |id: SeatId| held.desks.get(&held.root(branch, id));
    let seats: Vec<Value> = seen
        .seats()
        .iter()
        .map(|s| {
            let desk = seat(s.id);
            // The sentence that the person has to send, where nothing else does.
            json!({ "seat": s.id, "agent": s.agent, "state": s.state, "known": s.sure, "pane": desk.and_then(|desk| desk.pane), "tell": desk.and_then(|desk| desk.mark.as_ref()) })
        })
        .collect();
    let standing = seen.standing();
    let envelopes: Vec<Value> = seen.envelopes().filter(|envelope| envelope.is_closed()).map(|envelope| json!({ "id": envelope.id, "sealed": envelope.sealed.keys().collect::<Vec<_>>() })).collect();
    Some(json!({
        "ok": true, "seq": council.seq, "council": council.id, "objective": seen.objective().map(|objective| &objective.text),
        "mode": seen.mode(), "phase": seen.phase(), "paused": council.paused || held.stuck, "interrupted": council.interrupted, "closed": council.closed,
        "read_only": held.read_only, "missing": held.missing, "seats": seats, "envelopes": envelopes,
        "wakes": { "allowed": council.wakes.allowed, "used": council.wakes.used.len(), "left": council.wakes.left() },
        "plan": standing.id, "approved": standing.is_valid(), "needs": council.needs(branch), "left": wire::left(council, branch, now.millis),
    }))
}

impl Councils {
    /// A command of the person that is no order.
    pub(super) fn looks(&mut self, ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        let verb = ask.body["verb"].as_str().unwrap_or_default().to_string();
        match verb.as_str() {
            "panes" => return line.answer(&self.panes(world)),
            "help" => return line.answer(&wire::help(ask.body["about"].as_str()).unwrap_or_else(|refusal| refusal.json())),
            "list" | "read" | "log" | "export" | "status" => {}
            "join" => return line.answer(&Refusal::new(Code::NotMember, "No agent runs above this command. Give the sentence to the agent, and it joins itself.").json()),
            _ => return line.answer(&Refusal::new(Code::NotMember, "That is for an agent with a seat. In a shell there are `new`, `panes`, `list`, `status`, `read`, `log` and `export`, and what the person decides: see `nyx council help person`.").json()),
        }
        if !self.index_is_read() {
            return self.later(ask, line);
        }
        if verb == "list" {
            return line.answer(&self.list(now));
        }
        // A word without a name is the thing to read, or the Council.
        let id = match self.pick(ask.body["council"].as_str(), false) {
            Pick::One(id) => id,
            Pick::Opens(id) => return self.opens(id, ask, line),
            Pick::None(refusal) => return line.answer(&refusal.json()),
        };
        let branch = ask.body["branch"].as_str().map_or_else(BranchId::main, BranchId::from);
        let Some(held) = self.open.get(&id) else { return };
        let Some(seen) = held.now.visible_to(&branch, Reader::Person) else {
            return line.answer(&Refusal::new(Code::WrongBranch, "There is no such branch.").json());
        };
        let value = match verb.as_str() {
            "status" => status(held, &branch, now),
            "log" => {
                let from = ask.body["from"].as_u64().or_else(|| ask.body["from"].as_str()?.parse().ok()).unwrap_or(0);
                Some(json!({ "ok": true, "council": id, "seq": held.now.seq, "events": events(held, from) }))
            }
            "export" => Some(json!({ "ok": true, "council": id, "name": export::name(&held.now), "text": export::markdown(&held.now, &seen, ask.body["names"] == true) })),
            _ => {
                let thing = ask.body["id"].as_str().unwrap_or("plan");
                match wire::show(&seen, thing) {
                    Ok(thing) => {
                        let value = json!({ "ok": true, "council": id, "seq": held.now.seq, "thing": thing });
                        let hash = value["thing"]["body"].as_str().filter(|_| is_cut(&value["thing"])).map(|hash| Hash(hash.into()));
                        if let Some(hash) = hash {
                            return self.fetch(&id, hash, &branch, Reader::Person, value, line);
                        }
                        Some(value)
                    }
                    Err(refusal) => Some(refusal.json()),
                }
            }
        };
        line.answer(&value.unwrap_or_default());
    }

    fn list(&self, now: Now) -> Value {
        let all: Vec<Value> = self
            .index()
            .iter()
            .map(|entry| self.open.get(&entry.id).and_then(Held::entry).unwrap_or_else(|| entry.clone()))
            .map(|entry| {
                let interrupted = entry.state != super::store::EntryState::Closed && !self.open.contains_key(&entry.id);
                json!({ "council": entry.id, "title": entry.title, "state": if interrupted { json!("interrupted") } else { json!(entry.state) }, "folder": entry.folder, "changed": ago(entry.at, now.millis) })
            })
            .collect();
        json!({ "ok": true, "councils": all })
    }

    /// The agents that can be invited, by the number of their pane.
    fn panes(&self, world: &dyn World) -> Value {
        let all: Vec<Value> = world
            .panes()
            .into_iter()
            .filter_map(|pane| {
                let sits = world.sits(pane).filter(|sits| sits.does != Does::Ended)?;
                let seat = self.desks(|desk| desk.pane == Some(pane) && desk.binding.is_some()).into_iter().next();
                Some(json!({
                    "pane": pane, "agent": sits.agent, "title": world.title(pane), "folder": sits.folder.or_else(|| world.folder(pane)),
                    "council": seat.as_ref().map(|(id, _)| id), "seat": seat.as_ref().map(|(_, key)| key.1),
                }))
            })
            .collect();
        json!({ "ok": true, "panes": all })
    }

    /// Answers with `value` once the whole text of it was read from its file.
    pub(super) fn fetch(&mut self, id: &CouncilId, hash: Hash, branch: &BranchId, reader: Reader, value: Value, line: Line) {
        let ticket = self.ticket();
        self.fetches.push(Fetch { ticket, council: id.clone(), branch: branch.clone(), reader, value, line });
        self.write(Job::Thing { id: id.clone(), hash, ticket });
    }

    pub(super) fn fetched(&mut self, ticket: u64, text: Option<String>) {
        let Some(at) = self.fetches.iter().position(|fetch| fetch.ticket == ticket) else { return };
        let Fetch { council, branch, reader, mut value, line, .. } = self.fetches.swap_remove(at);
        let seen = self.open.get(&council).and_then(|held| held.now.visible_to(&branch, reader));
        match (seen, text) {
            (Some(seen), Some(text)) => {
                value["thing"]["text"] = seen.text(&text).into();
                value["thing"]["cut"] = false.into();
            }
            _ => value["thing"]["missing"] = true.into(),
        }
        line.answer(&value);
    }
}
