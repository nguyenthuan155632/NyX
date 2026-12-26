//! The request to repair findings on its way to an agent: from the panel, by
//! the draft, to the bytes in the agent's terminal. The agents are stand-ins:
//! `cat` under their names (see `delivery::tests`).

use super::super::delivery::{agent_in, tests::*};
use super::*;
use crate::gitpanel::findings::Ask;
use crate::gitpanel::findings::tests::World;
use crate::gitpanel::{Key, Mods, Outcome, Panel};
use crate::pilot::{Next, Refused};

const NONE: Mods = Mods { cmd: false, shift: false, alt: false, ctrl: false };

/// Two findings, both picked in the list.
fn picked(name: &str) -> (World, Panel) {
    let mut world = World::new(&format!("ask-{name}"));
    let (review, _) = world.start("Checkout");
    world.add(&review, "submit", (200, 201));
    world.add(&review, "price", (12, 12));
    let mut panel = world.panel(1440.0);
    for key in [" ", "j", " "] {
        panel.key(&Key::Char(key.into()), NONE);
    }
    (world, panel)
}

/// What the person asks for with ⇧F, as `App::ask_repair` gives it to Pilot.
fn ask(pilot: &mut Pilot, panel: &mut Panel) -> String {
    let Outcome::Review(Ask::Repair { what, text }) = panel.key(&Key::Char("F".into()), NONE) else { panic!("nothing is asked for") };
    assert!(pilot.ask_for(Request::new(&what, &text)));
    text
}

#[test]
fn the_agent_gets_the_findings_once_the_person_says_so_and_no_return() {
    let (_world, mut panel) = picked("goes");
    let mut desk = Desk::new("repair", 2);
    desk.start(0, "claude", "a", MARKED);
    desk.start(1, "codex", "b", MARKED);
    let mut pilot = desk.draft("Keep the API as it is.");
    let text = ask(&mut pilot, &mut panel);
    assert_eq!((desk.told(0, "a"), desk.told(1, "b")), (String::new(), String::new()), "asking sends nothing");
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Choose, "two agents run");
    pilot.choose(agent_in(desk.pane(1)).unwrap());
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    let shown = pilot.reviewed().unwrap().text().text().to_string();
    assert_eq!(shown, format!("Keep the API as it is.\n\n{}", text.trim_end()));
    for want in ["# Repair 2 findings", "`src/checkout.ts:200-201`", "submit();\nsubmit();", "`src/checkout.ts:12`", "> Two POST requests.", "Acceptance criteria:"] {
        assert!(shown.contains(want), "{want}: {shown}");
    }
    let was = desk.told(1, "b");
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Given);
    let got = desk.told(1, "b");
    assert_eq!(got.strip_prefix(was.as_str()).unwrap_or(&got).trim_start_matches("<end>"), format!("\u{1b}[200~{shown}\u{1b}[201~"), "as one pasted text, and the Return is the person's");
    assert!(!desk.told(0, "a").contains("Repair"));
}

/// The agent the person was shown is replaced by another before the text goes:
/// it goes to neither, and the draft with its request is kept.
#[test]
fn an_agent_that_was_replaced_gets_nothing_and_the_request_stays() {
    let (_world, mut panel) = picked("replaced");
    let mut desk = Desk::new("repair-replaced", 1);
    desk.start(0, "claude", "a", MARKED);
    let mut pilot = desk.draft("");
    ask(&mut pilot, &mut panel);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Review);
    desk.end(0);
    desk.start(0, "codex", "b", MARKED);
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Refused(Refused::Replaced));
    assert_eq!(desk.told(0, "b"), "");
    assert_eq!(pilot.request().map(Request::label), Some("2 findings"));
    // A changed draft asks which one anew, and does not take the other unasked.
    pilot.uncover();
    assert_eq!(desk.enter(&mut pilot, LATER), Next::Choose);
}
