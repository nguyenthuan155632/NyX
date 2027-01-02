//! Facts that are worked out from what was said and signed: where a mind
//! changed, how a point that is stuck stands, and what someone should look at.
//! They count what was written. Nothing in here judges the sense of it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::decision::{Decision, Joined};
use crate::envelope::{Answer, Asked, Envelope};
use crate::ids::{DecisionId, EvidenceId, SeatId, Seq, TaskId};
use crate::joinable::open_below;
use crate::plan::{Look, above};
use crate::refs::Ref;
use crate::stance::{Because, Becomes, Confidence, Say, Stance};
use crate::state::State;
use crate::task::{Task, TaskState};
use crate::word::Word;

/// A moment in which a seat changed its mind about a point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TurningPoint {
    pub at: Seq,
    pub seat: SeatId,
    /// None: until then it stood for its own claim.
    pub from: Option<Say>,
    pub to: Say,
    pub reason: Because,
    pub because: Vec<Ref>,
}

/// Where minds changed on a point, in their order. The first word of a seat is
/// one only if it had claimed something else before.
pub fn turning_points(state: &State, id: &DecisionId) -> Vec<TurningPoint> {
    let Some(d) = state.decision(id) else {
        return Vec::new();
    };
    let mut last: BTreeMap<SeatId, &Stance> = BTreeMap::new();
    let mut out = Vec::new();
    for s in &d.stances {
        let before = last.insert(s.seat, s);
        let own = d.claims.contains_key(&s.seat) && !matches!(d.joined, Some(Joined::Same) | None);
        let moved = match before {
            Some(before) => before.say.word() != s.say.word(),
            None => own && s.say.is_yes() && !is_own_wording(state, d, s),
        };
        if moved {
            out.push(TurningPoint {
                at: s.at,
                seat: s.seat,
                from: before.map(|b| b.say.clone()),
                to: s.say.clone(),
                reason: s.reason.unwrap_or(if s.because.is_empty() {
                    Because::NoReason
                } else {
                    Because::Evidence
                }),
                because: s.because.clone(),
            });
        }
    }
    out
}

fn is_own_wording(state: &State, d: &Decision, s: &Stance) -> bool {
    let words = d.revisions.iter().find(|r| r.hash == s.revision).map(|r| &r.wording.text);
    let own = d.claims.get(&s.seat).into_iter().flatten();
    own.filter_map(|c| state.claim(c.as_str())).any(|(_, c)| Some(&c.text) == words)
}

/// What counting finds in how the seats stood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    BecauseOfEvidence(SeatId),
    NoReasonGiven(SeatId),
    KeepsChanging(SeatId),
    StillObjects(SeatId),
    NeitherIsSure,
}

pub fn patterns(state: &State, id: &DecisionId) -> Vec<Pattern> {
    let Some(d) = state.decision(id) else {
        return Vec::new();
    };
    let points = turning_points(state, id);
    let mut out = Vec::new();
    for seat in state.asked_of(d) {
        let mine: Vec<&TurningPoint> = points.iter().filter(|p| p.seat == seat).collect();
        let stands: Vec<&Stance> = d.stances.iter().filter(|s| s.seat == seat).collect();
        if let Some(last) = mine.last().filter(|p| p.to.is_yes()) {
            let argued = mine.iter().rev().take(2).filter(|p| p.reason == Because::Argument);
            let sure = |n: usize| stands.iter().rev().nth(n).and_then(|s| s.confidence);
            let twice = argued.count() == 2 && sure(0) <= sure(1);
            if last.reason == Because::NoReason || twice {
                out.push(Pattern::NoReasonGiven(seat));
            } else if last.because.iter().any(|r| matches!(r, Ref::Evidence(_))) {
                out.push(Pattern::BecauseOfEvidence(seat));
            }
        }
        if mine.len() >= 3 {
            out.push(Pattern::KeepsChanging(seat));
        }
        let objects: Vec<Seq> =
            stands.iter().rev().take_while(|s| s.say.is_no()).map(|s| s.at).collect();
        let (last, first) = (objects.first(), objects.last());
        let evidence = state.evidence.iter().filter(|e| !e.private && e.about.contains(id));
        let between = |at: Seq| first.is_some_and(|f| *f < at) && last.is_some_and(|l| at < *l);
        if evidence.into_iter().any(|e| between(e.at)) {
            out.push(Pattern::StillObjects(seat));
        }
    }
    let now: Vec<_> = state.asked_of(d).into_iter().filter_map(|s| d.stance(s)).collect();
    let unsure = |s: &&Stance| s.confidence.is_some_and(|c| c <= Confidence::Low);
    if now.len() > 1 && now.iter().all(unsure) {
        out.push(Pattern::NeitherIsSure);
    }
    out
}

