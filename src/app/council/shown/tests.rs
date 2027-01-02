//! What is shown of Councils that were recorded.

use nyx_council::{BranchId, Log, Reader, SeatId, Standing, Word};

use super::*;
use crate::ui::council::{Area, Follow, Form, Kept, PanelView, To, View};

fn logs() -> Vec<(String, Council)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/nyx-council/tests/logs");
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    let mut all: Vec<(String, Council)> = files
        .filter(|f| f.extension().is_some_and(|e| e == "log"))
        .map(|f| {
            let (log, ended) = Log::read(std::fs::read_to_string(&f).unwrap().lines());
            assert_eq!(ended, None);
            (f.file_stem().unwrap().to_string_lossy().into_owned(), Council::of(&log))
        })
        .collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(all.len() > 20);
    all
}

fn log(name: &str) -> Council {
    logs().into_iter().find(|(n, _)| n.ends_with(name)).unwrap_or_else(|| panic!("{name}")).1
}

fn open() -> SurfaceState {
    SurfaceState { form: Form::Open, ..SurfaceState::default() }
}

fn view(c: &Council, st: &SurfaceState) -> CouncilView {
    shown(Some(c), st, &Around::default(), None)
}

fn agents() -> Vec<Agent> {
    let one = |kind: AgentKind, taken| Agent { kind, name: kind.name().into(), about: String::new(), taken, accepts_all: false };
    vec![one(AgentKind::Claude, false), one(AgentKind::Codex, false), one(AgentKind::Codex, true)]
}

/// Each log, in each branch, view and panel, gives a view in which every
/// reference leads somewhere, and the same one again.
#[test]
fn every_recorded_council_can_be_shown() {
    for (name, c) in logs() {
        for branch in c.branches.iter().map(|b| b.id.clone()) {
            let state = c.state(&branch).unwrap();
            let points = state.decisions.iter().map(|d| Some(d.id.clone()));
            for selected in points.chain([None]) {
                for panel in [None, Some(PanelId::Approve), Some(PanelId::Compare), Some(PanelId::Memory), Some(PanelId::Recovered), Some(PanelId::Objective), Some(PanelId::Keys)] {
                    let st = SurfaceState { branch: branch.clone(), inside: selected.is_some(), selected: selected.clone(), panel, turn: state.turns.last().map(|t| t.id.clone()), ..open() };
                    let v = view(&c, &st);
                    assert_eq!(v.topic.is_some(), selected.is_some(), "{name}");
                    assert_eq!(v.lanes.len(), state.seats.len());
                    assert!(v.rows.iter().all(|r| !r.title.is_empty() && !r.words.is_empty()), "{name}");
                    assert_eq!(v.rows.iter().map(|r| r.folded.max(1)).sum::<usize>(), state.decisions.iter().filter(|d| d.replaced_by.is_none() && d.split_into.is_empty()).count(), "{name}");
                    let again = shown(Some(&c), &st, &Around::default(), Some(&v));
                    assert_eq!(again.revision, v.revision, "{name}: {selected:?} {panel:?}");
                    assert!(!v.spoken().is_empty());
                }
            }
        }
    }
}

/// The names are those the crate gives the person.
#[test]
fn names_and_words_are_those_of_the_crate() {
    for (name, c) in logs() {
        let seen = c.visible_to(&BranchId::main(), Reader::Person).unwrap();
        let v = view(&c, &open());
        for (lane, seat) in v.lanes.iter().zip(seen.seats()) {
            assert_eq!(lane.name, seen.name(seat.id), "{name}");
        }
        for r in v.rows.iter().filter(|r| r.folded == 0) {
            let d = seen.decision(r.id.as_str()).unwrap();
            let word = seen.word(d);
            assert!(r.words.starts_with(word.sign()), "{name}: {} {word:?}", r.words);
            assert!(r.words.ends_with(&word.say(|s| seen.name(s))), "{name}: {}", r.words);
        }
    }
}

