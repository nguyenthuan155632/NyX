//! What is pointed at in a page. A page's view is over all that is drawn in the
//! window, so what is on it is laid out apart, for the view over that.

use super::*;

const LEFT: Rect = Rect { x: 0.0, y: 90.0, w: 590.0, h: 600.0 };
const RIGHT: Rect = Rect { x: 610.0, y: 90.0, w: 590.0, h: 600.0 };

fn on(slot: Slot, layer: Layer, pane: Rect) -> (Outline, Ghost) {
    let rows = vec![Rect::new(pane.x + 100.0, 200.0, 120.0, 30.0)];
    let words = format!("mark {}", slot.letter());
    (Outline { slot: Some(slot), rows: rows.clone(), pane, on: layer }, Ghost { slot, kind: AgentKind::Claude, words, rows, pane, on: layer })
}

/// Both targets with a mark, the first on `a` and the second on `b`, and the
/// pointer on its way from one to the other.
fn marked(a: Layer, b: Layer) -> Layout {
    let (outlines, ghosts) = [on(Slot::A, a, LEFT), on(Slot::B, b, RIGHT)].into_iter().unzip();
    let v = PilotView { outlines, ghosts, pointer: Some(Pointer { at: Slot::B, from: Some((Slot::A, 0.5)) }), ..both() };
    built(1200.0, &v, Hit::None)
}

/// The words there, and whether the pointer is: it is made of strips.
fn there(prims: &[Prim]) -> (Vec<&str>, bool) {
    let strips = prims.iter().filter(|p| matches!(p, Prim::Quad(q) if q.rect.h == 1.0 && q.radius == 0.0)).count();
    (texts(prims).into_iter().filter(|t| t.contains("mark")).collect(), strips > 5)
}

#[test]
fn a_page_gets_what_is_on_it_and_the_window_the_rest() {
    let l = marked(Layer::Page(7), Layer::Panes);
    let [(7, page)] = &l.pilot_pages[..] else { panic!("one page: {:?}", l.pilot_pages) };
    // The pointer crosses from one to the other, so that both have it.
    assert_eq!(there(page), (vec!["“mark A”"], true));
    assert_eq!(there(&l.over), (vec!["“mark B”"], true));
    assert!(page.iter().all(|p| !matches!(p, Prim::Quad(q) if q.rect.x > 600.0 && q.rect.h > 5.0)));
}

#[test]
fn both_in_one_page_leave_nothing_in_the_window() {
    let l = marked(Layer::Page(7), Layer::Page(7));
    assert_eq!(l.pilot_pages.len(), 1);
    let (mut words, pointer) = there(&l.pilot_pages[0].1);
    words.sort_unstable();
    assert_eq!((words, pointer), (vec!["“mark A”", "“mark B”"], true));
    assert_eq!(there(&l.over), (vec![], false));
}

#[test]
fn two_pages_each_have_theirs() {
    let l = marked(Layer::Page(9), Layer::Page(7));
    assert_eq!(l.pilot_pages.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [7, 9]);
    assert_eq!(there(&l.pilot_pages[0].1), (vec!["“mark B”"], true));
    assert_eq!(there(&l.pilot_pages[1].1), (vec!["“mark A”"], true));
    // Between them it is over the window.
    assert_eq!(there(&l.over), (vec![], true));
}

#[test]
fn what_a_click_would_pick_in_a_page_is_drawn_over_it() {
    let over = Outline { slot: None, ..on(Slot::A, Layer::Page(3), LEFT).0 };
    let l = built(1200.0, &PilotView { over: Some(over), ..PilotView::default() }, Hit::None);
    // Its tint and the line around it.
    assert!(l.pilot_pages.len() == 1 && l.pilot_pages[0].1.len() == 2 && l.over.is_empty(), "{:?}", l.pilot_pages);
    assert!(built(1200.0, &PilotView::default(), Hit::None).pilot_pages.is_empty());
}

/// An element moves with each frame of its page: only the view over that is
/// drawn anew, with the same as if all of the window was.
#[test]
fn what_moves_in_a_page_has_only_that_drawn_anew() {
    let all = |a: Layer, b: Layer| {
        let (outlines, ghosts) = [on(Slot::A, a, LEFT), on(Slot::B, b, RIGHT)].into_iter().unzip();
        PilotView { outlines, ghosts, ..both() }
    };
    let lower = |v: &PilotView, slot: Slot| {
        let mut v = v.clone();
        v.outlines.iter_mut().filter(|o| o.slot == Some(slot)).for_each(|o| o.rows[0].y += 40.0);
        v.ghosts.iter_mut().filter(|g| g.slot == slot).for_each(|g| g.rows[0].y += 40.0);
        v
    };
    for other in [Layer::Panes, Layer::Page(9)] {
        let was = all(Layer::Page(7), other);
        let now = lower(&was, Slot::A);
        assert!(was.only_over(&now, 7) && !was.only_over(&now, 9), "{other:?}");
        let (l, page) = (built(1200.0, &now, Hit::None), over_page(&now, 7, 1.0, &mut FakeMeasure));
        assert_eq!(l.pilot_pages.iter().find(|(id, _)| *id == 7).map(|(_, prims)| prims), Some(&page));
        assert_eq!(built(1200.0, &was, Hit::None).over, l.over, "the window stays as it is");
        assert!(!was.only_over(&lower(&was, Slot::B), 7), "{other:?}: that is on another");
    }
    // It goes out of view, and what a click would pick is another.
    let was = all(Layer::Page(7), Layer::Panes);
    let mut now = was.clone();
    now.outlines.remove(0);
    now.ghosts.remove(0);
    now.over = Some(Outline { slot: None, ..on(Slot::A, Layer::Page(7), LEFT).0 });
    assert!(was.only_over(&now, 7));
    // It is gone, which its chip says.
    now.chips[0].as_mut().unwrap().gone = true;
    assert!(!was.only_over(&now, 7));
    // The pointer from it to one in a pane is over the window as well.
    let was = PilotView { pointer: Some(Pointer { at: Slot::B, from: Some((Slot::A, 0.5)) }), ..was };
    assert!(!was.only_over(&lower(&was, Slot::A), 7));
    let was = PilotView { pointer: Some(Pointer { at: Slot::A, from: None }), ..was };
    assert!(was.only_over(&lower(&was, Slot::A), 7));
}
