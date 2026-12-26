use super::super::delivery::tests::Desk;
use super::*;
use crate::browsing::Profile;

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
