//! What the person does. [`Councils::person`] is the one way for it, and the window will
//! call it. Until the window can, `nyx council open`, `rule`, `approve` and the like of a
//! shell come here through [`Councils::ordered`], which refuses everyone who has an agent
//! above it. No tool, no hook and no verb of an agent leads here.

use std::collections::{BTreeMap, BTreeSet};

use nyx_council::{Act, Actor, AgentKind, BranchId, Code, CouncilId, Do, Mode, OpId, PartId, Policy, Refusal, SeatId, SeatState, Start, WaitId, named};
use serde_json::{Map, Value, json};

use super::begin::{Begin, Offers};
use super::binding::{Who, who};
use super::held::{Answer, Place, Then};
use super::serve::invitations;
use super::world::{Now, World};
use super::which::Pick;
use super::Councils;
use crate::instance::council::{Ask, Line};

type Got<T> = Result<T, Refusal>;

fn wrong<T>(why: impl Into<String>) -> Got<T> {
    Err(Refusal::new(Code::WrongUse, why))
}

/// The fields of an order, which the command has made from its words.
struct Order<'a>(&'a Map<String, Value>);

impl Order<'_> {
    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str().map(str::trim).filter(|text| !text.is_empty())
    }

    fn needs(&self, key: &str) -> Got<&str> {
        self.text(key).map_or_else(|| wrong(format!("`{key}` is missing.")), Ok)
    }

    fn is(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool) == Some(true)
    }

    fn number(&self, key: &str) -> Got<Option<u32>> {
        match self.0.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value.as_u64().and_then(|n| u32::try_from(n).ok()).map_or_else(|| wrong(format!("`{key}` is a number.")), |n| Ok(Some(n))),
        }
    }

    fn list(&self, key: &str) -> Vec<&str> {
        self.0.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
    }

    fn seat(&self, key: &str) -> Got<SeatId> {
        seat(self.needs(key)?)
    }

    fn word<T: serde::de::DeserializeOwned>(&self, key: &str) -> Got<Option<T>> {
        self.text(key).map(|word| serde_json::from_value(Value::from(word)).or_else(|_| wrong(format!("`{key}` cannot be {word:?}.")))).transpose()
    }
}

fn seat(text: &str) -> Got<SeatId> {
    SeatId::parse(text).map_or_else(|| wrong(format!("{text:?} is no seat: they are called a, b, c, d, e.")), Ok)
}

fn agent(word: &str) -> Option<AgentKind> {
    match word {
        "claude" => Some(AgentKind::Claude),
        "codex" => Some(AgentKind::Codex),
        _ => None,
    }
}

/// What an order on a Council comes to.
fn act(order: &Order<'_>) -> Got<Do> {
    Ok(match order.needs("do")? {
        "open" => Do::Reveal { envelope: order.needs("envelope")?.into(), hold_back: BTreeMap::new() },
        "rule" => {
            let (decision, revision) = wording(order)?;
            if revision == Default::default() {
                return wrong("Name the wording as well, as `d3@2#9f2c41`: another may be in force meanwhile.");
            }
            let yes = match order.needs("say")? {
                "yes" => true,
                "no" => false,
                _ => return wrong("Say `yes` or `no`."),
            };
            Do::Rule { decision, revision, yes, why: order.text("why").map(String::from) }
        }
        "later" => Do::Later { decision: wording(order)?.0 },
        "confirm" => {
            let (decision, revision) = wording(order)?;
            Do::Confirm { decision, revision }
        }
        "approve" => {
            let plan = order.needs("plan")?;
            if plan.len() != 64 || !plan.bytes().all(|b| b.is_ascii_hexdigit()) {
                return wrong("Name the whole plan that you have read, as `nyx council read plan` has it.");
            }
            Do::Approve { plan: nyx_council::Hash(plan.to_ascii_lowercase()), without: order.list("without").into_iter().map(PartId::from).collect::<BTreeSet<_>>() }
        }
        "pause" => Do::Pause,
        "resume" => Do::Resume,
        "close" => Do::Close { anyway: order.is("anyway") },
        "vouch" => {
            let yes = match order.needs("say")? {
                "yes" => true,
                "no" => false,
                _ => return wrong("Say `yes` or `no`."),
            };
            Do::Vouch { id: WaitId::from(order.needs("id")?), yes }
        }
        "wakes" => {
            let allowed = match order.text("say") {
                Some("on") => Some(true),
                Some("off") => Some(false),
                None => None,
                _ => return wrong("Say `on` or `off`."),
            };
            let seats = order.list("seats").into_iter().map(seat).collect::<Got<Vec<_>>>()?;
            Do::Wakes { allowed, limit: order.number("limit")?, seats: (!seats.is_empty()).then_some(seats) }
        }
        "detach" => Do::Detach { seat: order.seat("seat")? },
        other => return wrong(format!("There is no such act: {other:?}.")),
    })
}

fn wording(order: &Order<'_>) -> Got<(nyx_council::DecisionId, nyx_council::Rev)> {
    let text = order.needs("decision")?;
    named(text).map_or_else(|| wrong(format!("{text:?} is no point: write it as `d3@2#9f2c41`.")), Ok)
}

