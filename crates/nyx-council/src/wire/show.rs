//! Things as JSON, for whoever reads them. All words come from a [`Visible`].

use serde_json::{Map, Value, json};

use crate::act::Rev;
use crate::actor::Actor;
use crate::claim::Claim;
use crate::decision::Decision;
use crate::envelope::{Answer, Asked, Envelope};
use crate::evidence::{Evidence, Experiment};
use crate::ids::{ClaimId, EvidenceId, ExperimentId, SeatId};
use crate::refusal::{Code, Refusal, no};
use crate::stance::{Say, Stance};
use crate::task::{Task, TaskState};
use crate::turn::Turn;
use crate::visible::Visible;
use crate::wire::page;
use crate::wire::parse::thing;
use crate::word::Word;

/// Lines of evidence that are shown with it.
const HEAD: usize = 20;

/// A map without what says nothing.
pub(super) fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    let empty = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    };
    let kept = fields.into_iter().filter(|(_, v)| !empty(v));
    Value::Object(kept.map(|(k, v)| (k.to_owned(), v)).collect::<Map<_, _>>())
}

pub(super) fn who(seen: &Visible<'_>, by: &Actor) -> String {
    match by {
        Actor::Seat(s) => seen.name(s.seat),
        Actor::Person(_) => "person".to_owned(),
        Actor::Nyx => "nyx".to_owned(),
    }
}

/// How a decision stands, in words for this reader: what is "yours" for the
/// person is "decided by the person" for an agent.
pub(super) fn word(seen: &Visible<'_>, d: &Decision) -> String {
    let word = seen.word(d);
    if seen.is_person() {
        return word.say(|s| seen.name(s));
    }
    let list = |all: &[SeatId]| all.iter().map(|s| seen.name(*s)).collect::<Vec<_>>().join(" and ");
    match word {
        Word::Yours { over, .. } if !over.is_empty() => {
            format!("decided by the person, over an objection ({})", list(&over))
        }
        Word::Yours { abstains, .. } if !abstains.is_empty() => {
            format!("decided by the person, without a view: {}", list(&abstains))
        }
        Word::Yours { .. } => "decided by the person".to_owned(),
        Word::ToConfirm { person: true } => "waits for the person to confirm".to_owned(),
        Word::HasToSign(all) => format!("waits for a signature: {}", list(&all)),
        Word::Abstains(all) => format!("open, without a view: {}", list(&all)),
        Word::Only(seat) => format!("claimed by one: {}", seen.name(seat)),
        other => other.say(|s| seen.name(s)),
    }
}

pub(super) fn turn(seen: &Visible<'_>, t: &Turn) -> Value {
    let by_own_word = t.by.is_own_word();
    object([
        ("id", json!(t.id)),
        ("about", json!(t.about)),
        ("from", json!(who(seen, &t.by))),
        ("to", json!(t.to.map(|s| seen.name(s)))),
        ("kind", json!(t.kind)),
        ("brings", json!(t.brings)),
        ("re", json!(t.re)),
        ("cites", cites(&t.cites)),
        ("text", json!(seen.text(&t.text))),
        ("idea", json!(t.idea)),
        ("assigned", json!(t.assigned)),
        ("by_its_own_word", json!(by_own_word)),
        ("guided", json!(t.guided && seen.is_person())),
        ("at", json!(t.time)),
    ])
}

pub(super) fn cites(all: &[crate::Ref]) -> Value {
    all.iter().map(|r| Value::from(r.to_string())).collect()
}

fn stance(seen: &Visible<'_>, s: &Stance) -> Value {
    let is_final = matches!(s.say, Say::Object { last: true });
    object([
        ("who", json!(seen.name(s.seat))),
        ("say", json!(s.say.word())),
        ("final", json!(is_final)),
        ("why", json!(seen.text(&s.why))),
        ("concern", json!(s.say.concern().map(|c| seen.text(&c.text)))),
        ("becomes", json!(s.say.concern().map(|c| c.becomes))),
        ("confidence", json!(s.confidence)),
        ("because", cites(&s.because)),
        ("reason", json!(s.reason)),
        ("guided", json!(s.guided && seen.is_person())),
        ("at", json!(s.at)),
    ])
}

