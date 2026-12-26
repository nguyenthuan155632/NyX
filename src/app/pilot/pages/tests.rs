use super::super::delivery::tests::Desk;
use super::*;
use crate::browsing::Profile;
use crate::pagescript::pilot::Seen;
use crate::pilot::web::tests::{button, seen};

/// `App` needs a window, so this is what it asks at each frame, before it lays
/// anything out for a page (`App::web_bands`).
#[test]
fn a_frame_with_pilot_closed_has_no_page_looked_at() {
    let mut desk = Desk::project("closed-pages", 3);
    let wid = desk.pane(0).window;
    desk.browse(1, Profile::Person, None);
    desk.browse(2, Profile::Person, None);
    let sorted = |mut ids: Vec<u64>| {
        ids.sort_unstable();
        ids
    };
    let pages = sorted(vec![desk.ids[1], desk.ids[2]]);
    assert_eq!(sorted(under_pilot(&desk.panes, wid, true)), pages);
    // It closes: each that it was over is seen to once.
    desk.web(1).sees.area = None;
    assert_eq!(under_pilot(&desk.panes, wid, false), [desk.ids[2]]);
    desk.web(2).sees.area = None;
    assert!(under_pilot(&desk.panes, wid, false).is_empty());
    // Until it opens, whatever is drawn.
    assert_eq!(sorted(under_pilot(&desk.panes, wid, true)), pages);
}

/// What was pointed at in a page can be in another window by then than the draft.
#[test]
fn a_window_without_the_page_hears_that_something_is_gone_from_it() {
    let mut desk = Desk::project("other-window", 3);
    desk.browse(1, Profile::Person, None);
    desk.browse(2, Profile::Person, None);
    let (mut one, mut other, none) = (Pilot::new(), Pilot::new(), Pilot::new());
    desk.tap(&mut one, 1, button(1, "Sign in"));
    desk.tap(&mut other, 2, button(1, "Sign in"));
    let id = desk.ids[1];
    let told = |desk: &mut Desk, seen: Option<Seen>| {
        if let Some(seen) = seen {
            let document = desk.web(1).page.document();
            desk.web(1).sees.hear(document, seen);
        }
        outdated([("one", &one), ("other", &other), ("none", &none)].into_iter(), id, Some(desk.web(1).for_pilot(id)))
    };
    let doc = desk.web(1).sees.known().unwrap().doc;
    assert!(told(&mut desk, None).is_empty());
    assert!(told(&mut desk, Some(seen(&doc, 100, &[(1, &[[0.5, 0.5, 0.1, 0.1]])]))).is_empty(), "it only moved");
    assert_eq!(told(&mut desk, Some(seen(&doc, 101, &[]))), ["one"]);
    // The pane went on to another page, or has none any more.
    assert_eq!(told(&mut desk, Some(seen("next", 1, &[(1, &[[0.5, 0.5, 0.1, 0.1]])]))), ["one"]);
    assert_eq!(outdated([("one", &one), ("other", &other)].into_iter(), id, None), ["one"]);
}

#[test]
fn a_page_has_its_mouse_wherever_pilot_is_not_over_it() {
    // Right under it, and a click picks.
    assert!(is_under(true, false) && has_mouse(true, true));
    // The draft is with an agent.
    assert!(!has_mouse(true, false));
    // The page has the whole screen, or is behind another tab.
    for (visible, full) in [(true, true), (false, false), (false, true)] {
        assert!(!is_under(visible, full), "{visible} {full}");
    }
    assert!(!has_mouse(false, true) && !has_mouse(false, false));
}
