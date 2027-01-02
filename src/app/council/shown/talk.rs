//! What was said, and what was run and read.

use nyx_council::{Actor, DecisionId, Evidence, Note, Ref, Seen, Source as From, Turn, TurnKind, turning_points};

use super::{Source, button, topic};
use crate::ui::council::{Button, By, CouncilAct, EvidenceView, FieldId, FieldView, Follow, OUTPUT, PieceView, TalkView, To, TurnView, colors::Ink};

pub fn talk(src: &Source) -> TalkView {
    let (turns, older) = turns(src, None);
    let sealed = src.state.envelopes.iter().rev().find(|e| e.is_closed() && e.asks == nyx_council::Asked::Opinion);
    TalkView {
        turns,
        older,
        now: if src.past { Vec::new() } else { working(src) },
        sealed: sealed.map(|e| e.from.iter().map(|s| (src.lane(*s), e.sealed.contains_key(s))).collect()),
        rests: src.needs.contains(&nyx_council::Need::TalkRests),
        new: src.state.turns.iter().filter(|t| t.at > src.st.seen && !t.by.is_person()).count().min(if src.st.seen == 0 { 0 } else { 99 }),
    }
}

/// Who is at work, and with what. In a blind round that could tell who it is.
fn working(src: &Source) -> Vec<(usize, String)> {
    if src.is_blind() {
        return Vec::new();
    }
    src.around.live.iter().filter(|(s, _)| src.state.seat(*s).is_some_and(|s| s.is_present())).map(|(s, words)| (src.lane(*s), words.clone())).collect()
}

/// A word in the talk, of whatever kind.
enum Said<'a> {
    Turn(&'a Turn),
    Note(&'a Note),
}

impl Said<'_> {
    fn at(&self) -> u64 {
        match self {
            Self::Turn(t) => t.at,
            Self::Note(n) => n.at,
        }
    }
}

/// The last turns, those on `about` or all, and how many are before them.
pub fn turns(src: &Source, about: Option<&DecisionId>) -> (Vec<TurnView>, usize) {
    let state = src.state;
    let here = |d: &Option<DecisionId>| about.is_none() || d.as_ref() == about;
    let mut all: Vec<Said> = state.turns.iter().filter(|t| here(&t.about) && t.kind != TurnKind::GoOn).map(Said::Turn).collect();
    all.extend(state.notes.iter().filter(|n| here(&n.about)).map(Said::Note));
    all.sort_by_key(Said::at);
    if src.st.turning {
        let kept = matters(src);
        all.retain(|s| match s {
            Said::Turn(t) => t.by.is_person() || t.idea || kept.contains(&t.id.0),
            Said::Note(_) => true,
        });
    }
    let whole = about.map_or(state.turns.len() + state.notes.len(), |_| all.len());
    let skipped = all.len().saturating_sub(src.st.turns);
    let mut out: Vec<TurnView> = Vec::with_capacity(all.len() - skipped);
    let mut before = None;
    for s in &all[skipped..] {
        let mut view = match s {
            Said::Turn(t) => turn(src, t, about.is_none()),
            Said::Note(n) => note(src, n),
        };
        view.same = before == Some(view.by);
        before = Some(view.by);
        out.push(view);
    }
    let older = if src.st.turning { whole.saturating_sub(all.len()) } else { skipped };
    (out, older)
}

/// Turns that changed a mind, became a point or began a branch.
fn matters(src: &Source) -> Vec<String> {
    let state = src.state;
    let mut all: Vec<String> = state.decisions.iter().filter_map(|d| d.turn.as_ref()).map(|t| t.0.clone()).collect();
    for d in &state.decisions {
        let because = turning_points(state, &d.id).into_iter().flat_map(|t| t.because);
        all.extend(because.filter_map(|r| if let Ref::Turn(id) = r { Some(id.0) } else { None }));
    }
    let forks = src.head.branches.iter().filter_map(|b| b.from.as_ref());
    all.extend(forks.filter_map(|r| if let Ref::Turn(id) = r { Some(id.0.clone()) } else { None }));
    all
}

