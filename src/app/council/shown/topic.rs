//! One point in full: who stands for what and how sure, how it came to that,
//! and the ways on.

use nyx_council::{Backed, Because, Confidence, Decision, DecisionId, Experiment, Joined, Ref, Say, Stance, Way, Word, backed, deadlock, turning_points};

use super::{Source, button, talk};
use crate::ui::council::{Button, CouncilAct, DeadlockView, ExperimentView, FieldId, FieldView, Follow, StanceView, Step, TopicView};

pub fn topic(src: &Source, id: &DecisionId) -> Option<TopicView> {
    let (state, d) = (src.state, src.state.decision(id)?);
    let word = state.word(d);
    let revision = d.now().map(|r| format!(" · revision {}", r.n)).unwrap_or_default();
    let (turns, older) = talk::turns(src, Some(id));
    let text = Some(d.text()).filter(|t| !t.is_empty()).map(|t| src.text(t));
    let own = (src.st.writes == Some(FieldId::Own) && !src.past).then(|| {
        let edit = src.st.draft(FieldId::Own).map(|e| e.view()).unwrap_or_default();
        let send = button("Decide", CouncilAct::DecideOwn(id.clone())).keys("↩").go().off(edit.text.trim().is_empty());
        FieldView::new(FieldId::Own, edit, true, "In your words", send)
    });
    let stuck = (!src.past).then(|| deadlock(state, id)).flatten();
    Some(TopicView {
        id: id.clone(),
        title: src.text(&d.title),
        words: format!("{} {}{revision}", word.sign(), word.say(|s| src.name(s))),
        warns: warns(src, d, &word),
        below: below(src, d),
        wording: text,
        stances: stances(src, d),
        history: history(src, d),
        experiment: state.experiments.iter().rev().find(|x| x.about == *id && !x.is_over()).map(|x| experiment(src, x)),
        links: links(src, d),
        turns,
        older,
        own,
        deadlock: stuck.map(|s| {
            let ways = s.ways.iter().enumerate().map(|(n, w)| Button { keys: NUMBERS.get(n).copied().unwrap_or(""), ..button(way(src, *w), CouncilAct::Way(id.clone(), *w)) });
            DeadlockView {
                agreed: s.agreed.iter().map(|(_, text)| src.text(text)).collect(),
                positions: s.positions.iter().map(|p| (src.lane(p.seat), position(src, p), src.text(&p.would_change_if))).collect(),
                ways: ways.collect(),
                waits: waits(src, &s.waits),
            }
        }),
        buttons: if src.past || src.head.closed { Vec::new() } else { buttons(src, d, &word) },
    })
}

const NUMBERS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

fn way(src: &Source, way: Way) -> String {
    match way {
        Way::TakeThis(seat) => format!("Take that of {}", src.name(seat)),
        Way::BetterEvidence => "Ask for better evidence".into(),
        Way::AnotherIdea => "Look for a third idea".into(),
        Way::KeepBoth => "Keep both, in branches".into(),
        Way::Later => "Later".into(),
        Way::OwnWords => "In my own words".into(),
    }
}

fn position(src: &Source, p: &nyx_council::Position) -> String {
    let unfair = if p.fair == Some(false) { " It says that this does not give its view fairly." } else { "" };
    let wrong = if p.if_wrong.is_empty() { String::new() } else { format!(" If it is wrong: {}", src.text(&p.if_wrong)) };
    format!("{}{wrong}{unfair}", src.text(&p.text))
}

fn waits(src: &Source, w: &nyx_council::Waiting) -> String {
    let mut all: Vec<String> = Vec::new();
    all.extend((!w.agents.is_empty()).then(|| w.agents.iter().map(|s| src.name(*s)).collect::<Vec<_>>().join(" and ")));
    all.extend(count(w.tasks.len(), "task"));
    all.extend(count(w.points.len(), "point"));
    all.extend(count(w.experiments, "experiment"));
    if all.is_empty() { "Nothing waits for it.".into() } else { format!("Waiting for it: {}.", all.join(", ")) }
}

/// "1 task", "3 tasks"; nothing for none.
pub fn count(n: usize, what: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        n => Some(format!("{n} {what}s")),
    }
}

fn warns(src: &Source, d: &Decision, word: &Word) -> Vec<String> {
    let mut all = Vec::new();
    if let Some(why) = &d.shaken {
        all.push(format!("What it rests on has failed: {}", src.text(why)));
    }
    if let Some(c) = &d.confirm {
        all.push(format!("It has to be confirmed: {}", src.text(&c.why)));
    }
    if d.joined == Some(Joined::Disputed { mistaken: true }) && !word.is_settled() {
        all.push("One of them thought that they agree. The other does not.".into());
    }
    let open: Vec<String> = d.rests_on.iter().filter(|r| !src.state.is_settled(r)).map(|r| format!("“{}”", src.title(r))).collect();
    if !open.is_empty() {
        all.push(format!("It rests on {}, which {} open.", open.join(" and "), if open.len() == 1 { "is" } else { "are" }));
    }
    for r in &d.rivals {
        all.push(format!("The branch {} has another wording: {}", branch(src, &r.branch), src.text(&r.wording.text)));
    }
    if !d.misses.is_empty() {
        all.push(format!("In its branch it rested on something that is not here: {}", src.text(&d.misses.join(", "))));
    }
    if src.state.topic(&d.id).frozen {
        all.push("The talk about it is frozen.".into());
    }
    all
}

