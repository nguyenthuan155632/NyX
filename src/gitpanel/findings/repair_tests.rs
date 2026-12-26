//! Asking for a repair from the panel: what is asked for, from each place that
//! has a way to, and that nothing else comes of it.

use std::time::Instant;

use super::super::click_tests::layout_with;
use super::super::{Outcome, Panel};
use super::tests::*;
use super::*;
use crate::ui::Hit;
use crate::ui::git::popover::PopRow;

/// What the panel has the app put in a draft.
fn asked(out: Outcome) -> (String, String) {
    match out {
        Outcome::Review(Ask::Repair { what, text, .. }) => (what, text),
        other => panic!("{other:?}"),
    }
}

fn copied(out: Outcome) -> String {
    if let Outcome::Copy(text) = out { text } else { panic!("{out:?}") }
}

fn world(name: &str) -> (World, Panel) {
    let mut w = World::new(&format!("repair-{name}"));
    let (review, _) = w.start("Checkout");
    w.add(&review, "price", (12, 12));
    w.add(&review, "submit", (200, 201));
    let p = w.panel(1440.0);
    (w, p)
}

/// The draft has the text that is copied, with the lines and the evidence: from
/// the key, the menu and the buttons, for one finding and for those picked.
#[test]
fn a_fix_is_asked_for_in_the_words_that_are_copied() {
    let (w, mut p) = world("words");
    let one = asked(p.key(&ch("F"), NONE));
    assert_eq!(one, ("Finding price".to_string(), copied(p.key(&ch("c"), NONE))));
    for want in ["# Repair 1 finding\n", "`src/checkout.ts:12`", "\nprice();\n", "> Two POST requests.", "Acceptance criteria:"] {
        assert!(one.1.contains(want), "{want}: {}", one.1);
    }
    p.key(&ch("s"), NONE);
    let rows = p.view(1.0).screen.popover.unwrap().rows;
    let entry = rows.into_iter().find_map(|r| if let PopRow::Item { label, hit, .. } = r && label.starts_with("Ask an agent") { Some(hit) } else { None });
    assert_eq!(asked(p.press(entry.expect("an entry of the menu"), Instant::now())), one);
    assert!(p.view(1.0).screen.popover.is_none());
    // Those picked, by the button of the bar.
    for key in [" ", "j", " "] {
        p.key(&ch(key), NONE);
    }
    let both = asked(p.click_action(ACT_REPAIR));
    assert_eq!((both.0.as_str(), both.1.matches("\n## ").count()), ("2 findings", 2));
    assert_eq!(both.1, copied(p.key(&ch("c"), NONE)));
    p.key(&Key::Escape, NONE);
    // On a page it is the one that shows.
    p.key(&Key::Enter, NONE);
    p.run_jobs();
    let page = asked(p.click_action(ACT_REPAIR));
    assert_eq!((page.0.as_str(), page.1.matches("\n## ").count()), ("Finding submit", 1));
    assert_eq!(asked(p.key(&ch("F"), NONE)), page);
    // Asking says nothing of a finding: no status, and no check.
    assert!(w.service.reviews()[0].items.iter().all(|i| i.status() == nyx_review::Status::Open && i.verification.is_none()));
}

/// The button is there to be clicked at both widths of the panel, on a page
/// and for the rows picked, beside those that were there.
#[test]
fn the_button_has_room_at_both_widths() {
    let (w, _) = world("room");
    for window in [1440.0, 1100.0] {
        let mut p = w.panel(window);
        let has = |p: &Panel, action| layout_with(p, Hit::None).hits.iter().any(|(_, h)| *h == Hit::GitAction(action));
        assert!(!has(&p, ACT_REPAIR));
        p.key(&ch(" "), NONE);
        assert!([ACT_REPAIR, ACT_COPY, ACT_STATUS].iter().all(|a| has(&p, *a)), "{window}");
        p.key(&Key::Escape, NONE);
        p.key(&Key::Enter, NONE);
        p.run_jobs();
        assert!([ACT_REPAIR, ACT_EDIT, ACT_SPLIT, ACT_BACK].iter().all(|a| has(&p, *a)), "{window}");
    }
}