/// How a stance is backed: what NyX can check, apart from what an agent says
/// of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backed {
    No,
    /// It names evidence that NyX saw.
    Yes,
    /// The other one repeated that, and it came out the same.
    Twice,
}

pub fn backed(state: &State, s: &Stance) -> Backed {
    let seen = |e: &EvidenceId| state.evidence(e).is_some_and(|e| e.seen == crate::Seen::ByNyx);
    let named: Vec<&EvidenceId> = s
        .because
        .iter()
        .filter_map(|r| match r {
            Ref::Evidence(e) if seen(e) => Some(e),
            _ => None,
        })
        .collect();
    let twice = state.experiments.iter().any(|x| {
        let whole = x.results.values().filter(|r| !r.partial);
        whole.count() > 1
            && x.outcome().is_some()
            && x.results.values().any(|r| r.evidence.as_ref().is_some_and(|e| named.contains(&e)))
    });
    match (named.is_empty(), twice) {
        (true, _) => Backed::No,
        (false, true) => Backed::Twice,
        (false, false) => Backed::Yes,
    }
}

/// What stands still until a point is decided.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub agents: BTreeSet<SeatId>,
    pub tasks: Vec<TaskId>,
    pub experiments: usize,
    /// Points that rest on it.
    pub points: Vec<DecisionId>,
}

impl Waiting {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn count(&self) -> usize {
        self.agents.len() + self.tasks.len() + self.experiments + self.points.len()
    }
}

pub fn waits_on(state: &State, id: &DecisionId) -> Waiting {
    let look = Look::of(state);
    let tasks = state.tasks.iter().filter(|t| !t.is_over() && t.state != TaskState::Dropped);
    let tasks: Vec<&Task> = tasks.filter(|t| open_below(state, &look, t).contains(id)).collect();
    let below = crate::plan::below(state, id);
    let points = below.into_iter().filter(|d| look.is_open(d)).collect();
    let about = state.experiments.iter().filter(|x| x.about == *id && !x.is_over());
    Waiting {
        agents: tasks.iter().filter_map(|t| t.owner).collect(),
        tasks: tasks.iter().map(|t| t.id.clone()).collect(),
        experiments: about.count(),
        points,
    }
}

/// One side of a point that is stuck, in the words of its author.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Position {
    pub seat: SeatId,
    pub text: String,
    pub evidence: Option<Ref>,
    pub would_change_if: String,
    pub if_wrong: String,
    /// None: it did not confirm that this is given fairly.
    pub fair: Option<bool>,
}

/// The ways on, in the order of their keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    TakeThis(SeatId),
    BetterEvidence,
    AnotherIdea,
    KeepBoth,
    Later,
    OwnWords,
}

/// The card of a point that talk does not settle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Deadlock {
    pub decision: DecisionId,
    pub question: String,
    /// What they agree on, of the same claims or of the points beside it.
    pub agreed: Vec<(DecisionId, String)>,
    pub positions: Vec<Position>,
    pub ways: Vec<Way>,
    pub waits: Waiting,
}

/// None while the talk goes on, or while they still say their position.
pub fn deadlock(state: &State, id: &DecisionId) -> Option<Deadlock> {
    let d = state.decision(id)?;
    state.topic(id).ended?;
    if state.word(d).is_settled() || d.later {
        return None;
    }
    let about = |asks: Asked| {
        state.envelopes.iter().rev().find(move |e| e.asks == asks && e.about.as_ref() == Some(id))
    };
    let positions: Option<&Envelope> = about(Asked::Position).filter(|e| !e.dropped);
    if positions.is_some_and(|p| p.is_closed()) {
        return None;
    }
    let fair = about(Asked::Fair).filter(|f| positions.is_some_and(|p| f.at > p.at));
    if fair.is_some_and(|f| f.is_closed()) {
        return None;
    }
    let said = positions.map(|p| &p.answers).into_iter().flatten();
    let positions = said
        .filter_map(|(seat, a)| {
            let Answer::Position { text, evidence, would_change_if, if_wrong } = a else {
                return None;
            };
            let fair = fair.and_then(|f| match f.answers.get(seat) {
                Some(Answer::Fair { fair, .. }) => Some(*fair),
                _ => None,
            });
            Some(Position {
                seat: *seat,
                text: text.clone(),
                evidence: evidence.clone(),
                would_change_if: would_change_if.clone(),
                if_wrong: if_wrong.clone(),
                fair,
            })
        })
        .collect::<Vec<_>>();
    let near = above(state, [id]);
    let agreed = state
        .decisions
        .iter()
        .filter(|o| o.id != *id && matches!(state.word(o), Word::Agreed { .. }))
        .filter(|o| near.contains(&o.id) || o.rests_on.iter().any(|r| d.rests_on.contains(r)))
        .map(|o| (o.id.clone(), o.text().to_owned()))
        .collect();
    let mut ways: Vec<Way> = positions.iter().map(|p| Way::TakeThis(p.seat)).collect();
    ways.push(Way::BetterEvidence);
    if about(Asked::Objection).is_none() {
        ways.push(Way::AnotherIdea);
    }
    ways.extend([Way::KeepBoth, Way::Later, Way::OwnWords]);
    Some(Deadlock {
        decision: id.clone(),
        question: d.title.clone(),
        agreed,
        positions,
        ways,
        waits: waits_on(state, id),
    })
}

