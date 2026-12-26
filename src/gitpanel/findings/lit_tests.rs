//! Where the place of a finding is said to be, for its mark, against where its
//! lines are drawn, and when it is nowhere.

use std::rc::Rc;
use std::time::Instant;

use nyx_review::{FindingId, Status};
use serde_json::json;

use super::super::branches::tests::commit;
use super::super::click_tests::layout_with;
use super::super::pointing::InWindow;
use super::super::Watched;
use super::tests::*;
use super::*;
use crate::scene::{Font, Prim, Rect};
use crate::ui::Hit;
use crate::ui::git::diff::LINE_H;

const SCALE: f32 = 2.0;

fn window(p: &Watched) -> InWindow<'_> {
    InWindow { panel: p, size: (p.window.0 * SCALE, p.window.1 * SCALE), scale: SCALE }
}

fn lit(p: &Watched) -> Rc<Lit> {
    window(p).lit().expect("the page of a finding")
}

/// The text that is drawn on each row that is lit.
fn drawn(p: &Watched) -> Vec<String> {
    let l = layout_with(p, Hit::None);
    let words: Vec<_> = l.under.iter().chain(&l.over).filter_map(|p| if let Prim::Label(t) = p { Some(t) } else { None }).filter(|t| t.font == Font::Mono).collect();
    let on = |(text, row): &(Rect, Rect)| {
        let here = |x: f32, y: f32| (y - row.y - row.h / 2.0).abs() < 0.6 && x >= text.x - 0.6 && x <= text.x + text.w;
        words.iter().filter(|t| here(t.x, t.y)).map(|t| t.text.to_string()).filter(|t| !["+", "−", " "].contains(&t.as_str())).collect::<String>()
    };
    lit(p).rows.iter().map(on).collect()
}

/// A window with the page of the first finding, which is about lines 200 and
/// 201; the second is about line 12. Between and after them is more than the
/// page has room for.
fn opened(name: &str) -> (World, ReviewId, Watched) {
    let mut w = World::new(&format!("lit-{name}"));
    let more = [40, 60, 80, 100, 120, 140, 160, 180, 220, 240, 260, 280].map(|n| (n, "more();"));
    commit(&w.work, "src/checkout.ts", &lines(300, &[&[(12, "price();"), (200, "submit();"), (201, "submit();")], &more[..]].concat()), "More");
    let (review, _) = w.start("Checkout");
    w.publish(&review, ("submit", 1, "Why."), json!([
        {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 200, "end": 201},
        {"kind": "diff", "path": "src/checkout.ts", "side": "old", "start": 12, "end": 12},
    ]));
    w.add(&review, "price", (12, 12));
    let mut p = Watched::new(w.panel(1440.0));
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    (w, review, p)
}

fn at(review: &ReviewId, finding: &str, location: usize) -> At {
    At { review: review.clone(), finding: FindingId::new(0, finding), location }
}

#[test]
fn the_lines_of_a_finding_are_lit_where_they_are_drawn() {
    let (_w, review, mut p) = opened("drawn");
    let first = lit(&p);
    assert_eq!((&first.at, first.who.as_str(), first.words.as_str()), (&at(&review, "submit", 0), "tester", "Finding submit"));
    assert_eq!(drawn(&p), ["submit();", "submit();"]);
    assert!(first.rows.iter().all(|(_, row)| row.y >= first.area.y && row.y + row.h <= first.area.y + first.area.h && row.h == LINE_H * SCALE));
    // The other place of it, on the other side of the change; then beside each
    // other, where only its own half is lit.
    p.key(&ch("]"), NONE);
    assert_eq!((lit(&p).at.location, drawn(&p)), (1, vec!["line 12;".to_string()]));
    p.key(&ch("d"), NONE);
    let split = lit(&p);
    assert_eq!(drawn(&p), ["line 12;"]);
    assert!(split.rows[0].1.w < split.area.w / 2.0 + 1.0, "{split:?}");
    p.key(&ch("["), NONE);
    let split = lit(&p);
    assert!(split.rows.len() == 2 && split.rows[0].1.x > split.area.x + split.area.w / 3.0, "the new side: {split:?}");
}

#[test]
fn lines_out_of_view_or_under_something_are_not_lit() {
    let (_w, _, mut p) = opened("hidden");
    // Scrolled with them, then away.
    let before = lit(&p).rows.clone();
    p.scroll(LINE_H);
    let after = lit(&p).rows.clone();
    assert_eq!((after.len(), after[0].1.y), (2, before[0].1.y - LINE_H * SCALE));
    p.scroll(100_000.0);
    assert!(lit(&p).rows.is_empty(), "the place is known, and nothing of it is in view");
    p.scroll(-100_000.0);
    assert!(lit(&p).rows.is_empty());
    p.key(&ch("n"), NONE);
    p.key(&ch("p"), NONE);
    assert_eq!(lit(&p).rows.len(), 2);
    // A menu, a dialog, the shortcuts, and the words over the whole page.
    for (opens, closes) in [("s", Key::Escape), ("t", Key::Escape), ("?", Key::Escape), ("e", ch("e"))] {
        p.key(&ch(opens), NONE);
        let hides = lit(&p).rows.is_empty();
        p.key(&closes, NONE);
        // All of the words show already, so there is nothing for `e` to do.
        assert!(hides || opens == "e", "{opens}");
        assert_eq!(lit(&p).rows.len(), 2, "{opens}");
    }
    // The list, another section and a closed panel are about no place.
    p.key(&Key::Escape, NONE);
    assert!(window(&p).lit().is_none());
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    p.go(super::super::Section::Overview);
    assert!(window(&p).lit().is_none());
    p.go(super::super::Section::Review);
    assert!(window(&p).lit().is_some());
    p.toggle();
    assert!(window(&p).lit().is_none());
}