fn turn(src: &Source, t: &Turn, all: bool) -> TurnView {
    let selected = src.st.turn.as_ref() == Some(&t.id);
    let by = match &t.by {
        Actor::Seat(s) => By::Lane(src.lane(s.seat)),
        Actor::Person(_) => By::You,
        Actor::Nyx => By::Nyx,
    };
    let point = src.state.decisions.iter().find(|d| d.turn.as_ref() == Some(&t.id));
    let mut links: Vec<(String, CouncilAct)> = Vec::new();
    if let Some(id) = t.about.as_ref().filter(|_| all) {
        links.push((format!("on {}", src.title(id)), CouncilAct::Follow(Follow::Point(id.clone()))));
    }
    if let Some(d) = point {
        links.push((format!("It became the point “{}”", src.text(&d.title)), CouncilAct::Follow(Follow::Point(d.id.clone()))));
    }
    links.extend(t.cites.iter().filter_map(|r| topic::link(src, r)));
    let branch = src.head.branches.iter().find(|b| b.from == Some(Ref::Turn(t.id.clone())));
    let quote = t.re.as_ref().and_then(|re| src.state.turn(re)).map(|re| format!("{}: {}", super::rows::actor(src, &re.by), src.text(&re.text)));
    TurnView {
        id: t.id.clone(),
        by,
        same: false,
        kind: kind(t.kind),
        text: src.text(&t.text),
        idea: t.idea,
        guided: t.guided,
        assigned: t.assigned,
        new: src.st.seen > 0 && t.at > src.st.seen && !t.by.is_person(),
        open: src.st.unfolded.contains(&t.id),
        selected,
        quote,
        links,
        branch: branch.map(|b| (b.name.clone(), b.id.clone())),
        buttons: if selected && !src.past && !src.head.closed { on_turn(t, point.is_some()) } else { Vec::new() },
        fork: (src.st.fork.as_ref() == Some(&t.id) && !src.past).then(|| fork(src, t)),
    }
}

fn on_turn(t: &Turn, is_point: bool) -> Vec<Button> {
    let id = || t.id.clone();
    vec![
        button(if t.idea { "No idea after all" } else { "An idea" }, CouncilAct::Idea(id())).keys("i"),
        button("Make a point of it", CouncilAct::MakePoint(id())).keys("D").off(is_point),
        button("Prove it", CouncilAct::ProveTurn(id())).keys("E"),
        button("Branch here", CouncilAct::AskFork(id())).keys("B"),
    ]
}

fn fork(src: &Source, t: &Turn) -> FieldView {
    let edit = src.st.draft(FieldId::Fork).map(|e| e.view()).unwrap_or_default();
    let send = button("Branch", CouncilAct::Fork(t.id.clone())).keys("↩").go().off(edit.text.trim().is_empty());
    let mut f = FieldView::new(FieldId::Fork, edit, src.st.writes == Some(FieldId::Fork), "A name for the branch", send);
    f.warns = Some(("Both begin it with a new session and a brief. What is said there stays there.".into(), Ink::Dim));
    f
}

fn note(src: &Source, n: &Note) -> TurnView {
    let id = nyx_council::TurnId(n.id.to_string());
    let (lane, selected) = (src.lane(n.seat), src.st.turn.as_ref() == Some(&id));
    let text = n.text.as_ref().map_or_else(|| "You wrote something in its terminal. NyX keeps only that it was.".into(), |t| src.text(t));
    let can = selected && !src.past && !src.head.closed && n.text.is_some() && n.shared.is_none();
    let mut buttons = Vec::new();
    if can {
        buttons.push(button("Publish it to all", CouncilAct::Share(n.id.clone())).keys("P"));
    }
    TurnView {
        by: if n.asks { By::Asks(lane) } else { By::Whisper(lane) },
        text,
        open: src.st.unfolded.contains(&id),
        selected,
        kind: if n.shared.is_some() { "published" } else { "" },
        buttons,
        id,
        ..TurnView::default()
    }
}

fn kind(kind: TurnKind) -> &'static str {
    match kind {
        TurnKind::Talk | TurnKind::GoOn => "",
        TurnKind::Claim => "claims",
        TurnKind::Counter => "counters",
        TurnKind::Question => "asks",
        TurnKind::Answer => "answers",
        TurnKind::Evidence => "shows",
        TurnKind::Proposal => "proposes",
        TurnKind::Concede => "concedes",
        TurnKind::Narrow => "narrows it",
    }
}