/// A moment is shown as it was, with nothing to do to it.
#[test]
fn the_past_can_be_looked_at_from_its_first_event_to_its_last() {
    for (name, c) in logs() {
        for at in 1..=c.seq {
            let past = Council::at(c.log(), BranchId::main(), at);
            let st = SurfaceState { replay: Some(at), selected: past.state().decisions.last().map(|d| d.id.clone()), ..open() };
            let v = shown(Some(&c), &st, &Around { past: Some(&past), ..Around::default() }, None);
            let r = v.replay.as_ref().unwrap();
            assert!(r.words.len() > 10 && !r.words.contains("““"), "{name} {at}: {}", r.words);
            assert!(v.head.past && v.needs.is_none() && v.field.is_none() && v.main.is_none(), "{name} {at}");
            assert!(v.topic.iter().all(|t| t.buttons.is_empty() && t.deadlock.is_none()), "{name} {at}");
            assert!(v.talk.turns.iter().all(|t| t.buttons.is_empty()));
        }
    }
}

#[test]
fn a_point_that_talk_does_not_settle_has_the_ways_on() {
    // In the end the person decided it: what was there just before that.
    let whole = log("deadlock");
    let (mut now, mut last) = (Council::new(), None);
    for e in whole.log().events() {
        now.apply(e);
        if let Some(d) = now.main().decisions.iter().find(|d| nyx_council::deadlock(now.main(), &d.id).is_some_and(|s| s.positions.len() > 1)) {
            last = Some((now.clone(), d.id.clone()));
        }
    }
    let (c, d) = last.expect("one is stuck, and each said where it stands");
    let st = SurfaceState { selected: Some(d.clone()), inside: true, ..open() };
    let v = view(&c, &st);
    let card = v.topic.as_ref().unwrap().deadlock.as_ref().unwrap();
    assert!(card.positions.len() >= 2 && card.ways.len() >= 3, "{card:?}");
    assert_eq!(card.ways[0].keys, "1");
    assert!(card.ways.iter().all(|w| matches!(&w.act, CouncilAct::Way(id, _) if *id == d)));
    assert!(v.head.needs_you, "{:?}", v.needs);
    assert!(!v.head.says.is_empty());
}

#[test]
fn what_waits_for_the_person_is_one_line() {
    let mut seen = 0;
    for (name, c) in logs() {
        let v = view(&c, &open());
        let Some(n) = &v.needs else { continue };
        seen += 1;
        assert!(!n.text.is_empty() && !n.text.contains('\n') && n.buttons.len() <= 2, "{name}: {n:?}");
        assert!(n.text.ends_with(['.', '?']) || n.text.contains(": "), "{name}: {}", n.text);
    }
    assert!(seen > 5, "{seen}");
}

#[test]
fn approval_names_exactly_what_it_is_for() {
    for (name, c) in logs() {
        let v = view(&c, &SurfaceState { panel: Some(PanelId::Approve), ..open() });
        let Some(PanelView::Approve(a)) = &v.panel else { panic!("{name}") };
        let standing = Standing::of(&c, c.main());
        assert_eq!(a.id, standing.id, "{name}");
        let yes = a.buttons.iter().find(|b| matches!(&b.act, CouncilAct::Approve(id) if *id == standing.id));
        // What is approved already is not asked for again.
        assert_eq!(yes.is_none(), standing.is_valid(), "{name}");
        assert!(yes.is_none_or(|b| b.text.contains(standing.id.short(4))), "{name}");
        assert_eq!(v.main.is_some(), yes.is_some_and(|b| !b.off), "{name}");
        let all: u32 = a.counts.iter().map(|c| c.0).sum();
        let t = c.main().tally();
        assert_eq!(all, t.agreed + t.with_concern + t.by_you + t.over_an_objection + t.to_confirm + t.later + t.open, "{name}");
    }
}

#[test]
fn a_private_word_says_who_is_not_told() {
    let c = log("private");
    let b = c.main().seats[1].id;
    let v = view(&c, &SurfaceState { to: To::One(b), view: Some(View::Talk), ..open() });
    let f = v.field.as_ref().unwrap();
    let (warns, _) = f.warns.as_ref().unwrap();
    assert!(warns.starts_with(&format!("Only {} gets this.", v.lanes[1].name)) && warns.contains(&v.lanes[0].name) && warns.ends_with("not told."), "{warns}");
    assert!(f.send.off, "nothing is written");
    assert_eq!(f.receivers.len(), 4);
    assert!(v.talk.turns.iter().any(|t| matches!(t.by, crate::ui::council::By::Whisper(_) | crate::ui::council::By::Asks(_))));
}