/// What `nyx council new` has chosen.
fn start(order: &Order<'_>, offers: &Offers) -> Got<(Start, Vec<Place>)> {
    let mut seats = Vec::new();
    let mut places = Vec::new();
    for seat in order.0.get("seats").and_then(Value::as_array).into_iter().flatten() {
        let word = seat["agent"].as_str().and_then(agent);
        let Some(agent) = word else { return wrong("A seat is `claude`, `codex`, or the number of a pane with one of them.") };
        seats.push(agent);
        places.push(seat["pane"].as_u64().map_or(Place::New, Place::Pane));
    }
    let mut start = Start::new(order.needs("objective")?, order.word::<Mode>("mode")?.unwrap_or(Mode::Debate), &seats);
    start.policy = order.word::<Policy>("policy")?.unwrap_or(offers.policy);
    start.budget = offers.budget.clone();
    start.alone = order.0.get("alone").and_then(Value::as_bool);
    // None of these is on unless the person says so here, whatever the settings are.
    (start.commits_for_seats, start.shared, start.names) = (order.is("commits"), order.is("shared"), order.is("names"));
    let wakes = if order.is("wakes") { Some(offers.wakes) } else { order.number("wakes")? };
    if let Some(limit) = wakes {
        (start.wakes, start.wake_limit) = (limit > 0, limit);
    }
    for (key, value) in [("turns", &mut start.budget.turns), ("rounds", &mut start.budget.rounds), ("minutes", &mut start.budget.minutes), ("experiments", &mut start.budget.experiments)] {
        *value = order.number(key)?.unwrap_or(*value);
    }
    Ok((start, places))
}

/// Panes by their number become the program that runs there.
fn name_panes(body: &mut Value, world: &dyn World) -> Got<()> {
    for seat in body.get_mut("seats").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(pane) = seat["pane"].as_u64().filter(|_| seat["agent"].is_null()) else { continue };
        let Some(sits) = world.sits(pane) else { return wrong(format!("There is no agent in pane {pane}. `nyx council panes` lists them.")) };
        seat["agent"] = json!(sits.agent);
    }
    Ok(())
}

impl Councils {
    /// An act of the person. It is answered on `line` once it is written.
    #[allow(clippy::too_many_arguments)]
    pub fn person(&mut self, id: &CouncilId, branch: &BranchId, what: Do, op: Option<OpId>, place: Option<Place>, line: Line, now: Now, world: &dyn World) {
        let Some(held) = self.open.get_mut(id) else { return line.answer(&Refusal::new(Code::Unknown, "There is no such Council.").json()) };
        if let Some(why) = &held.read_only {
            return line.answer(&Refusal::new(Code::Closed, format!("This Council can only be read. {why}")).json());
        }
        // After a full disk it is paused here and not in the log. Going on writes both.
        let was_stuck = held.stuck;
        if was_stuck && !matches!(what, Do::Resume) {
            return line.answer(&Refusal::new(Code::CannotSave, "The disk did not take the last act. Go on with `nyx council resume` once there is room.").json());
        }
        if was_stuck
            && !held.now.paused
            && let Ok(reply) = held.decide(Actor::window(), Act::new(Do::Pause), now.millis, &mut super::random)
        {
            held.stuck = false;
            self.submit(id, reply, Then::default(), now, world);
        }
        let Some(held) = self.open.get_mut(id) else { return };
        held.stuck = false;
        let invites = match &what {
            Do::Invite { seat, .. } | Do::Replace { seat, .. } => Some(*seat),
            _ => None,
        };
        let act = Act { op, ..Act::new(what).on(branch) };
        let reply = match held.decide(Actor::window(), act, now.millis, &mut super::random) {
            Ok(reply) => reply,
            Err(refusal) => {
                held.stuck = was_stuck && held.is_idle();
                return line.answer(&refusal.json());
            }
        };
        let mut value = json!({ "ok": true, "seq": reply.after.seq });
        let mut places = Vec::new();
        if let Some(seat) = invites {
            let key = held.root(branch, seat);
            let mut seats = invitations(&reply);
            if let (Some(place), Some(seat)) = (place, seats.first_mut()) {
                match place {
                    Place::Pane(pane) => seat["pane"] = pane.into(),
                    Place::New => seat["new"] = true.into(),
                }
                places.push((key, place));
            }
            value["seats"] = seats.into();
        }
        self.submit(id, reply, Then { places, answer: Some(Answer::to(line, value)), ..Then::default() }, now, world);
    }

