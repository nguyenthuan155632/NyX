//! The rows of the plan, and the proposals before there is one.

use nyx_council::{Actor, Answer, Asked, Decision, DecisionId, Knowledge, Need, PartId, Phase, SeatId, Standing, Word, backed};

use super::Source;
use crate::ui::council::{Approved, ProposalView, RowView, Shape, colors::SEATS};

/// With more rows than this, those that are agreed and follow each other are
/// one.
const FOLD: usize = 12;
/// So many of them at least.
const TOGETHER: usize = 3;

/// The points that are in the plan, those a point rests on before it; then
/// what was put off or not taken.
pub fn rows(src: &Source) -> Vec<RowView> {
    let state = src.state;
    let standing = Standing::of(src.head, state);
    let needs = pressing(src);
    let shown = state.decisions.iter().filter(|d| d.replaced_by.is_none() && d.split_into.is_empty());
    let (main, rest): (Vec<&Decision>, Vec<&Decision>) = shown.partition(|d| state.is_in_plan(d) && !d.later);
    let mut all: Vec<RowView> = in_order(main).into_iter().chain(rest).map(|d| row(src, d, &standing, &needs)).collect();
    for r in &mut all {
        r.selected = src.st.selected.as_ref() == Some(&r.id);
    }
    if src.st.rows || all.len() <= FOLD { all } else { folded(all) }
}

/// The points that nothing goes on without.
fn pressing(src: &Source) -> Vec<DecisionId> {
    src.needs.iter().filter(|n| n.is_urgent() || matches!(n, Need::Reopen(_))).filter_map(Need::decision).cloned().collect()
}

/// As they came, but each after what it rests on.
fn in_order(mut left: Vec<&Decision>) -> Vec<&Decision> {
    let mut out: Vec<&Decision> = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let waits = |d: &Decision| d.rests_on.iter().any(|r| left.iter().any(|o| o.id == *r && o.id != d.id));
        // Two that rest on each other come as they came.
        let n = left.iter().position(|d| !waits(d)).unwrap_or(0);
        out.push(left.remove(n));
    }
    out
}

fn row(src: &Source, d: &Decision, standing: &Standing, needs: &[DecisionId]) -> RowView {
    let (state, word) = (src.state, src.state.word(d));
    let asked = state.envelopes.iter().any(|e| e.is_closed() && e.about.as_ref() == Some(&d.id));
    let settled = word.is_settled();
    let part = PartId(d.id.to_string());
    let approved = match &standing.approval {
        None => Approved::None,
        Some(a) if a.parts.contains_key(&part) => {
            if standing.changed.contains(&part) {
                Approved::Changed
            } else if standing.waits.contains(&part) {
                Approved::Waits
            } else {
                Approved::Yes
            }
        }
        // It is new since then.
        Some(_) => Approved::Changed,
    };
    let differ = !settled && !matches!(word, Word::Later | Word::Rejected);
    RowView {
        id: d.id.clone(),
        title: src.text(&d.title),
        shape: if asked { Shape::Sealed(false) } else { shape(src, d, &word) },
        sides: sides(src, d),
        words: format!("{} {}", word.sign(), word.say(|s| src.name(s))),
        needs_you: needs.contains(&d.id),
        approved: if state.is_in_plan(d) { approved } else { Approved::None },
        selected: false,
        folded: 0,
        text: (!differ && !d.text().is_empty()).then(|| src.text(d.text())),
        own: if differ { state.seats.iter().map(|s| own(src, d, s.id)).collect() } else { Vec::new() },
    }
}

/// How the threads run, which is the word of a row without letters.
pub fn shape(src: &Source, d: &Decision, word: &Word) -> Shape {
    let lane = |s: SeatId| src.lane(s).min(SEATS - 1) as u8;
    match word {
        Word::Replaced | Word::Rejected => Shape::Replaced,
        Word::Shaken => Shape::Shaken,
        Word::Later => Shape::Later,
        Word::ToConfirm { .. } | Word::InPart | Word::Abstains(_) | Word::HasToSign(_) => Shape::Part,
        Word::Yours { over, .. } if over.is_empty() => Shape::Yours,
        Word::Yours { over, .. } => Shape::Over(over.iter().fold(0, |bits, s| bits | 1 << lane(*s))),
        Word::Agreed { concerns: 0 } => Shape::Agree,
        Word::Agreed { .. } => {
            let keeps = src.state.seats.iter().find(|s| d.stance(s.id).is_some_and(|s| s.say.concern().is_some()));
            Shape::Concern(keeps.map_or(0, |s| lane(s.id)))
        }
        Word::Disputed | Word::Reopened => Shape::Dispute,
        Word::Only(s) => Shape::Only(lane(*s)),
        Word::Open => Shape::Open,
    }
}