#[test]
fn news_that_nobody_may_tell_can_be_copied() {
    let c = log("wakes");
    let a = c.main().seats[0].id;
    let v = shown(Some(&c), &open(), &Around { news: &[a], ..Around::default() }, None);
    let n = v.notices.last().unwrap();
    assert!(n.text.contains(&v.lanes[0].name) && n.text.contains("news"), "{}", n.text);
    assert_eq!(n.sentence, Some(nyx_council::Notice::news().to_string()));
    assert_eq!(n.buttons[0].act, CouncilAct::Copy(nyx_council::Notice::news().to_string()));
}

#[test]
fn what_cannot_be_saved_or_read_is_said_first() {
    let c = log("closed");
    let around = Around { cannot_save: true, says: Some("The plan changed."), ..Around::default() };
    let v = shown(Some(&c), &open(), &around, None);
    assert!(v.notices[0].text.starts_with("Council cannot save.") && v.notices[0].buttons[0].act == CouncilAct::SaveAgain);
    assert_eq!(v.notices[1].buttons[0].act, CouncilAct::Read);
    assert!(v.head.needs_you && v.head.says == "Council cannot save");
}

#[test]
fn without_a_council_it_is_the_start_of_one() {
    let all = agents();
    let around = Around { agents: &all, folder: "Each in a folder of its own, from main.", ..Around::default() };
    let mut st = open();
    let start = |st: &SurfaceState, around: &Around| {
        let v = shown(None, st, around, None);
        let Some(PanelView::Start(s)) = v.panel.clone() else { panic!() };
        (s, v.main)
    };
    let (s, main) = start(&st, &around);
    assert!(shown(None, &st, &around, None).head.word.is_empty());
    assert!(!s.wake && !s.commits && !s.shared && !s.ready && main.is_none(), "nothing is ticked");
    assert_eq!(s.limit.edit.text, nyx_council::WAKES.to_string());
    assert!(s.wrong.unwrap().contains("two companies"));
    assert!(s.seats[0].chosen && s.seats[1].chosen && s.seats[2].taken);
    // What another Council has cannot be chosen.
    st.start.seats.insert(2);
    st.start.shared = true;
    st.edit(FieldId::Objective).insert("Work offline");
    let (s, main) = start(&st, &around);
    assert!(s.ready && !s.seats[2].chosen && s.wrong.is_none() && main == Some(CouncilAct::Start));
    // A limit that is none.
    st.start.wake = true;
    *st.edit(FieldId::Limit) = crate::tabs::Rename::new("0", true);
    assert!(!start(&st, &around).0.ready);
    st.start.wake = false;
    st.start.seats.remove(&0);
    assert!(start(&st, &around).0.wrong.unwrap().contains("two agents"));
    st.start.seats.insert(0);
    assert!(!start(&st, &Around { starting: true, ..around.clone() }).0.ready);
    assert_eq!(start(&st, &Around { wrong: Some("codex is not installed."), ..around }).0.wrong.as_deref(), Some("codex is not installed."));
}

#[test]
fn only_what_changed_makes_another_revision() {
    let c = log("landed");
    let st = open();
    let first = view(&c, &st);
    // Where it is and how far it slid is not in it.
    let mut moved = first.clone();
    (moved.at, moved.motion.slide) = (crate::scene::Rect::new(1.0, 2.0, 3.0, 4.0), 0.5);
    assert_eq!(shown(Some(&c), &st, &Around::default(), Some(&moved)).revision, first.revision);
    let live = [(c.main().seats[0].id, "reads a.rs".to_owned())];
    let v = shown(Some(&c), &st, &Around { live: &live, ..Around::default() }, Some(&first));
    assert_eq!(v.revision, first.revision + 1);
    let _: &Kept = &v.kept;
}

