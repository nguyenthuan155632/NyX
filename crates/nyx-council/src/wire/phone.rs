//! What a phone is sent, and what it may do. It gets the newest state and no
//! list of what happened; long texts are fetched when they are opened.

use serde_json::{Value, json};

use crate::act::{Act, Do, Whose};
use crate::council::Council;
use crate::decision::Decision;
use crate::ids::{BranchId, Millis, Seq};
use crate::moves::{Waiting, deadlock, waits_on};
use crate::needs::Need;
use crate::refusal::{Code, Refusal, no};
use crate::state::State;
use crate::visible::{Reader, Visible};
use crate::wire::done::left;
use crate::wire::show::{self, object, word};

/// Most bytes of an entry of the list, and of a whole Council.
pub const MAX_ENTRY: usize = 300;
pub const MAX_WHOLE: usize = 40_000;
/// Most bytes of a card. One that has more says what of it was cut.
const MAX_CARD: usize = 12_000;
/// Of one piece of a long text.
pub const MAX_PIECE: usize = 64 * 1024;
const TURNS: usize = 20;

fn cut(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// The first thing that is asked of the person, over all branches, and how
/// much waits for it. Of several Councils the one with the most is on top.
fn first(council: &Council) -> Option<(BranchId, Need, usize, usize)> {
    let mut all = Vec::new();
    for b in &council.branches {
        let Some(state) = council.state(&b.id) else { continue };
        for need in council.needs(&b.id).into_iter().filter(Need::is_urgent) {
            let waits = need.decision().map_or(0, |d| waits_on(state, d).count());
            all.push((b.id.clone(), need, waits));
        }
    }
    let n = all.len();
    let most = all.iter().map(|a| a.2).max()?;
    all.into_iter().find(|a| a.2 == most).map(|(b, need, waits)| (b, need, waits, n))
}

/// One line of the list, sent also while no screen of it is open. None: one of
/// the agents is kept on the Mac.
pub fn entry(council: &Council, told: bool) -> Option<Value> {
    let main = BranchId::main();
    let seen = council.visible_to(&main, Reader::Phone { told })?;
    let title = seen.objective().map_or("", |o| &o.text);
    let of = |title: usize| {
        let need = first(council).map(|(branch, need, waits, n)| {
            let kind = serde_json::to_value(&need).unwrap_or_default();
            let kind = match &kind {
                Value::Object(map) => map.keys().next().cloned().unwrap_or_default(),
                other => other.as_str().unwrap_or("").to_owned(),
            };
            object([
                ("is", kind.into()),
                ("on", json!(need.decision())),
                ("branch", if branch.is_main() { Value::Null } else { json!(branch) }),
                ("waits", waits.into()),
                ("of", n.into()),
            ])
        });
        object([
            ("id", json!(council.id)),
            ("seq", council.seq.into()),
            ("title", cut(seen.objective().map_or("", |o| &o.text), title).into()),
            ("phase", json!(seen.phase())),
            ("paused", council.paused.into()),
            ("closed", council.closed.into()),
            ("need", json!(need)),
        ])
    };
    // Bytes count here, and a letter can have four of them.
    let mut max = 80.min(title.chars().count().max(1));
    loop {
        let value = of(max);
        if value.to_string().len() < MAX_ENTRY || max <= 8 {
            return Some(value);
        }
        max -= 8;
    }
}

/// A Council as the phone draws it: every row, and no long text.
pub fn whole(council: &Council, branch: &BranchId, told: bool, at: Millis) -> Option<Value> {
    let seen = council.visible_to(branch, Reader::Phone { told })?;
    for (text, all) in [(160, true), (60, true), (0, true), (0, false)] {
        let mut value = draw(council, branch, &seen, at, text, all);
        if !all {
            fit(&mut value, MAX_WHOLE);
        }
        if value.to_string().len() < MAX_WHOLE {
            return Some(value);
        }
    }
    None
}

/// Shortens the longest list in `all`, or takes out the longest text, until it
/// has less than `max` bytes. What is first in a list is what matters most, and
/// `cut` names what is not whole.
fn fit(all: &mut Value, max: usize) {
    while all.to_string().len() >= max {
        let Value::Object(map) = all else { return };
        let long = |v: &Value| matches!(v, Value::Array(_) | Value::String(_) | Value::Object(_));
        let largest = map.iter().filter(|(key, v)| *key != "cut" && long(v));
        let Some(key) = largest.max_by_key(|(_, v)| v.to_string().len()).map(|(k, _)| k.clone())
        else {
            return;
        };
        match map.get_mut(&key) {
            Some(Value::Array(list)) if list.len() > 1 => list.truncate(list.len() / 2),
            _ => drop(map.remove(&key)),
        }
        let cut = map.entry("cut").or_insert_with(|| json!([]));
        if let Value::Array(cut) = cut
            && !cut.contains(&json!(key))
        {
            cut.push(key.into());
        }
    }
}

fn draw(
    council: &Council,
    branch: &BranchId,
    seen: &Visible<'_>,
    at: Millis,
    text: usize,
    all: bool,
) -> Value {
    let state = seen.for_person();
    let standing = seen.standing();
    let rows: Vec<&Decision> = seen.decisions().iter().filter(|d| seen.is_in_plan(d)).collect();
    let n = rows.len();
    // Where there is no room for all, those that are settled are only counted.
    let rows = rows.into_iter().filter(|d| all || !seen.word(d).is_settled()).take(if all {
        n
    } else {
        100
    });
    let rows: Vec<Value> = rows
        .map(|d| {
            object([
                ("id", json!(d.id)),
                ("revision", d.name().into()),
                ("hash", json!(d.now().map(|r| &r.hash))),
                ("title", cut(&seen.text(&d.title), 80).into()),
                (
                    "text",
                    if text == 0 { Value::Null } else { cut(&seen.text(d.text()), text).into() },
                ),
                ("sign", seen.word(d).sign().into()),
                ("word", word(seen, d).into()),
                ("settled", seen.word(d).is_settled().into()),
                ("approved", standing.is_good(d.id.as_str()).into()),
                (
                    "turns",
                    seen.turns().iter().filter(|t| t.about.as_ref() == Some(&d.id)).count().into(),
                ),
            ])
        })
        .collect();
    let seats: Vec<Value> = seen
        .seats()
        .iter()
        .map(|s| {
            let works = seen
                .tasks()
                .iter()
                .find(|t| t.owner == Some(s.id) && t.state == crate::task::TaskState::Running);
            object([
                ("id", json!(s.id)),
                ("name", seen.name(s.id).into()),
                ("state", json!(s.state)),
                ("known", if s.sure.is_sure() { Value::Null } else { json!(s.sure) }),
                ("task", json!(works.map(|t| &t.id))),
                ("does", json!(works.map(|t| cut(&t.now, 100)))),
            ])
        })
        .collect();
    let tasks: Vec<Value> = seen
        .tasks()
        .iter()
        .take(200)
        .map(|t| {
            object([
                ("id", json!(t.id)),
                ("title", cut(&seen.text(&t.title), 60).into()),
                ("owner", json!(t.owner)),
                ("state", json!(t.state)),
                ("held", t.held.is_some().into()),
            ])
        })
        .collect();
    let needs: Vec<Value> =
        council.needs(branch).iter().take(30).map(|n| card(state, seen, n)).collect();
    let branches: Vec<Value> = council
        .branches
        .iter()
        .filter(|b| !b.id.is_main())
        .map(
            |b| json!({ "id": b.id, "name": cut(&b.name, 60), "from": b.parent, "state": b.state }),
        )
        .collect();
    object([
        ("id", json!(council.id)),
        ("seq", council.seq.into()),
        ("branch", json!(branch)),
        ("title", cut(seen.objective().map_or("", |o| &o.text), 300).into()),
        ("objective", json!(seen.objective().map(|o| o.n))),
        ("mode", json!(seen.mode())),
        ("phase", json!(seen.phase())),
        ("policy", json!(seen.policy())),
        ("paused", council.paused.into()),
        ("frozen", seen.is_frozen().into()),
        ("closed", council.closed.into()),
        ("seats", seats.into()),
        ("rows", rows.into()),
        ("of", n.into()),
        ("needs", needs.into()),
        ("tasks", tasks.into()),
        ("branches", branches.into()),
        (
            "plan",
            json!({
                "name": standing.name(), "n": standing.n, "hash": standing.id,
                "holds": standing.is_valid(), "held": standing.held,
            }),
        ),
        ("tally", json!(state.map(State::tally))),
        ("budget", json!(left(council, branch, at))),
        (
            "wakes",
            json!({
                "allowed": council.wakes.allowed, "left": council.wakes.left(),
                "limit": council.wakes.limit,
            }),
        ),
        ("joined", json!(seen.joined())),
        ("landed", json!(seen.landed())),
        ("talk", seen.turns().iter().filter(|t| t.about.is_none()).count().into()),
        ("may_land", council.start.as_ref().is_some_and(|s| s.phone_may_land).into()),
    ])
}

/// What the person is asked, with all that has to be seen to answer.
pub(crate) fn card(state: Option<&State>, seen: &Visible<'_>, need: &Need) -> Value {
    let mut all = object([("is", json!(need)), ("urgent", need.is_urgent().into())]);
    let more = state.map_or(Value::Null, |s| more(s, seen, need));
    if let (Value::Object(all), Value::Object(more)) = (&mut all, more) {
        all.extend(more);
    }
    fit(&mut all, MAX_CARD);
    all
}

fn waits(w: &Waiting) -> Value {
    json!({
        "agents": w.agents.len(), "tasks": w.tasks.len(), "experiments": w.experiments,
        "points": w.points.len(),
    })
}

fn more(s: &State, seen: &Visible<'_>, need: &Need) -> Value {
    match need {
        Need::Decide(id) => {
            let Some(card) = deadlock(s, id) else { return Value::Null };
            let positions: Vec<Value> = card
                .positions
                .iter()
                .map(|p| {
                    object([
                        ("who", seen.name(p.seat).into()),
                        ("seat", json!(p.seat)),
                        ("text", p.text.clone().into()),
                        ("evidence", json!(p.evidence.as_ref().map(|e| e.to_string()))),
                        ("would_change_if", p.would_change_if.clone().into()),
                        ("if_wrong", p.if_wrong.clone().into()),
                        ("fair", json!(p.fair.map(|f| if f { "confirmed" } else { "not fair" }))),
                    ])
                })
                .collect();
            let revision = s.decision(id).map(Decision::name);
            let agreed: Vec<Value> = card
                .agreed
                .iter()
                .take(6)
                .map(|(id, text)| json!({ "id": id, "text": cut(text, 120) }))
                .collect();
            object([
                ("question", card.question.into()),
                ("revision", json!(revision)),
                ("agreed", agreed.into()),
                ("positions", positions.into()),
                ("ways", json!(card.ways)),
                ("waits", waits(&card.waits)),
            ])
        }
        Need::Approve { changed, .. } => {
            let standing = seen.standing();
            let changed: Vec<Value> = changed
                .iter()
                .take(40)
                .map(|p| {
                    let d = s.decision(&p.as_str().into());
                    let since = standing.approval.as_ref().map_or(0, |a| a.at);
                    let old = d.and_then(|d| d.revisions.iter().rev().find(|r| r.at <= since));
                    let old =
                        old.map(|r| &r.wording.text).filter(|t| d.is_some_and(|d| d.text() != *t));
                    object([
                        ("part", json!(p)),
                        ("was", json!(old.map(|t| cut(t, 300)))),
                        ("now", json!(d.map(|d| cut(d.text(), 300)))),
                        ("title", json!(s.task(&p.as_str().into()).map(|t| &t.title))),
                    ])
                })
                .collect();
            let over: Vec<Value> = s
                .decisions
                .iter()
                .filter(|d| s.is_in_plan(d))
                .flat_map(|d| s.seats.iter().filter_map(move |x| Some((d, d.stance(x.id)?))))
                .filter(|(_, x)| x.say.is_no())
                .map(|(d, x)| {
                    json!({
                        "decision": d.id, "who": seen.name(x.seat), "why": cut(&x.why, 200),
                    })
                })
                .collect();
            let commands: Vec<String> = s.checks.iter().map(|c| c.command.join(" ")).collect();
            object([
                ("name", standing.name().into()),
                ("changed", changed.into()),
                ("objections", over.into()),
                ("commands", commands.into()),
                ("tally", json!(s.tally())),
            ])
        }
        Need::Question(id) => {
            let note = seen.note(id);
            object([
                ("who", json!(note.as_ref().map(|n| seen.name(n.note.seat)))),
                ("text", json!(note.as_ref().and_then(|n| n.text))),
                ("about", json!(note.as_ref().map(|n| &n.note.about))),
            ])
        }
        Need::Confirm(id) | Need::Shaken(id) | Need::Reopen(id) | Need::Rival(id) => {
            let Some(d) = s.decision(id) else { return Value::Null };
            let why = d.shaken.as_ref().or(d.confirm.as_ref().map(|c| &c.why));
            object([
                ("question", d.title.clone().into()),
                ("revision", d.name().into()),
                ("hash", json!(d.now().map(|r| &r.hash))),
                ("text", cut(d.text(), 600).into()),
                ("why", json!(why)),
                ("waits", waits(&waits_on(s, id))),
            ])
        }
        Need::Vouch { seat, .. } | Need::Lost(seat) => json!({ "who": seen.name(*seat) }),
        _ => Value::Null,
    }
}

/// Turns of one topic, the newest last; `before` is the number of the oldest
/// that is there already. An empty `decision` is the open talk.
pub fn phone_turns(seen: &Visible<'_>, decision: &str, before: Option<Seq>, count: usize) -> Value {
    let here = seen.turns().iter().filter(|t| match &t.about {
        Some(d) => d.as_str() == decision,
        None => decision.is_empty(),
    });
    let here: Vec<_> = here.filter(|t| before.is_none_or(|b| t.at < b)).collect();
    let from = here.len().saturating_sub(count.clamp(1, TURNS));
    let turns: Vec<Value> = here[from..]
        .iter()
        .map(|t| {
            let mut one = show::turn(seen, t);
            if let Value::Object(map) = &mut one {
                map.insert("seq".into(), t.at.into());
            }
            one
        })
        .collect();
    json!({ "decision": decision, "turns": turns, "more": from > 0 })
}

/// A part of one thing, as text in JSON, from byte `from` on.
pub fn phone_thing(
    seen: &Visible<'_>,
    id: &str,
    from: usize,
    max: usize,
) -> Result<Value, Refusal> {
    let all = show::named(seen, id)?.to_string();
    let edge = |mut at: usize| {
        at = at.min(all.len());
        while !all.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let from = edge(from);
    let to = edge(from + max.clamp(4, MAX_PIECE));
    Ok(json!({ "id": id, "from": from, "bytes": all.len(), "part": all[from..to] }))
}

/// Reads an act of a phone: an [`Act`] with an `op` and the time of the tap.
/// What is for the Mac is refused when it is decided.
pub fn phone_act(body: &Value) -> Result<Act, Refusal> {
    let mut body = body.clone();
    crate::guard::clean(&mut body);
    if body.to_string().len() > crate::limits::MAX_MESSAGE {
        return no(Code::TooLarge, "That is too long.");
    }
    let Ok(mut act) = serde_json::from_value::<Act>(body) else {
        return no(
            Code::WrongUse,
            "This phone and this Mac do not understand each other. Update them.",
        );
    };
    if act.op.is_none() || act.made.is_none() {
        return no(
            Code::WrongUse,
            "An act of a phone has an `op` and the time at which it was made.",
        );
    }
    if let Do::Attach(e) = &mut act.what {
        if e.checks.is_some() {
            return no(Code::NotAllowed, "Checks are run on the Mac.");
        }
        // NyX saw nothing of what was done on a phone.
        e.seen = crate::evidence::Seen::OnlyTold;
    }
    let of_person = match act.what.whose() {
        Whose::Person | Whose::Mac | Whose::SeatOrPerson | Whose::PersonOrNyx => {
            !matches!(act.what, Do::Landed { .. })
        }
        Whose::Seat | Whose::Nyx => false,
    };
    if of_person { Ok(act) } else { no(Code::NotAllowed, "That is not done from a phone.") }
}