/// A decision, with the wording that is meant; without one that in force.
pub(super) fn decision(
    seen: &Visible<'_>,
    d: &Decision,
    rev: Option<&Rev>,
) -> Result<Value, Refusal> {
    let shown = match rev {
        None => d.now(),
        Some(rev) => {
            let fits = |r: &&crate::decision::Revision| {
                rev.n.is_none_or(|n| n == r.n) && rev.hash.as_ref().is_none_or(|h| r.hash.begins(h))
            };
            let found = d.revisions.iter().rev().find(fits);
            if found.is_none() {
                return Err(Refusal::new(Code::Unknown, "There was never such a wording of it.")
                    .now(json!({ "revision": d.name() })));
            }
            found
        }
    };
    let old = shown.map(|r| r.n) != d.now().map(|r| r.n);
    let name = shown.map(|r| format!("{}@{}#{}", d.id, r.n, r.hash.short(6)));
    let stances: Vec<Value> = if old {
        let hash = shown.map(|r| &r.hash);
        d.stances.iter().filter(|s| Some(&s.revision) == hash).map(|s| stance(seen, s)).collect()
    } else {
        seen.seats().iter().filter_map(|s| d.stance(s.id)).map(|s| stance(seen, s)).collect()
    };
    let wording = shown.map(|r| &r.wording);
    let ruling = d.ruling.as_ref().filter(|r| shown.is_none_or(|n| n.hash == r.revision));
    let topic = seen.topic(&d.id);
    Ok(object([
        ("id", json!(d.id)),
        ("revision", json!(name.unwrap_or_else(|| d.id.to_string()))),
        ("in_force", if old { json!(d.name()) } else { Value::Null }),
        ("title", json!(seen.text(&d.title))),
        ("text", json!(wording.map(|w| seen.text(&w.text)))),
        ("met", json!(wording.and_then(|w| w.met.clone()))),
        ("contract", json!(wording.and_then(|w| w.contract.as_ref()))),
        ("stands", json!(word(seen, d))),
        ("sign", json!(seen.word(d).sign())),
        ("rests_on", json!(d.rests_on)),
        ("stances", stances.into()),
        ("ruled", json!(ruling.map(|r| json!({ "yes": r.yes, "why": r.why })))),
        ("confirm", json!(d.confirm.as_ref().map(|c| &c.why))),
        ("shaken", json!(d.shaken)),
        ("reopened", json!(d.reopened.last().map(|r| seen.text(&r.why)))),
        ("claims", json!(d.claims.values().flatten().collect::<Vec<_>>())),
        ("idea", json!(shown.and_then(|r| r.idea.as_ref()))),
        ("wants_evidence", json!(d.wants_evidence)),
        ("suggested", json!(d.suggested)),
        ("later", json!(d.later)),
        ("replaced_by", json!(d.replaced_by)),
        ("split_into", json!(d.split_into)),
        (
            "rivals",
            json!(
                d.rivals
                    .iter()
                    .map(|r| json!({
                        "branch": r.branch, "text": r.wording.text,
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
        ("origin", json!(d.origin)),
        ("misses", json!(d.misses)),
        ("has_the_turn", json!(topic.next.map(|s| seen.name(s)))),
        ("talk_ended", json!(topic.ended)),
        ("frozen", json!(topic.frozen)),
    ]))
}

pub(super) fn claim(seen: &Visible<'_>, seat: SeatId, c: &Claim) -> Value {
    object([
        ("id", json!(c.id)),
        ("from", json!(seen.name(seat))),
        ("kind", json!(c.kind)),
        ("about", json!(c.about)),
        ("text", json!(seen.text(&c.text))),
        ("why", json!(seen.text(&c.why))),
        ("evidence", cites(&c.evidence)),
        ("would_change_if", json!(c.would_change_if.as_ref().map(|t| seen.text(t)))),
        ("effort", json!(c.effort)),
    ])
}

/// The first lines only. The whole is in a file, which the caller adds.
pub(super) fn evidence(seen: &Visible<'_>, e: &Evidence) -> Value {
    let head: Vec<&str> = e.head.lines().take(HEAD).collect();
    let cut = e.head.lines().count() > HEAD
        || e.body.as_ref().is_some_and(|b| b.bytes > e.head.len() as u64);
    object([
        ("id", json!(e.id)),
        ("title", json!(seen.text(&e.title))),
        ("shows", json!(seen.text(&e.shows))),
        ("from", json!(e.by.map_or_else(|| "person".to_owned(), |s| seen.name(s)))),
        ("about", json!(e.about)),
        ("source", json!(e.from)),
        ("seen", json!(e.seen)),
        ("command", json!(e.command)),
        ("head", json!(seen.text(&head.join("\n")))),
        ("cut", json!(cut)),
        ("bytes", json!(e.body.as_ref().map(|b| b.bytes))),
        (
            "body",
            if seen.is_person() { json!(e.body.as_ref().map(|b| &b.hash)) } else { Value::Null },
        ),
        ("repeats", json!(e.repeats)),
        ("partial", json!(e.partial)),
        ("private", json!(e.private)),
        ("by_its_own_word", json!(e.own_word)),
        ("checks", json!(e.checks)),
    ])
}

pub(super) fn experiment(seen: &Visible<'_>, x: &Experiment) -> Value {
    let signed: Vec<Value> = x
        .signed
        .iter()
        .map(|(seat, w)| {
            json!({ "who": seen.name(*seat), "if_supported": w.if_supported, "if_refuted": w.if_refuted })
        })
        .collect();
    let results: Vec<Value> = x
        .results
        .iter()
        .map(|(seat, r)| {
            object([
                ("who", json!(seen.name(*seat))),
                ("outcome", json!(r.outcome)),
                ("evidence", json!(r.evidence)),
                ("partial", json!(r.partial)),
            ])
        })
        .collect();
    object([
        ("id", json!(x.id)),
        ("about", json!(x.about)),
        ("hypothesis", json!(x.hypothesis)),
        ("setup", json!(x.setup)),
        ("command", json!(x.command)),
        ("collect", json!(x.collect)),
        ("supports_if", json!(x.supports_if)),
        ("refutes_if", json!(x.refutes_if)),
        ("limits", json!(x.limits)),
        ("signed", signed.into()),
        ("running", json!(x.running.map(|s| seen.name(s)))),
        ("results", results.into()),
        ("outcome", json!(x.outcome())),
    ])
}

pub(super) fn task(seen: &Visible<'_>, t: &Task) -> Value {
    let look = seen.look();
    let over = t.is_over() || t.state == TaskState::Dropped;
    let approved = look.is_approved(&t.id);
    let old = look.is_done_for_an_old_plan(t);
    let open = if over { Vec::new() } else { seen.open_below(t) };
    object([
        ("id", json!(t.id)),
        ("title", json!(seen.text(&t.title))),
        ("owner", json!(t.owner.map(|s| seen.name(s)))),
        ("state", json!(t.state)),
        ("held", json!(look.is_held(t))),
        ("waits_for", json!(open)),
        ("approved", json!(approved)),
        ("look_again", json!(old)),
        ("now", json!(t.now)),
        ("carries_out", json!(t.carries_out)),
        ("contracts", json!(t.contracts)),
        ("needs", json!(t.needs)),
        ("area", json!(t.area)),
        ("done_when", json!(t.done_when)),
        ("files", json!(t.files)),
        ("commits", json!(t.commits.iter().map(|m| &m.commit).collect::<Vec<_>>())),
        ("outside_the_task", json!(t.strayed)),
    ])
}

/// Which fields the answer to a question has.
pub(super) fn fields(asks: Asked) -> &'static str {
    match asks {
        Asked::Proposal => "propose: summary, claims, validate, questions",
        Asked::Map => "map: map [{mine, theirs, is: same|part|conflicts, title}]",
        Asked::Opinion => "answer: choice, why, say, confidence, because",
        Asked::Reconsider => "answer: same (true|false), why",
        Asked::Split => {
            "answer: tasks [{key, title, owner (a letter), carries_out, contracts, needs, area, \
             done_when, why}]"
        }
        Asked::Review => "answer: text",
        Asked::Position => "answer: text, evidence, would_change_if, if_wrong",
        Asked::Fair => "answer: fair (true|false), why",
        Asked::Objection => "answer: text",
        Asked::Whose => "answer: task, why",
        Asked::Challenge => "answer: text, or none if you found nothing",
        Asked::Sides => "say: a turn about the point",
        Asked::Judgement => "",
    }
}

pub(super) fn answer(seen: &Visible<'_>, seat: SeatId, a: &Answer) -> Value {
    let mut value = match a {
        Answer::Proposal(p) => object([
            ("summary", json!(seen.text(&p.summary))),
            ("claims", p.claims.iter().map(|c| claim(seen, seat, c)).collect()),
            ("validate", json!(p.validate)),
            ("questions", json!(p.questions)),
        ]),
        Answer::Opinion { choice, why, confidence, say, reason, because } => object([
            ("choice", json!(seen.text(choice))),
            ("why", json!(seen.text(why))),
            ("say", json!(say.as_ref().map(Say::word))),
            ("concern", json!(say.as_ref().and_then(Say::concern).map(|c| seen.text(&c.text)))),
            ("confidence", json!(confidence)),
            ("reason", json!(reason)),
            ("because", cites(because)),
        ]),
        // The name of the kind is that of the question, which is beside it.
        other => match serde_json::to_value(other) {
            Ok(Value::Object(map)) => {
                let inner = map.into_iter().next().map(|(_, v)| v).unwrap_or_default();
                match inner {
                    Value::Array(all) => json!({ "answer": all }),
                    mut inner => {
                        scrub(seen, &mut inner);
                        inner
                    }
                }
            }
            _ => Value::Null,
        },
    };
    if let Value::Object(map) = &mut value {
        map.insert("who".into(), seen.name(seat).into());
    }
    value
}

fn scrub(seen: &Visible<'_>, value: &mut Value) {
    match value {
        Value::String(text) => *text = seen.text(text),
        Value::Array(all) => all.iter_mut().for_each(|v| scrub(seen, v)),
        Value::Object(map) => map.values_mut().for_each(|v| scrub(seen, v)),
        _ => {}
    }
}

pub(super) fn envelope(seen: &Visible<'_>, e: &Envelope) -> Value {
    let own = seen.seat();
    let answers: Vec<Value> =
        seen.answers(e).iter().map(|(seat, a)| answer(seen, *seat, a)).collect();
    let each = own.and_then(|s| e.each.get(&s));
    let waits = own.is_some_and(|s| e.from.contains(&s)) && e.is_closed();
    let draft = if e.is_closed() { seen.draft(e) } else { None };
    // Whose answers are in is for the person; an agent hears it when it opens.
    let done = if seen.is_person() {
        e.sealed.keys().map(|s| seen.name(*s)).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    object([
        ("id", json!(e.id)),
        ("asks", json!(e.asks)),
        ("about", json!(e.about)),
        ("question", json!(e.question)),
        ("for_you", json!(each)),
        ("write", json!(waits.then(|| fields(e.asks)))),
        ("open", json!(e.is_open())),
        ("dropped", json!(e.dropped)),
        ("round", json!(e.round + 1)),
        ("sealed", json!(done)),
        ("your_draft", json!(draft)),
        (
            "say",
            json!(seen.lost_its_draft(e).then_some("Your answer was lost. Send it once more.")),
        ),
        ("is_for_the_old_objective", json!(seen.is_for_the_old_objective(e))),
        ("answers", answers.into()),
        (
            "missing",
            json!(
                e.opened
                    .as_ref()
                    .map(|o| { o.missing.iter().map(|s| seen.name(*s)).collect::<Vec<_>>() })
            ),
        ),
        ("held_back", json!(seen.is_held_back(e).then_some("The person kept some claims back."))),
        ("advice", json!(seen.had_advice(e).then_some("One of them had private advice."))),
    ])
}

pub(super) fn plan(seen: &Visible<'_>) -> Value {
    let standing = seen.standing();
    let rows = seen.decisions().iter().filter(|d| seen.is_in_plan(d));
    let rows: Vec<Value> = rows
        .map(|d| json!({
            "id": d.id, "revision": d.name(), "title": seen.text(&d.title), "stands": word(seen, d),
            "approved": standing.is_good(d.id.as_str()),
        }))
        .collect();
    object([
        ("plan", json!(standing.name())),
        ("hash", if seen.is_person() { json!(standing.id) } else { Value::Null }),
        ("approval", approval(seen)),
        ("changed", json!(standing.changed)),
        ("waits", json!(standing.waits)),
        ("points", rows.into()),
        (
            "tasks",
            seen.tasks()
                .iter()
                .map(|t| {
                    json!({
                        "id": t.id, "title": seen.text(&t.title), "state": t.state,
                        "owner": t.owner.map(|s| seen.name(s)),
                    })
                })
                .collect(),
        ),
        ("checks", json!(seen.checks())),
        ("land_on", json!(seen.ground().target)),
    ])
}

/// What of it is approved. Never that the person did it where a rule did.
pub(super) fn approval(seen: &Visible<'_>) -> Value {
    let standing = seen.standing();
    let Some(a) = &standing.approval else { return Value::Null };
    let by = if a.rule.is_some() { "by rule" } else { "by the person" };
    object([
        ("n", json!(a.n)),
        ("by", json!(by)),
        ("rule", json!(a.rule)),
        ("holds", json!(standing.is_valid())),
        ("parts", json!(a.parts.keys().collect::<Vec<_>>())),
        ("at", json!(a.time)),
    ])
}

/// Anything that is published, in full, by its name.
pub(super) fn named(seen: &Visible<'_>, text: &str) -> Result<Value, Refusal> {
    let (id, rev) = thing(text);
    let found = match id.as_str() {
        "objective" => {
            seen.objective().map(|o| json!({ "id": "objective", "n": o.n, "text": o.text }))
        }
        "plan" => Some(plan(seen)),
        "checks" => Some(json!({ "checks": seen.checks() })),
        _ => None,
    };
    let found = match found {
        Some(found) => Some(found),
        None => by_letter(seen, &id, rev.as_ref())?,
    };
    if let Some(found) = found {
        return Ok(found);
    }
    // A claim has its name only when it is open, so nothing is told by this.
    let claim = id.split_once('.').is_some_and(|(s, _)| SeatId::parse(s).is_some());
    if claim && seen.phase() == crate::Phase::Alone {
        return no(Code::Sealed, "Proposals are not open yet. You will hear when they are.");
    }
    no(Code::Unknown, "Nothing here has this name. Look at `brief` or `read plan`.")
}

fn by_letter(seen: &Visible<'_>, id: &str, rev: Option<&Rev>) -> Result<Option<Value>, Refusal> {
    if let Some(d) = seen.decision(id) {
        return decision(seen, d, rev).map(Some);
    }
    if let Some(t) = seen.turn(id) {
        return Ok(Some(turn(seen, t)));
    }
    Ok(match id.as_bytes().first() {
        _ if id.contains('.') && !id.starts_with('i') => {
            seen.claim(&ClaimId(id.to_owned())).map(|(seat, c)| claim(seen, seat, &c))
        }
        Some(b'e') => seen.piece(&EvidenceId(id.to_owned())).map(|e| evidence(seen, e)),
        Some(b'x') => seen.experiment(&ExperimentId(id.to_owned())).map(|x| experiment(seen, x)),
        Some(b't') => seen.task(id).map(|t| task(seen, t)),
        Some(b's') => seen.envelope(id).map(|e| envelope(seen, e)),
        Some(b'w') => seen.note(&id.into()).map(|n| note(seen, &n)),
        Some(b'i') => {
            let item = seen.inbox().and_then(|i| i.item(&id.into()));
            item.filter(|i| seen.may_get(i)).map(|i| page::item(seen, i, true))
        }
        _ => None,
    })
}

pub(super) fn note(seen: &Visible<'_>, n: &crate::NoteSeen<'_>) -> Value {
    let seat = seen.name(n.note.seat);
    let (from, to) =
        if n.note.asks { (seat, "person".to_owned()) } else { ("person".to_owned(), seat) };
    object([
        ("id", json!(n.note.id)),
        ("from", json!(from)),
        ("to", json!(to)),
        ("about", json!(n.note.about)),
        ("text", json!(n.text)),
        ("shared", json!(n.note.shared.is_some())),
    ])
}