#[test]
fn one_step_out_at_a_time() {
    let c = log("landed");
    let d = c.main().decisions[0].id.clone();
    let mut st = SurfaceState::default();
    let go = |st: &mut SurfaceState, act: CouncilAct| {
        let v = view(&c, st);
        assert!(st.take(&act, &v, Some(&c)), "{act:?}");
    };
    go(&mut st, CouncilAct::OpenAt(d.clone()));
    assert!(st.form == Form::Open && st.inside && st.topic() == Some(&d));
    go(&mut st, CouncilAct::Write(FieldId::Say, None));
    st.edit(FieldId::Say).insert("half a word");
    go(&mut st, CouncilAct::Panel(PanelId::Approve));
    assert_eq!(st.writes, None);
    go(&mut st, CouncilAct::Back);
    assert_eq!((st.panel, st.inside), (None, true));
    go(&mut st, CouncilAct::Back);
    assert!(!st.inside);
    // What was half written belongs to its point.
    assert!(st.draft(FieldId::Say).is_none());
    go(&mut st, CouncilAct::Enter);
    assert_eq!(st.draft(FieldId::Say).unwrap().text, "half a word");
    go(&mut st, CouncilAct::Back);
    go(&mut st, CouncilAct::Back);
    assert_ne!(st.form, Form::Open);
    go(&mut st, CouncilAct::Past);
    assert!(st.replay.is_some() && st.form == Form::Open);
    let last = st.replay;
    go(&mut st, CouncilAct::Step(-1));
    assert!(st.replay < last);
    go(&mut st, CouncilAct::Step(1));
    assert_eq!(st.replay, last);
    go(&mut st, CouncilAct::Back);
    assert_eq!(st.replay, None);
    // What is for the Council is not done here.
    let v = view(&c, &st);
    for act in [CouncilAct::Send, CouncilAct::Later(d.clone()), CouncilAct::Start, CouncilAct::Land, CouncilAct::MoreWakes] {
        assert!(!st.take(&act, &v, Some(&c)), "{act:?}");
    }
}

#[test]
fn two_moments_and_two_branches_can_be_compared() {
    let c = log("branches");
    let mut st = open();
    let f = c.branches[1].id.clone();
    assert!(st.take(&CouncilAct::CompareWith(f), &view(&c, &st), Some(&c)));
    assert!(matches!(view(&c, &st).panel, Some(PanelView::Compare(p)) if !p.moments));
    let c = log("landed");
    let mut st = open();
    let go = |st: &mut SurfaceState, act: &CouncilAct| assert!(st.take(act, &view(&c, st), Some(&c)));
    go(&mut st, &CouncilAct::Compare);
    assert_eq!(st.panel, None, "there is one branch only");
    go(&mut st, &CouncilAct::Past);
    go(&mut st, &CouncilAct::MarkMoment);
    go(&mut st, &CouncilAct::Moment(1));
    go(&mut st, &CouncilAct::Compare);
    let at = |seq: Option<Seq>| Council::at(c.log(), BranchId::main(), seq.unwrap());
    let (past, marked) = (at(st.replay), at(st.marked));
    let v = shown(Some(&c), &st, &Around { past: Some(&past), marked: Some(&marked), ..Around::default() }, None);
    let Some(PanelView::Compare(p)) = v.panel else { panic!() };
    assert!(p.moments && p.sides[0].1.is_empty() && p.sides[1].1.len() == c.main().decisions.len(), "nothing was there at first");
    go(&mut st, &CouncilAct::Now);
    assert_eq!((st.panel, st.marked, st.replay), (None, None, None));
}

#[test]
fn the_objective_is_changed_from_what_it_is() {
    let c = log("landed");
    let mut st = open();
    let was = c.main().objective().unwrap().text.clone();
    assert_eq!(view(&c, &st).head.objective, was);
    assert!(st.take(&CouncilAct::Panel(PanelId::Objective), &view(&c, &st), Some(&c)));
    assert_eq!((st.writes, st.draft(FieldId::Objective).unwrap().text.as_str()), (Some(FieldId::Objective), was.as_str()));
}