/// Of three or more: who stands for it, who does not, who says nothing.
fn sides(src: &Source, d: &Decision) -> [i8; SEATS] {
    std::array::from_fn(|n| match src.state.seats.get(n).and_then(|s| d.stance(s.id)) {
        Some(s) if s.say.is_yes() => -1,
        Some(s) if s.say.is_no() => 1,
        _ => 0,
    })
}

/// What a seat says itself on a point: its stance, else its claim.
fn own(src: &Source, d: &Decision, seat: SeatId) -> Option<(String, String)> {
    let state = src.state;
    if let Some(s) = d.stance(seat).filter(|s| !s.why.is_empty() || s.say.is_yes()) {
        let text = if s.why.is_empty() { d.text() } else { &s.why };
        let about = [super::topic::confidence(s), super::topic::backing(backed(state, s))].into_iter().flatten().collect::<Vec<_>>().join(", ");
        return Some((src.text(text), about));
    }
    let claims = d.claims.get(&seat)?;
    let texts: Vec<String> = claims.iter().filter_map(|c| state.claim(c.as_str())).map(|(_, c)| src.text(&c.text)).collect();
    (!texts.is_empty()).then(|| (texts.join("\n"), String::new()))
}

/// Agreed rows that follow each other become one.
fn folded(all: Vec<RowView>) -> Vec<RowView> {
    let plain = |r: &RowView| r.shape == Shape::Agree && !r.needs_you && !r.selected && matches!(r.approved, Approved::None | Approved::Yes);
    let mut out: Vec<RowView> = Vec::new();
    let mut run: Vec<RowView> = Vec::new();
    let end = |run: &mut Vec<RowView>, out: &mut Vec<RowView>| {
        if run.len() < TOGETHER {
            return out.append(run);
        }
        let first = run[0].clone();
        let words = if first.approved == Approved::Yes { "= agreed and approved" } else { "= agreed" };
        out.push(RowView { title: format!("{} points", run.len()), words: words.into(), folded: run.len(), text: None, approved: Approved::None, ..first });
        run.clear();
    };
    for r in all {
        if plain(&r) && run.first().is_none_or(|f| f.approved == r.approved) {
            run.push(r);
            continue;
        }
        end(&mut run, &mut out);
        if plain(&r) { run.push(r) } else { out.push(r) }
    }
    end(&mut run, &mut out);
    out
}

/// What was opened and is not compared yet.
pub fn proposals(src: &Source) -> Vec<ProposalView> {
    let state = src.state;
    if !matches!(state.phase, Phase::Revealed | Phase::Talking) || !state.decisions.is_empty() {
        return Vec::new();
    }
    let Some(e) = state.envelopes.iter().rev().find(|e| e.asks == Asked::Proposal && e.is_open() && !e.dropped) else {
        return Vec::new();
    };
    let each = e.answers.iter().filter_map(|(seat, answer)| {
        let Answer::Proposal(p) = answer else { return None };
        let knew = e.sealed.get(seat).map(|s| {
            let mut all = vec![match s.knew.session {
                Knowledge::NewSession => "a new session".to_owned(),
                Knowledge::TalkedFor { minutes } => format!("had talked for {minutes} min"),
            }];
            all.extend(s.knew.advice.then(|| "after private advice".to_owned()));
            all.extend(s.knew.late.then(|| "after the other was opened".to_owned()));
            all.join(", ")
        });
        let claims = p.claims.iter().map(|c| (c.about.as_deref().map_or_else(String::new, |a| src.text(a)), src.text(&c.text)));
        Some(ProposalView { lane: src.lane(*seat), summary: src.text(&p.summary), claims: claims.collect(), knew: knew.unwrap_or_default() })
    });
    each.collect()
}

/// Who did something, as it is called in a sentence.
pub fn actor(src: &Source, by: &Actor) -> String {
    match by {
        Actor::Seat(s) => src.name(s.seat),
        Actor::Person(_) => "You".into(),
        Actor::Nyx => "NyX".into(),
    }
}
