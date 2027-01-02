//! The answers to what was done, and what an agent is told of the whole.

use serde_json::{Map, Value, json};

use crate::act::Start;
use crate::council::Council;
use crate::event::{Body, Event};
use crate::ids::{BranchId, Millis, SeatId, Seq};
use crate::limits::{Left, MAX_CLAIM, MAX_CLAIMS, MAX_EVIDENCE, MAX_TURN, Policy, percent};
use crate::refusal::{Code, Refusal};
use crate::visible::Visible;
use crate::wire::brief::brief;
use crate::wire::page::inbox;
use crate::wire::parse::Call;
use crate::wire::show::{object, word};
use crate::wire::verbs::VERBS;

/// How long `wait` waits at most, in seconds: some clients give a command back
/// after 30.
pub const WAIT_MAX: u64 = 25;

/// The answer of then is gone: the log says what became of it.
pub(super) fn recorded(council: &Council, branch: &BranchId, seq: Seq) -> Result<Value, Refusal> {
    if let Some(Body::Unsure { id, .. }) = council.log().get(seq).map(|e| &e.body) {
        let said = council.log().events().rev().find_map(|e| match &e.body {
            Body::Vouched { id: i, yes } if i == id && e.branch == *branch => Some(*yes),
            _ => None,
        });
        match said {
            None => return Err(not_sure()),
            Some(false) => {
                return Err(Refusal::new(
                    Code::NotAllowed,
                    "The person said that this was not you, so it does not count.",
                ));
            }
            Some(true) => {}
        }
    }
    Ok(json!({ "ok": true, "again": true, "seq": seq, "result": "recorded" }))
}

/// What came of an act: the names of what it made, and never who else did what
/// in secret.
pub(super) fn done(
    council: &Council,
    branch: &BranchId,
    seen: &Visible<'_>,
    call: &Call,
    events: &[Event],
) -> Value {
    let own = seen.seat();
    let mut map = Map::new();
    map.insert("ok".into(), true.into());
    map.insert("seq".into(), council.seq.into());
    let mut put = |key: &str, value: Value| {
        if !value.is_null() {
            map.entry(key.to_owned()).or_insert(value);
        }
    };
    for event in events.iter().filter(|e| e.by.as_seat() == own && e.branch == *branch) {
        match &event.body {
            Body::Said { turn } => {
                put("turn", json!(turn.id));
                if let Some(d) = &turn.about {
                    let topic = seen.topic(d);
                    put("next", json!(topic.next.map(|s| seen.name(s))));
                    put("ended", json!(topic.ended));
                }
                let missed = call.base.map_or(0, |base| {
                    let here = seen.turns().iter().filter(|t| t.about == turn.about);
                    here.filter(|t| t.at > base && t.at < event.seq && t.by.as_seat() != own)
                        .count()
                });
                if missed > 0 {
                    put("missed", missed.into());
                }
            }
            Body::SealedUp { envelope, .. } => {
                put("sealed", json!(envelope));
                let open = seen.envelope(envelope.as_str()).is_some_and(|e| e.is_open());
                put("open", open.into());
            }
            Body::DecisionAdded { id, suggested, .. } => {
                put("decision", json!(seen.decision(id.as_str()).map(|d| d.name())));
                if *suggested {
                    put("suggested", true.into());
                }
            }
            Body::Stood { decision, .. }
            | Body::Reworded { decision, .. }
            | Body::Reopened { decision, .. }
            | Body::Split { decision, .. }
            | Body::ReplacedBy { decision, .. }
            | Body::Linked { decision, .. } => {
                if let Some(d) = seen.decision(decision.as_str()) {
                    put("revision", d.name().into());
                    put("stands", word(seen, d).into());
                }
            }
            Body::Attached { evidence } => put("evidence", json!(evidence.id)),
            Body::ExperimentDrafted { experiment } => put("experiment", json!(experiment.id)),
            Body::ExperimentSigned { id, .. }
            | Body::ExperimentBegan { id, .. }
            | Body::ExperimentEnded { id, .. } => put("experiment", json!(id)),
            Body::TaskAdded { task } => put("task", json!(task.id)),
            Body::TaskChanged { task, state, .. } => {
                put("task", json!(task));
                put("state", json!(state));
            }
            Body::AreaChanged { task, .. } => {
                put("task", json!(task));
                let approved = seen.look().is_approved(task);
                put("approved", approved.into());
                if !approved {
                    put("say", "It is another task now, so the person approves it first.".into());
                }
            }
            Body::ChecksSet { checks } => put("checks", checks.len().into()),
            Body::Noted { id, .. } => put("note", json!(id)),
            Body::Left { .. } => put("left", true.into()),
            _ => {}
        }
    }
    put("inbox", inbox(seen).beside(seen.is_typed()).more.into());
    Value::Object(map)
}