#[test]
fn a_whisper_is_for_once_and_a_talk_stays_at_its_end() {
    let mut st = SurfaceState { to: To::One(SeatId::A), ..open() };
    st.edit(FieldId::Say).insert("only you");
    st.sent(FieldId::Say);
    assert_eq!((st.to, st.draft(FieldId::Say)), (To::All, None));
    let talk = Area::Talk as usize;
    assert_eq!(st.scrolled[talk], f32::INFINITY);
    st.scroll((Area::Talk, 500.0), -100.0);
    assert_eq!(st.scrolled[talk], 400.0);
    st.scroll((Area::Talk, 500.0), 300.0);
    assert_eq!(st.scrolled[talk], f32::INFINITY);
    st.scroll((Area::Plan, 50.0), 80.0);
    assert_eq!(st.scrolled[Area::Plan as usize], 50.0);
}

#[test]
fn a_followed_link_is_in_view() {
    for (name, c) in logs() {
        let first = view(&c, &SurfaceState { view: Some(View::Talk), ..open() });
        for (_, act) in first.talk.turns.iter().flat_map(|t| &t.links) {
            let CouncilAct::Follow(to) = act else { continue };
            let mut st = SurfaceState { view: Some(View::Talk), ..open() };
            assert!(st.take(act, &first, Some(&c)));
            let v = view(&c, &st);
            let there = match to {
                Follow::Point(id) => v.inside && v.topic.as_ref().is_some_and(|t| t.id == *id),
                Follow::Turn(id) => v.talk.turns.iter().any(|t| t.id == *id && t.selected),
                Follow::Evidence(id) => v.evidence.pieces.iter().any(|e| e.id == *id && e.selected),
            };
            assert!(there, "{name}: {to:?}");
        }
    }
}

#[test]
fn a_reader_of_the_screen_gets_words_and_no_signs() {
    for (name, c) in logs() {
        let all = view(&c, &open()).spoken();
        assert_eq!((all[0].role, all[0].name.as_str()), (Role::Heading, "Council"));
        for s in all.iter().filter(|s| s.role == Role::Row) {
            assert!(!s.state.is_empty() && !s.state.starts_with(['=', '?', '<', '>', '~', '!', '+', '-']), "{name}: {s:?}");
        }
        assert!(all.iter().filter(|s| matches!(s.role, Role::Row | Role::Turn | Role::Field)).all(|s| s.act.is_some()));
    }
}

/// A row tells the same by its threads as by its word.
#[test]
fn a_shape_goes_with_its_word() {
    use crate::ui::council::Shape;
    let c = log("landed");
    let around = Around::default();
    let st = open();
    let src = Source { head: &c, state: c.main(), st: &st, around: &around, past: false, needs: Vec::new() };
    let d = &c.main().decisions[0];
    let (a, b) = (c.main().seats[0].id, c.main().seats[1].id);
    for (word, shape) in [
        (Word::Agreed { concerns: 0 }, Shape::Agree),
        (Word::Disputed, Shape::Dispute),
        (Word::Reopened, Shape::Dispute),
        (Word::Only(a), Shape::Only(0)),
        (Word::Only(b), Shape::Only(1)),
        (Word::Open, Shape::Open),
        (Word::Later, Shape::Later),
        (Word::Shaken, Shape::Shaken),
        (Word::Replaced, Shape::Replaced),
        (Word::Rejected, Shape::Replaced),
        (Word::InPart, Shape::Part),
        (Word::HasToSign(vec![b]), Shape::Part),
    ] {
        assert_eq!(rows::shape(&src, d, &word), shape, "{word:?}");
    }
}

/// What is shown of each recorded Council fits where it is drawn.
#[test]
fn recorded_councils_are_drawn_whole() {
    for (name, c) in logs() {
        for panel in [None, Some(PanelId::Approve), Some(PanelId::Compare), Some(PanelId::Recovered)] {
            for of in [View::Talk, View::Plan, View::Evidence] {
                let mut st = SurfaceState { view: Some(of), panel, ..open() };
                st.selected = c.main().decisions.first().map(|d| d.id.clone());
                let v = view(&c, &st);
                crate::ui::council::check(v, &format!("{name} {panel:?} {of:?}"));
            }
        }
    }
}