fn branch(src: &Source, id: &nyx_council::BranchId) -> String {
    src.head.branch(id).map_or_else(|| id.to_string(), |b| b.name.clone())
}

fn below(src: &Source, d: &Decision) -> Vec<String> {
    let all = nyx_council::below(src.state, &d.id);
    let titles: Vec<String> = all.iter().filter(|id| **id != d.id).map(|id| format!("“{}”", src.title(id))).collect();
    if titles.is_empty() { Vec::new() } else { vec![format!("On this rest {}.", titles.join(", "))] }
}

fn stances(src: &Source, d: &Decision) -> Vec<StanceView> {
    let state = src.state;
    let each = state.seats.iter().enumerate().map(|(lane, seat)| match d.stance(seat.id) {
        Some(s) => {
            let concern = s.say.concern().map(|c| src.text(&c.text));
            let why = Some(src.text(&s.why)).filter(|w| !w.is_empty());
            StanceView {
                lane,
                words: format!("{}{}", say(&s.say), if s.guided { ", after private advice" } else { "" }),
                quiet: s.say == Say::Abstain,
                why: match (concern, why) {
                    (Some(c), Some(w)) => Some(format!("{c}\n{w}")),
                    (c, w) => c.or(w),
                },
                confidence: confidence(s).unwrap_or_default().into(),
                backed: backing(backed(state, s)).unwrap_or(""),
            }
        }
        None => {
            let claims: Vec<String> = d.claims.get(&seat.id).into_iter().flatten().filter_map(|c| state.claim(c.as_str())).map(|(_, c)| src.text(&c.text)).collect();
            let words = match (claims.is_empty(), d.now().is_some()) {
                (false, _) => "says",
                (true, true) => "has not signed this wording",
                (true, false) => "has nothing on this",
            };
            StanceView { lane, words: words.into(), quiet: claims.is_empty(), why: (!claims.is_empty()).then(|| claims.join("\n")), ..StanceView::default() }
        }
    });
    each.collect()
}

fn say(say: &Say) -> &'static str {
    match say {
        Say::Agree => "agrees",
        Say::AgreeBut { .. } => "agrees, with a concern",
        Say::Object { last: false } => "objects",
        Say::Object { last: true } => "objects, and more talk will not help",
        Say::Abstain => "has no view, and is not held up by it",
    }
}

/// As the agent says it of itself.
pub fn confidence(s: &Stance) -> Option<&'static str> {
    Some(match s.confidence? {
        Confidence::Uncertain => "says it is not sure",
        Confidence::Low => "says it is a little sure",
        Confidence::Moderate => "says it is fairly sure",
        Confidence::High => "says it is very sure",
    })
}

/// What NyX can check of it.
pub fn backing(b: Backed) -> Option<&'static str> {
    match b {
        Backed::No => None,
        Backed::Yes => Some("backed"),
        Backed::Twice => Some("backed twice"),
    }
}

fn because(b: Because) -> &'static str {
    match b {
        Because::Evidence => "by evidence",
        Because::Failed => "as something failed",
        Because::Assumption => "as an assumption was wrong",
        Because::Counterexample => "by an example against it",
        Because::Objective => "as the objective changed",
        Because::Argument => "by an argument",
        Because::Person => "by your word",
        Because::NoReason => "no reason given",
    }
}

/// Where minds changed, and what the person did, in their order.
fn history(src: &Source, d: &Decision) -> Vec<Step> {
    let mut all: Vec<(u64, Step)> = Vec::new();
    for t in turning_points(src.state, &d.id) {
        let named: Vec<String> = t.because.iter().map(|r| reference(src, r)).collect();
        let why = match (t.reason, named.is_empty()) {
            (Because::NoReason, _) => (because(t.reason).to_owned(), false),
            (r, true) => (because(r).to_owned(), true),
            (r, false) => (format!("{}: {}", because(r), named.join(", ")), true),
        };
        all.push((t.at, Step { lane: Some(src.lane(t.seat)), words: say(&t.to).into(), why: Some(why) }));
    }
    for r in &d.revisions {
        let words = if r.n == 1 { "first wording" } else { "another wording" };
        all.push((r.at, Step { lane: None, words: format!("{words}, by {}", super::rows::actor(src, &r.by)), why: None }));
    }
    for r in &d.reopened {
        let why = Some((src.text(&r.why), true)).filter(|w| !w.0.is_empty());
        all.push((r.at, Step { lane: None, words: format!("reopened by {}", super::rows::actor(src, &r.by)), why }));
    }
    if let Some(r) = &d.ruling {
        let why = r.why.as_ref().map(|w| (w.clone(), true));
        all.push((r.at, Step { lane: None, words: if r.yes { "decided by you" } else { "rejected by you" }.into(), why }));
    }
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, step)| step).collect()
}