    /// The same from `nyx council` in a shell of NyX, for as long as there is no window for
    /// it. The process above the command decides if it is the person.
    pub(super) fn ordered(&mut self, mut ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        if !matches!(who(&ask, self.own, world), Who::Person(_)) {
            return line.answer(&Refusal::new(Code::NeedsPerson, "Only the person does that, in a shell of NyX that no agent runs in. Ask for it with `ask`.").json());
        }
        if let Err(refusal) = name_panes(&mut ask.body, world) {
            return line.answer(&refusal.json());
        }
        let op = ask.body["op"].as_str().map(OpId::from).filter(OpId::is_form);
        let Some(map) = ask.body.as_object() else { return line.answer(&Refusal::new(Code::WrongUse, "That is no order.").json()) };
        let order = Order(map);
        if order.text("do") == Some("new") {
            let folder = order.text("folder").map(std::path::PathBuf::from).filter(|folder| folder.is_absolute() && folder.is_dir());
            let begin = start(&order, &self.offers).and_then(|(start, places)| match folder {
                Some(folder) => Ok(Begin { start, places, folder, op }),
                None => wrong("The folder is not there."),
            });
            return match begin {
                Ok(begin) => self.begin(begin, line, now, world),
                Err(refusal) => line.answer(&refusal.json()),
            };
        }
        let id = match self.pick(order.text("council"), true) {
            Pick::One(id) => id,
            Pick::Opens(id) => return self.opens(id, ask, line),
            Pick::None(refusal) => return line.answer(&refusal.json()),
        };
        let branch = order.text("branch").map_or_else(BranchId::main, BranchId::from);
        let invites = order.text("do") == Some("invite");
        let act = if invites { self.invites(&id, &branch, &order, world) } else { act(&order).map(|act| (act, None)) };
        match act {
            Ok((what, place)) => self.person(&id, &branch, what, op, place, line, now, world),
            Err(refusal) => line.answer(&refusal.json()),
        }
    }

    /// A seat is offered again, or to someone else.
    fn invites(&self, id: &CouncilId, branch: &BranchId, order: &Order<'_>, world: &dyn World) -> Got<(Do, Option<Place>)> {
        let seat = order.seat("seat")?;
        let pane = order.0.get("pane").and_then(Value::as_u64);
        let known = self.open.get(id).and_then(|held| held.now.state(branch)?.seat(seat));
        let agent = match (order.text("agent").map(agent), pane, known) {
            (Some(None), ..) => return wrong("The program is `claude` or `codex`."),
            (Some(agent), ..) => agent,
            (None, Some(pane), _) => world.sits(pane).map(|sits| sits.agent),
            (None, None, known) => known.map(|seat| seat.agent),
        };
        let Some(agent) = agent else { return wrong("Say which program it is for: `claude` or `codex`.") };
        if let Some(pane) = pane {
            self.can_sit(pane, agent, world)?;
        }
        // Someone sits there, or did and may come back: the new one takes its place.
        let what = match known.filter(|seat| matches!(seat.state, SeatState::Present | SeatState::Gone)) {
            Some(_) => Do::Replace { seat, agent },
            None => Do::Invite { seat, agent: Some(agent) },
        };
        Ok((what, Some(pane.map_or(Place::New, Place::Pane))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(body: Value) -> Got<Do> {
        act(&Order(body.as_object().unwrap()))
    }

    #[test]
    fn an_order_names_exactly_what_it_is_about() {
        let hash = "9f".repeat(32);
        assert_eq!(order(json!({ "do": "approve", "plan": hash })), Ok(Do::Approve { plan: nyx_council::Hash(hash.clone()), without: BTreeSet::new() }));
        assert!(matches!(order(json!({ "do": "rule", "decision": "d3@2#9f2c41", "say": "yes" })), Ok(Do::Rule { yes: true, .. })));
        for bad in [
            json!({ "do": "approve" }),
            json!({ "do": "approve", "plan": "9f2c41" }),
            json!({ "do": "rule", "decision": "d3", "say": "yes" }),
            json!({ "do": "rule", "decision": "d3@2#9f2c41" }),
            json!({ "do": "rule", "decision": "d3@2#9f2c41", "say": "maybe" }),
            json!({ "do": "wakes", "seats": ["z"] }),
            json!({ "do": "wakes", "say": "on", "limit": -1 }),
            json!({ "do": "land" }),
            json!({}),
        ] {
            assert_eq!(order(bad.clone()).unwrap_err().code, Code::WrongUse, "{bad}");
        }
    }

    #[test]
    fn nothing_that_costs_or_changes_files_is_on_unless_it_was_said() {
        let of = |body: Value| start(&Order(body.as_object().unwrap()), &Offers { wakes: 7, ..Offers::default() }).unwrap();
        let two = json!([{ "agent": "claude", "pane": 7 }, { "agent": "codex" }]);
        let (plain, places) = of(json!({ "objective": "x", "seats": two }));
        assert_eq!((plain.wakes, plain.commits_for_seats, plain.shared, plain.names), (false, false, false, false));
        assert_eq!(places, [Place::Pane(7), Place::New]);
        let (all, _) = of(json!({ "objective": "x", "seats": two, "wakes": 5, "commits": true, "mode": "build", "turns": 3 }));
        assert_eq!((all.wakes, all.wake_limit, all.commits_for_seats, all.mode, all.budget.turns), (true, 5, true, Mode::Build, 3));
        assert!(!of(json!({ "objective": "x", "seats": two, "wakes": 0 })).0.wakes);
        let offered = of(json!({ "objective": "x", "seats": two, "wakes": true })).0;
        assert_eq!((offered.wakes, offered.wake_limit), (true, 7));
    }
}