/// The field under the talk or a point.
pub fn field(src: &Source) -> FieldView {
    let (st, state) = (src.st, src.state);
    let edit = st.draft(FieldId::Say).map(|e| e.view()).unwrap_or_default();
    let all = if state.seats.len() > 2 { "all" } else { "both" };
    let mut receivers = vec![(format!("To {all}"), Ink::You, To::All)];
    let members: Vec<_> = state.seats.iter().filter(|s| s.is_member()).collect();
    receivers.extend(members.iter().map(|s| (src.name(s.id), if src.is_blind() { Ink::Text } else { Ink::Seat(super::lanes(src)[src.lane(s.id)].lane.ink) }, To::One(s.id))));
    receivers.push((format!("{}, sealed", if all == "all" { "All" } else { "Both" }), Ink::Text, To::Sealed));
    let (hint, send, warns) = match st.to {
        To::All => ("Say something", "Send", None),
        To::Sealed => ("Ask something", "Ask", Some(("Nobody sees the answer of another before all are in.".to_owned(), Ink::Dim))),
        To::One(seat) => {
            let others: Vec<String> = members.iter().filter(|s| s.id != seat).map(|s| src.name(s.id)).collect();
            let verb = if others.len() > 1 { "are" } else { "is" };
            ("Say it privately", "Send", Some((format!("Only {} gets this. {} {verb} not told.", src.name(seat), others.join(" and ")), Ink::Need)))
        }
    };
    let off = edit.text.trim().is_empty() || src.head.closed || src.around.cannot_save;
    let mut f = FieldView::new(FieldId::Say, edit, st.writes == Some(FieldId::Say), hint, button(send, CouncilAct::Send).keys("↩").off(off));
    (f.to, f.receivers, f.warns) = (st.to, receivers, warns);
    f.on = st.topic().map(|id| format!("on {}", src.title(id)));
    f
}

pub fn evidence(src: &Source) -> EvidenceView {
    let state = src.state;
    EvidenceView {
        pieces: state.evidence.iter().rev().map(|e| piece(src, e)).collect(),
        running: state.experiments.iter().filter(|x| !x.is_over()).map(|x| topic::experiment(src, x)).collect(),
    }
}

fn piece(src: &Source, e: &Evidence) -> PieceView {
    let state = src.state;
    let times = state.evidence.iter().filter(|o| o.repeats.as_ref() == Some(&e.id)).count();
    let seen = match (e.seen, e.from, e.own_word) {
        (Seen::OnlyTold, ..) | (_, _, true) => "Only told. NyX did not see it.",
        (_, From::Command, _) => "NyX saw the command end.",
        (_, From::Browser, _) => "NyX saw the page.",
        (_, From::File, _) => "NyX read the file.",
        (_, From::Person, _) => "You pointed at it.",
        (_, From::Review, _) => "From a review in NyX.",
    };
    let told = e.seen == Seen::OnlyTold || e.own_word;
    let mut words = seen.to_owned();
    match (times, &e.repeats) {
        (0, None) if e.from == From::Command => words.push_str(" Run once."),
        (0, Some(_)) => words.push_str(" It repeats an earlier run."),
        (0, None) => {}
        (n, _) => words.push_str(&format!(" Repeated {}.", if n == 1 { "once".into() } else { format!("{n} times") })),
    }
    for (is, text) in [(e.partial, " It ended before it was done."), (e.private, " Only you and its author see it.")] {
        if is {
            words.push_str(text);
        }
    }
    let changed = state.decisions.iter().flat_map(|d| {
        let by_it = turning_points(state, &d.id).into_iter().filter(|t| t.because.contains(&Ref::Evidence(e.id.clone())));
        by_it.map(|t| (src.lane(t.seat), format!("“{}”", src.text(&d.title))))
    });
    let lines = e.head.lines().count();
    PieceView {
        id: e.id.clone(),
        title: src.text(&e.title),
        by: e.by.map_or(if e.from == From::Person { By::You } else { By::Nyx }, |s| By::Lane(src.lane(s))),
        seen: words,
        told,
        shows: src.text(&e.shows),
        command: e.command.as_ref().map(|c| src.text(c)),
        head: src.text(&e.head.lines().take(OUTPUT).collect::<Vec<_>>().join("\n")),
        rest: lines.saturating_sub(OUTPUT),
        touches: e.about.iter().filter_map(|id| topic::link(src, &Ref::Decision(id.clone()))).collect(),
        changed: changed.collect(),
        selected: src.st.piece.as_ref() == Some(&e.id),
    }
}
