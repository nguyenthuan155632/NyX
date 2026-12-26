//! The mark on a finding, laid out without a window: with Pilot closed, and
//! beside what Pilot has there.

use super::super::ghost::Pointer;
use super::super::tests::{built, state, texts};
use super::*;
use crate::pilot::AgentKind;
use crate::scene::{FakeMeasure, Quad};
use nyx_review::{FindingId, ReviewId};

const PANE: Rect = Rect { x: 100.0, y: 60.0, w: 800.0, h: 600.0 };
const WORDS: &str = "A second click submits twice";

fn row(n: usize) -> Rect {
    Rect::new(PANE.x + 20.0, PANE.y + 20.0 * n as f32, 180.0, 20.0)
}

fn found(who: &str, n: usize) -> Found {
    let at = At { review: ReviewId::parse("r_1").unwrap(), finding: FindingId::new(0, "double"), location: 0 };
    Found { at, who: who.into(), words: WORDS.into(), rows: vec![row(n)], pane: PANE, on: Layer::Panes }
}

fn with(found: &Found, pilot: Option<&PilotView>) -> Layout {
    build(&UiState { found: Some(found), ..state(1000.0, &StatusInfo::default(), pilot, Hit::None) }, &mut FakeMeasure)
}

fn quads(l: &Layout) -> Vec<Quad> {
    l.over.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.clone()) } else { None }).collect()
}

/// Where the words of `who` are: the name is on its colour.
fn tag(l: &Layout, tint: Rgba) -> Vec<Rect> {
    quads(l).into_iter().filter(|q| q.border == tint && q.fill != NONE).map(|q| q.rect).collect()
}

/// It is the mark of an agent of that name, line for line, with Pilot closed.
#[test]
fn a_finding_has_the_mark_an_agent_makes() {
    for (who, kind) in [("Claude", AgentKind::Claude), ("Codex", AgentKind::Codex)] {
        let mut v = PilotView { pointer: Some(Pointer { at: Slot::A, from: None }), ..PilotView::default() };
        v.ghosts.push(Ghost { slot: Slot::A, kind, words: WORDS.into(), rows: vec![row(5)], pane: PANE, on: Layer::Panes });
        let (agent, finding) = (built(1000.0, &v, Hit::None), with(&found(who, 5), None));
        assert_eq!(quads(&finding), quads(&agent), "{who}");
        assert_eq!(texts(&finding.over), texts(&agent.over));
        assert_eq!(finding.hits, build(&state(1000.0, &StatusInfo::default(), None, Hit::None), &mut FakeMeasure).hits, "it takes no click");
    }
}

/// Both targets keep their marks, their letters and their place, and no words
/// are over a target or over other words.
#[test]
fn it_keeps_off_what_is_pinned_and_what_an_agent_says() {
    let mut v = PilotView { pointer: Some(Pointer { at: Slot::A, from: None }), ..PilotView::default() };
    for (slot, n) in [(Slot::A, 4), (Slot::B, 7)] {
        v.outlines.push(Outline { slot: Some(slot), rows: vec![row(n)], pane: PANE, on: Layer::Panes });
    }
    v.ghosts.push(Ghost { slot: Slot::A, kind: AgentKind::Claude, words: "it fails here".into(), rows: vec![row(4)], pane: PANE, on: Layer::Panes });
    let alone = built(1000.0, &v, Hit::None);
    let theirs = tag(&alone, tint("Claude"))[0];
    for n in [3, 5, 6, 8] {
        let l = with(&found("Codex", n), Some(&v));
        let drawn = quads(&l);
        assert!(quads(&alone).iter().all(|q| drawn.contains(q)), "{n}: all that was there");
        let ours = tag(&l, tint("Codex"));
        assert_eq!(ours.len(), 1, "{n}");
        for other in [row(4), row(7), row(n), theirs] {
            assert!(!overlaps(&ours[0], &other), "{n}: {:?} {other:?}", ours[0]);
        }
        let all = texts(&l.over);
        assert!(all.contains(&"“it fails here”") && all.iter().any(|t| t.contains("second click")), "{all:?}");
    }
}

/// Reviewers have names of any length, and most are no agent NyX knows.
#[test]
fn a_long_name_leaves_the_words_their_room() {
    assert_eq!([tint("claude"), tint("Claude (review)"), tint("Performance bot"), tint("")], [tint("Claude"), tint("Claude"), BLUE, BLUE]);
    let who = "The one who looks at performance in the checkout";
    let l = with(&found(who, 5), None);
    let all = texts(&l.over);
    assert!(all.iter().any(|t| t.starts_with("The one") && t.ends_with('…')) && !all.contains(&who), "{all:?}");
    assert!(all.iter().any(|t| t.contains("second click submits")), "{all:?}");
}

/// Under a palette there is the line, and no word that would show through; and
/// one that is in the panel is not drawn with the panes.
#[test]
fn it_is_drawn_with_what_it_is_on() {
    let history = HistoryView { query: String::new(), source: String::new(), items: Vec::new(), first: 0, selected: 0, matched: 0, total: 0, loading: false, note: None };
    let l = build(&UiState { found: Some(&found("Claude", 5)), history: Some(&history), ..state(1000.0, &StatusInfo::default(), None, Hit::None) }, &mut FakeMeasure);
    assert!(!texts(&l.over).iter().any(|t| t.contains("second click")));
    let l = with(&Found { on: Layer::Git, ..found("Claude", 5) }, None);
    assert!(tag(&l, tint("Claude")).is_empty(), "there is no panel");
}