/// The act is kept, and counts for nothing until the person says who it was.
pub(super) fn not_sure() -> Refusal {
    Refusal::new(
        Code::NotSureWho,
        "NyX knows you by your own word only, so this does not count yet. It is kept, and the \
         person is asked. Do not send it again.",
    )
}

/// What is used of the budget, and what is left.
pub fn left(council: &Council, branch: &BranchId, at: Millis) -> Left {
    let Some(s) = council.state(branch) else { return Left::default() };
    let worked = council.worked.until(at);
    let used = percent(worked, s.budget.minutes);
    Left {
        minutes_used: worked / 60_000,
        minutes: s.budget.minutes,
        turns_each: s.budget.turns,
        rounds: s.budget.rounds,
        wakes_left: council.wakes.left(),
        finish: used >= 80,
        used_up: used >= 100,
    }
}

/// What can be said by a seat that is known by its own word only, and counts
/// at once. The rest waits for the person.
const TYPED: [&str; 9] =
    ["brief", "inbox", "wait", "say", "evidence", "ask", "read", "status", "help"];

pub(super) fn joined(
    council: &Council,
    branch: &BranchId,
    seen: &Visible<'_>,
    own: SeatId,
    memory: bool,
) -> Value {
    let typed = seen.is_typed();
    let can: Vec<&str> = VERBS
        .iter()
        .map(|v| v.name)
        .filter(|v| !typed || TYPED.contains(v))
        .filter(|v| *v != "join" && (*v != "recall" || memory))
        .collect();
    let sure = seen.seats().iter().find(|s| s.id == own).map(|s| s.sure);
    let names = council.start.as_deref().is_some_and(|s: &Start| s.names);
    let others: Vec<String> = seen
        .seats()
        .iter()
        .filter(|s| s.id != own && s.is_member())
        .map(|s| if names { seen.name(s.id) } else { s.id.to_string() })
        .collect();
    let other = match others.as_slice() {
        [_] if !names => json!("the other participant"),
        [one] => json!(one),
        all => json!(all),
    };
    object([
        ("ok", true.into()),
        ("v", 1.into()),
        ("seq", council.seq.into()),
        ("council", json!(council.id)),
        ("seat", json!(own)),
        ("branch", if branch.is_main() { Value::Null } else { json!(branch) }),
        ("council_mode", json!(seen.mode())),
        ("phase", json!(seen.phase())),
        ("can", json!(can)),
        (
            "limits",
            json!({
                "turn_chars": MAX_TURN, "claim_chars": MAX_CLAIM, "claims": MAX_CLAIMS,
                "evidence_bytes": MAX_EVIDENCE,
            }),
        ),
        ("wait_max", WAIT_MAX.into()),
        (
            "wakes",
            json!({
                "allowed": council.wakes.is_for(own) && seen.policy() != Policy::Manual,
                "left": council.wakes.left(),
            }),
        ),
        ("known", json!(sure)),
        ("other", other),
        ("brief", brief(council, branch, seen).into()),
    ])
}

pub(super) fn status(
    council: &Council,
    branch: &BranchId,
    seen: &Visible<'_>,
    at: Millis,
) -> Value {
    let own = seen.seat();
    let standing = seen.standing();
    let seats: Vec<Value> = seen
        .seats()
        .iter()
        .map(|s| json!({ "seat": s.id, "who": seen.name(s.id), "state": s.state }))
        .collect();
    let rows = seen.decisions().iter().filter(|d| seen.is_in_plan(d));
    let (settled, open): (Vec<_>, Vec<_>) = rows.partition(|d| seen.word(d).is_settled());
    object([
        ("ok", true.into()),
        ("seq", council.seq.into()),
        ("council", json!(council.id)),
        ("seat", json!(own)),
        ("branch", json!(branch)),
        ("council_mode", json!(seen.mode())),
        ("phase", json!(seen.phase())),
        ("paused", json!(council.paused)),
        ("closed", json!(council.closed)),
        ("seats", seats.into()),
        ("budget", json!(left(council, branch, at))),
        ("points", json!({ "settled": settled.len(), "open": open.len() })),
        ("approved", json!(standing.is_valid())),
        ("due", inbox(seen).beside(seen.is_typed()).due.into()),
    ])
}

pub(super) fn branches(council: &Council, branch: &BranchId, own: SeatId) -> Value {
    let mine = council.sharing(branch, own);
    let all: Vec<Value> = council
        .branches
        .iter()
        .map(|b| {
            let name = if b.id.is_main() { "the main talk" } else { &b.name };
            object([
                ("id", json!(b.id)),
                ("name", name.into()),
                ("from", if b.id.is_main() { Value::Null } else { json!(b.parent) }),
                ("at", if b.id.is_main() { Value::Null } else { json!(b.at) }),
                ("state", json!(b.state)),
                ("you_sit_there", mine.contains(&b.id).into()),
            ])
        })
        .collect();
    json!({ "ok": true, "seq": council.seq, "branches": all })
}