/// Points that had been disputed and are agreed now, and that nobody thought
/// over since.
pub fn to_reconsider(state: &State) -> Vec<DecisionId> {
    let fought = |d: &&Decision| {
        d.stances.iter().any(|s| s.say.is_no())
            || matches!(d.joined, Some(Joined::Disputed { .. }))
            || !d.reopened.is_empty()
    };
    let asked = |d: &Decision| {
        let now = d.now().map_or(0, |r| r.at);
        state
            .envelopes
            .iter()
            .any(|e| e.asks == Asked::Reconsider && e.about.as_ref() == Some(&d.id) && e.at > now)
    };
    let rows = state.decisions.iter().filter(|d| state.is_in_plan(d));
    rows.filter(fought)
        .filter(|d| matches!(state.word(d), Word::Agreed { .. }) && d.ruling.is_none() && !asked(d))
        .map(|d| d.id.clone())
        .collect()
}

/// If someone tried to break the plan since it last changed.
pub fn was_challenged(state: &State) -> bool {
    let rows = state.decisions.iter().filter(|d| state.is_in_plan(d));
    let changed = rows.map(|d| d.now().map_or(d.at, |r| r.at)).max().unwrap_or(0);
    state.challenged.is_some_and(|at| at > changed)
}

/// If it went so easily that someone should try to break it. Only offered.
pub fn offers_challenge(state: &State) -> bool {
    let rows: Vec<&Decision> = state.decisions.iter().filter(|d| state.is_in_plan(d)).collect();
    let mapped: Vec<&&Decision> = rows.iter().filter(|d| d.joined.is_some()).collect();
    let same = mapped.iter().filter(|d| d.joined == Some(Joined::Same)).count();
    rows.len() >= 5
        && !state.decisions.iter().any(|d| d.stances.iter().any(|s| s.say.is_no()))
        && state.evidence.iter().all(|e| e.private)
        && same * 10 >= mapped.len() * 9
        && !was_challenged(state)
}

/// What a review has to answer with yes or no, beside what it finds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub decision: DecisionId,
    pub seat: SeatId,
    /// A concern that was kept. Else an objection that was overruled.
    pub concern: bool,
    pub text: String,
}

pub fn review_questions(state: &State, task: &TaskId) -> Vec<Question> {
    let Some(t) = state.task(task) else {
        return Vec::new();
    };
    let under = above(state, t.grounds());
    let rows = state.decisions.iter().filter(|d| under.contains(&d.id));
    let stands =
        rows.flat_map(|d| state.seats.iter().filter_map(move |s| Some((d, s.id, d.stance(s.id)?))));
    stands
        .filter_map(|(d, seat, s)| {
            let (concern, text) = match &s.say {
                Say::AgreeBut { concern } => (true, concern.text.clone()),
                Say::Object { .. } => (false, s.why.clone()),
                _ => return None,
            };
            Some(Question { decision: d.id.clone(), seat, concern, text })
        })
        .collect()
}

/// A concern that someone kept, and what became of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub decision: DecisionId,
    pub seat: SeatId,
    pub text: String,
    pub becomes: Becomes,
    /// A task that carries out the decision and is done: for a test.
    pub done: bool,
}

pub fn concerns(state: &State) -> Vec<Kept> {
    let rows = state.decisions.iter().filter(|d| state.is_in_plan(d));
    let stands = rows.flat_map(|d| {
        state.seats.iter().filter_map(move |s| Some((d, s.id, d.stance(s.id)?.say.concern()?)))
    });
    stands
        .map(|(d, seat, c)| Kept {
            decision: d.id.clone(),
            seat,
            text: c.text.clone(),
            becomes: c.becomes,
            done: state.tasks.iter().any(|t| t.is_over() && t.grounds().any(|g| *g == d.id)),
        })
        .collect()
}