/// The lines are others now: the finding stays, says that it is stale and has
/// them as they were, and nothing is lit until they are back.
#[test]
fn lines_that_changed_are_not_lit_and_the_finding_stays() {
    let (w, review, mut p) = opened("stale");
    let file = w.work.join("src/checkout.ts");
    let was = std::fs::read_to_string(&file).unwrap();
    commit(&w.work, "src/checkout.ts", &lines(300, &[(12, "price();"), (200, "submit();"), (201, "once();")]), "Once");
    p.refresh();
    p.run_jobs();
    assert_eq!((lit(&p).at.clone(), lit(&p).rows.len()), (at(&review, "submit", 0), 0));
    let text = words(&p);
    assert!(text.contains("Finding submit") && text.contains("Stale") && text.contains("submit();"), "{text}");
    commit(&w.work, "src/checkout.ts", &was, "Twice");
    p.refresh();
    p.run_jobs();
    assert_eq!(drawn(&p), ["submit();", "submit();"]);
}

/// What was asked for one finding and comes once the person is at another moves
/// nothing, and neither does what an agent publishes meanwhile.
#[test]
fn an_answer_that_comes_late_moves_no_mark() {
    let (mut w, review, mut p) = opened("late");
    p.refresh();
    p.key(&ch("n"), NONE);
    // The reads for the first one are still out.
    assert!(!p.manual.waiting().is_empty());
    assert_eq!((lit(&p).at.clone(), drawn(&p)), (at(&review, "price", 0), vec!["price();".to_string()]));
    p.run_jobs();
    assert_eq!((lit(&p).at.clone(), drawn(&p)), (at(&review, "price", 0), vec!["price();".to_string()]));
    let before = lit(&p).rows.clone();
    for change in [w.add(&review, "new", (201, 201)), w.add_with(&review, "submit", (200, 200), 2, "More.")] {
        w.tell(&mut p, &change);
        assert_eq!((&lit(&p).at, &lit(&p).rows), (&at(&review, "price", 0), &before));
    }
    // The one that shows says that it is about other lines: it goes there,
    // once they are looked up, and is nowhere until then.
    let change = w.add_with(&review, "price", (200, 200), 2, "Elsewhere.");
    p.show_reviews(&w.service.reviews(), Some(&change));
    assert!(lit(&p).rows.is_empty(), "{:?}", drawn(&p));
    p.run_jobs();
    assert_eq!(drawn(&p), ["submit();"]);
}

/// A frame asks where the mark is each time. It is worked out for a change of
/// the panel only, and a status is none that moves it.
#[test]
fn where_it_is_is_worked_out_once_a_change() {
    let (mut w, review, mut p) = opened("once");
    let first = lit(&p);
    assert!((0..100).all(|_| Rc::ptr_eq(&first, &lit(&p))));
    let change = w.service.say(&review, &[FindingId::new(0, "submit")], Status::Acknowledged, None).unwrap();
    w.tell(&mut p, &change);
    assert_eq!(*first, *lit(&p));
    // At rest there is nothing to draw because of it.
    let rev = p.rev();
    assert!(!p.due(Instant::now()).0);
    lit(&p);
    assert_eq!(p.rev(), rev);
}

/// Five hundred findings: going from page to page makes each page once, mark
/// and all, and the frames after that make nothing.
#[test]
fn among_hundreds_of_findings_a_mark_costs_its_own_page() {
    let mut w = World::new("lit-many");
    let (review, _) = w.start("Checkout");
    w.add(&review, "f0", (200, 201));
    w.copies(&review, 500);
    let mut p = Watched::new(w.panel(1440.0));
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    lit(&p);
    work();
    // Rows of the list as many as are near its view, for the row selected.
    let most = (3.0 * 900.0 / crate::ui::git::finding::ROW_H) as usize + 2;
    let start = Instant::now();
    for k in 1..=200 {
        p.key(&ch("n"), NONE);
        let now = lit(&p);
        assert_eq!((now.at.finding.id.clone(), now.rows.len()), (format!("f{k}"), 2));
    }
    let (cost, took) = (work(), start.elapsed());
    assert!(cost.lists == 0 && cost.pages <= 200 && cost.rows <= 200 * most, "{cost:?} for 200 pages");
    // Far more than it takes, for what is not counted.
    assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    let now = lit(&p);
    assert!((0..10_000).all(|_| Rc::ptr_eq(&now, &lit(&p))));
    let cost = work();
    assert_eq!((cost.lists, cost.pages, cost.rows), (0, 0, 0), "at rest");
}