/// What a reference is called.
pub fn reference(src: &Source, r: &Ref) -> String {
    match r {
        Ref::Decision(id) => format!("“{}”", src.title(id)),
        Ref::Evidence(id) => src.state.evidence(id).map_or_else(|| id.to_string(), |e| src.text(&e.title)),
        Ref::Claim(id) => src.state.claim(id.as_str()).map_or_else(|| id.to_string(), |(_, c)| src.text(&c.text)),
        Ref::Turn(id) => match src.state.turn(id) {
            Some(t) => format!("what {} said", super::rows::actor(src, &t.by)),
            None => id.to_string(),
        },
        Ref::Terminal { .. } => "a place in the terminal".into(),
        Ref::Finding(id) => format!("finding {id}"),
        other => other.to_string(),
    }
}

/// Where a reference leads.
pub fn link(src: &Source, r: &Ref) -> Option<(String, CouncilAct)> {
    let act = match r {
        Ref::Decision(id) => CouncilAct::Follow(Follow::Point(src.state.decision(id)?.id.clone())),
        Ref::Evidence(id) => CouncilAct::Follow(Follow::Evidence(src.state.evidence(id)?.id.clone())),
        Ref::Turn(id) => CouncilAct::Follow(Follow::Turn(src.state.turn(id)?.id.clone())),
        // Its words are where they are named.
        Ref::Claim(_) => return None,
        other => CouncilAct::OpenRef(other.clone()),
    };
    Some((reference(src, r), act))
}

fn links(src: &Source, d: &Decision) -> Vec<(String, CouncilAct)> {
    let mut all: Vec<(String, CouncilAct)> = Vec::new();
    for e in src.state.evidence.iter().filter(|e| e.about.contains(&d.id)) {
        all.push((format!("Evidence: {}", src.text(&e.title)), CouncilAct::Follow(Follow::Evidence(e.id.clone()))));
    }
    if let Some(turn) = d.turn.as_ref().filter(|t| src.state.turn(t).is_some()) {
        all.push(("Where it was said first".into(), CouncilAct::Follow(Follow::Turn(turn.clone()))));
    }
    for id in d.rests_on.iter().filter(|id| src.state.decision(id).is_some()) {
        all.push((format!("Rests on: {}", src.title(id)), CouncilAct::Follow(Follow::Point(id.clone()))));
    }
    all
}

pub fn experiment(src: &Source, x: &Experiment) -> ExperimentView {
    let signed: Vec<String> = x.signed.keys().map(|s| src.name(*s)).collect();
    let state = match (&x.running, signed.is_empty()) {
        (Some(seat), _) => format!("It runs, by {}", src.name(*seat)),
        (None, true) => "Drafted. Nobody has said what its result would change.".into(),
        (None, false) => format!("Signed by {}", signed.join(" and ")),
    };
    let net = if x.limits.network { "with the network" } else { "without the network" };
    ExperimentView {
        state,
        claim: src.text(&x.hypothesis),
        holds_if: src.text(&x.supports_if),
        fails_if: src.text(&x.refutes_if),
        where_: format!("{}, {net}, at most {} min and {} threads", x.command.join(" "), x.limits.minutes, x.limits.threads),
    }
}

fn buttons(src: &Source, d: &Decision, word: &Word) -> Vec<Button> {
    let id = || d.id.clone();
    let own = button("In my own words", CouncilAct::AskOwn(id())).keys("c");
    if d.suggested {
        return vec![button("Take it up", CouncilAct::TakeUp(id())).go(), own];
    }
    if matches!(word, Word::ToConfirm { person: true }) {
        return vec![button("It still holds", CouncilAct::Confirm(id())).keys("⌘↩").go(), own, button("Reopen", CouncilAct::Reopen(id()))];
    }
    if matches!(word, Word::Agreed { .. } | Word::Yours { .. } | Word::Rejected | Word::Later | Word::Replaced) {
        return vec![button("Reopen", CouncilAct::Reopen(id())), own];
    }
    let topic = src.state.topic(&d.id);
    let freeze = if topic.frozen { "Go on" } else { "Freeze" };
    vec![
        own,
        button("Ask sealed", CouncilAct::AskSealed(id())).keys("s"),
        button("Ask for evidence", CouncilAct::AskEvidence(id())).keys("e"),
        button("Prove it", CouncilAct::Prove(id())).keys("E"),
        button("Switch sides", CouncilAct::SwitchSides(id())).keys("x").off(topic.switched),
        button("Third idea", CouncilAct::ThirdIdea(id())).keys("I").off(topic.third),
        button(freeze, CouncilAct::Freeze(id())).keys("z"),
        button("Later", CouncilAct::Later(id())),
    ]
}
