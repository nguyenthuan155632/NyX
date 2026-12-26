//! The request to repair findings on its way to an agent: from the panel, by
//! the draft, to the bytes in the agent's terminal. The agents are stand-ins:
//! `cat` under their names (see `delivery::tests`).

use super::super::delivery::{agent_in, next_in, restore_in, tests::*};
use super::*;
use crate::gitpanel::findings::Ask;
use crate::gitpanel::findings::tests::World;
use crate::gitpanel::pointing::InWindow;
use crate::gitpanel::{Key, Mods, Outcome, Panel};
use crate::pilot::{Next, Part, Refused};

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
    let Outcome::Review(Ask::Repair { what, text, of }) = panel.key(&Key::Char("F".into()), NONE) else { panic!("nothing is asked for") };
    assert!(pilot.ask_for(Request::new(&what, &text).about(of)));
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
    assert_eq!(got.strip_prefix(was.as_str()).unwrap(), format!("\u{1b}[200~{shown}\u{1b}[201~"), "as one pasted text, and the Return is the person's");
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

/// One finding, in a repository of its own.
fn found(name: &str) -> (World, nyx_review::ReviewId) {
    let mut world = World::new(name);
    let (review, _) = world.start("Checkout");
    world.publish(&review, ("price", 1, "Two POST requests."), at(12));
    (world, review)
}

fn at(line: u32) -> serde_json::Value {
    serde_json::json!([{"kind": "file", "path": "src/checkout.ts", "start": line, "end": line}])
}

/// The findings change when the text of the request cannot be made again: what is
/// shown before it goes, and what `As made` brings back, is of them as they are.
#[test]
fn a_change_that_came_at_a_bad_time_is_in_what_goes() {
    let (mut world, review) = found("ask-late");
    let mut git = Watched::new(world.panel(1440.0));
    let mut pilot = Pilot::new();
    ask(&mut pilot, &mut git);
    let now = Instant::now();
    let agent = crate::pilot::Agent { pane: 1, job: crate::pilot::destination::Job::stand_in(crate::pilot::AgentKind::Claude, 1) };
    pilot.agents_are(vec![crate::pilot::Dest { agent, label: "Claude".into() }], now);
    let mut says = |git: &mut Watched, seq: u64, what: &str| {
        let found = world.publish(&review, ("price", seq, what), at(12));
        git.show_reviews(&world.service.reviews(), Some(&found));
        git.run_jobs();
    };
    fn on<'a>(panes: &'a HashMap<u64, Pane>, git: &'a Watched) -> Surfaces<'a> {
        Surfaces { panes, rects: &[], metrics: M, git: Some(InWindow { panel: git, size: (1440.0, 900.0), scale: 1.0 }) }
    }
    let panes = HashMap::new();
    let has = |pilot: &Pilot, new: &str, old: &str| {
        let text = pilot.payload().text().to_string();
        text.contains(new) && !text.contains(old)
    };
    // A word is being composed, and nothing changes under it.
    pilot.ime(&winit::event::Ime::Preedit("n".into(), None));
    says(&mut git, 2, "Three of them.");
    assert!(!bring_up(&mut pilot, &git) && has(&pilot, "Two POST", "Three of them"));
    // Return counts that as written, as `App::pilot_next` does, and then shows all.
    assert!(pilot.settle());
    assert_eq!(next_in(&mut pilot, on(&panes, &git), now, true, || ()), Next::Review);
    assert!(has(&pilot, "> Three of them.", "Two POST"));
    assert!(pilot.reviewed().unwrap().text().text().contains("> Three of them."));
    // The person has a text of their own when it changes again.
    pilot.change(Part::Request);
    pilot.insert_text("Only this: ");
    says(&mut git, 3, "Four of them.");
    assert!(!bring_up(&mut pilot, &git) && has(&pilot, "Only this: ", "Four of them"));
    restore_in(&mut pilot, on(&panes, &git));
    assert!(has(&pilot, "> Four of them.", "Three of them") && has(&pilot, "Four", "Only this"));
    assert!(pilot.changing().unwrap().1.text.contains("> Four of them.") && !pilot.request().unwrap().changed());
}

/// The findings change while the draft is made: its request is made again, until
/// the person changed it.
#[test]
fn a_request_says_how_its_findings_are_now() {
    const STALE: &str = "Stale: these lines have changed or moved since";
    let (mut world, review) = found("ask-again");
    let file = world.work.join("src/checkout.ts");
    let was = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, was.replace("price();", "total();")).unwrap();
    let mut git = Watched::new(world.panel(1440.0));
    let mut pilot = Some(Pilot::new());
    let text = |pilot: &Option<Pilot>| pilot.as_ref().unwrap().payload().text().to_string();
    let reads = |git: &mut Watched, pilot: &mut Option<Pilot>, file_has: &str| {
        std::fs::write(&file, file_has).unwrap();
        git.refresh();
        // Not before it is known how they are.
        assert!(!make_again(pilot, git));
        git.run_jobs();
        make_again(pilot, git)
    };
    ask(pilot.as_mut().unwrap(), &mut git);
    assert!(text(&pilot).contains(STALE));
    assert!(!make_again(&mut pilot, &git), "it is the same");
    // What is shown for Return is not what goes any more, and a field that is
    // open on it has it too.
    let now = Instant::now();
    let agent = crate::pilot::Agent { pane: 1, job: crate::pilot::destination::Job::stand_in(crate::pilot::AgentKind::Claude, 1) };
    let shows = |pilot: &mut Option<Pilot>| {
        let pilot = pilot.as_mut().unwrap();
        pilot.agents_are(vec![crate::pilot::Dest { agent, label: "Claude".into() }], now);
        pilot.next(now, true, |_, _| Err::<(), _>(Refused::Closed))
    };
    assert_eq!(shows(&mut pilot), Next::Review);
    assert!(reads(&mut git, &mut pilot, &was));
    assert!(!text(&pilot).contains(STALE) && pilot.as_ref().unwrap().reviewed().is_none());
    pilot.as_mut().unwrap().change(Part::Request);
    assert!(reads(&mut git, &mut pilot, &was.replace("price();", "total();")));
    assert!(pilot.as_ref().unwrap().changing().unwrap().1.text.contains(STALE));
    // What is said of it, in the panel or by who found it.
    let found = world.publish(&review, ("price", 2, "Three of them."), at(12));
    git.show_reviews(&world.service.reviews(), Some(&found));
    git.run_jobs();
    assert!(make_again(&mut pilot, &git) && text(&pilot).contains("> Three of them.") && !text(&pilot).contains("Two POST"));
    // The person's own text stays, whatever becomes of the finding; made again
    // it is as that is now.
    pilot.as_mut().unwrap().insert_text("Only this: ");
    assert!(!reads(&mut git, &mut pilot, &was));
    assert!(text(&pilot).contains("Only this: ") && text(&pilot).contains(STALE));
    pilot.as_mut().unwrap().restore();
    assert!(make_again(&mut pilot, &git) && !text(&pilot).contains(STALE));
    // One that is gone, or that a hidden panel does not follow, stays as it was.
    let last = text(&pilot);
    git.toggle();
    std::fs::write(&file, "nothing\n").unwrap();
    git.refresh();
    git.run_jobs();
    assert!(!make_again(&mut pilot, &git));
    git.toggle();
    let gone = world.service.dismiss(&review).unwrap();
    git.show_reviews(&world.service.reviews(), Some(&gone));
    git.run_jobs();
    assert!(!make_again(&mut pilot, &git));
    assert_eq!(text(&pilot), last);
}
