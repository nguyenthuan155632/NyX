//! What is left of a run when it is over, and what the person does to it before:
//! the page they took over stays theirs, and all else goes at once. With real
//! panes and pages, as in `teardown_tests`.

use super::swarm_tests::adds;
use super::swarm_turn_tests::Suite;
use super::*;
use crate::swarm::{Outcome, Pauser, Plan, RunId, SessionId, Setup, Storage};
use browsing::{Command, Driver, Engine, Page};

/// A run with these tasks, which all have a page: their sessions, pages and first
/// tickets.
fn roomy(names: &[&str]) -> (Suite, Vec<SessionId>, Vec<u64>, Vec<u64>) {
    roomy_with(names, Storage::default())
}

fn roomy_with(names: &[&str], storage: Storage) -> (Suite, Vec<SessionId>, Vec<u64>, Vec<u64>) {
    let mut suite = Suite::new();
    suite.storage = storage;
    closes(&mut suite, "it is not needed");
    suite.run = starts(&mut suite, 8);
    let sessions: Vec<SessionId> = names.iter().map(|name| suite.adds(name, &[])).collect();
    let tickets = sessions.iter().map(|&session| suite.opens(session, 5000)).collect();
    let pages = sessions.iter().map(|&session| suite.held.swarm.page(session).unwrap()).collect();
    (suite, sessions, pages, tickets)
}

fn takes(suite: &mut Suite, page: u64) {
    let now = suite.held.now;
    let effects = suite.held.web(page).page.take_over(now);
    suite.held.answers(effects);
}

fn row(suite: &Suite, n: usize) -> serde_json::Value {
    let told: serde_json::Value = serde_json::from_str(&suite.held.swarm.results(suite.run, suite.held.now).print(true)).unwrap();
    told[n].clone()
}

/// All that is held for the runs is gone.
fn nothing_is_left(suite: &mut Suite, what: &str) {
    suite.held.run_shares.forget_closed(&suite.held.swarm);
    assert_eq!((suite.held.swarm.due(), suite.held.line.due()), (None, None), "{what}: nothing is due");
    assert!(!suite.held.run_shares.has_logins(suite.run), "{what}: no login is shared");
    assert!(suite.held.swarm.going(suite.run).is_empty(), "{what}");
    assert_eq!(suite.held.swarm.running(), 0, "{what}: no slot is held");
}

type Ends = fn(&mut Suite, SessionId);

fn closes(suite: &mut Suite, why: &str) {
    let (run, now) = (suite.run, suite.held.now);
    let _ = suite.held.teardown().close_run(run, why, now);
}

/// Each way an attempt or its run ends, as `App` has it done.
const WAYS: [(&str, Ends, &str); 5] = [
    ("the run is stopped", |suite, _| closes(suite, "the person stopped the run"), "cancelled"),
    ("its terminal ends", |suite, _| closes(suite, "the program that started its run ended"), "cancelled"),
    ("it is cancelled", |suite, a| suite.ends(a, Outcome::Cancelled), "cancelled"),
    ("it says it is done", |suite, a| suite.ends(a, Outcome::Passed), "passed"),
    ("its time is over", |suite, _| suite.held.now += Duration::from_secs(600), "timed-out"),
];

#[test]
fn a_page_the_person_took_over_stays_theirs_however_its_attempt_ends() {
    for ((what, ends, outcome), storage) in WAYS.into_iter().flat_map(|way| [(way, Storage::Isolated), (way, Storage::Profile)]) {
        // With the profile there is no place to let go of.
        let apart = usize::from(storage == Storage::Isolated);
        assert_eq!(webview::Apart::there(), 0, "{what}");
        let (mut suite, sessions, pages, tickets) = roomy_with(&["login", "search"], storage);
        assert_eq!(webview::Apart::there(), 2 * apart);
        takes(&mut suite, pages[0]);
        assert!(suite.said(tickets[0]).starts_with("paused  the person took over"), "{what}");
        let asks = suite.held.command(pages[0], Command::Read(vec![]));
        let before = suite.said(asks);

        ends(&mut suite, sessions[0]);
        let _ = suite.turn(0);
        closes(&mut suite, "the person stopped the run");
        let _ = suite.turn(0);
        // It is no page of the run, and the person's to go on with.
        assert!(suite.held.panes.contains_key(&pages[0]) && !suite.held.panes.contains_key(&pages[1]), "{what}");
        let web = suite.held.web(pages[0]);
        assert!(web.session.is_none() && web.apart.is_some() == (apart == 1) && !web.kept(), "{what}: with the logins it had, kept nowhere");
        assert_eq!((web.owner, web.page.view().driver), (None, &Driver::Person), "{what}");
        assert_eq!(suite.held.swarm.page(sessions[0]), None, "{what}");
        assert_eq!(row(&suite, 0)["outcome"], outcome, "{what}");
        // What it was asked is answered once, and what comes late changes nothing.
        assert!(!before.starts_with("pending") || suite.said(asks).starts_with("cancelled  "), "{what}: {before}, {}", suite.said(asks));
        assert!(suite.said(tickets[0]).starts_with("paused  "), "{what}");
        assert!(suite.said(tickets[1]).starts_with("cancelled  "), "{what}");
        nothing_is_left(&mut suite, what);
        // Its place for logins is there as long as it is, and no longer.
        assert_eq!(webview::Apart::there(), apart, "{what}");
        let _ = suite.held.close(&[pages[0]]);
        assert_eq!(webview::Apart::there(), 0, "{what}");
        assert_eq!(row(&suite, 0)["outcome"], outcome, "{what}: closing it changes no result");
    }
}

/// The page of nobody's run is not one that an agent comes to by itself.
#[test]
fn a_page_that_was_of_a_run_is_no_agents_after_it() {
    let (mut suite, _, pages, _) = roomy(&["login"]);
    takes(&mut suite, pages[0]);
    closes(&mut suite, "its run was closed");
    let _ = suite.turn(0);
    let terminal = suite.held.terminal();
    assert_eq!(own_page(&suite.held.panes, terminal), None);
    assert_eq!(page_to_adopt(&suite.held.panes, &[terminal, pages[0]], Engine::WebKit), None);
    assert!(!suite.held.web(pages[0]).taken_over(), "there is nobody to hand it back to");
    let now = suite.held.now;
    assert!(suite.held.web(pages[0]).page.hand_back(now).is_empty());
}

#[test]
fn a_page_handed_back_goes_with_its_run() {
    let (mut suite, _, pages, _) = roomy(&["login"]);
    takes(&mut suite, pages[0]);
    let now = suite.held.now;
    let effects = suite.held.web(pages[0]).page.hand_back(now);
    suite.held.answers(effects);
    closes(&mut suite, "its run was closed");
    let _ = suite.turn(0);
    assert!(!suite.held.panes.contains_key(&pages[0]));
    nothing_is_left(&mut suite, "handed back");
}

/// `Keep page` in the list.
#[test]
fn the_page_of_a_failure_goes_with_the_run_unless_the_person_keeps_it() {
    let (mut suite, sessions, pages, _) = roomy(&["login", "search"]);
    for &session in &sessions {
        suite.ends(session, Outcome::Failed);
    }
    let _ = suite.turn(0);
    assert!(pages.iter().all(|page| suite.held.panes.contains_key(page)), "both stay to be looked at");
    assert_eq!(suite.held.teardown().gives_page_away(sessions[0]), Some(pages[0]));
    assert_eq!(suite.held.teardown().gives_page_away(sessions[0]), None, "once");
    closes(&mut suite, "the person stopped the run");
    let _ = suite.turn(0);
    assert_eq!(pages.iter().map(|page| suite.held.panes.contains_key(page)).collect::<Vec<_>>(), [true, false]);
    nothing_is_left(&mut suite, "kept");
}

/// The login that a run shares outlives it only in the page the person has.
#[test]
fn a_shared_login_goes_with_the_last_page_that_has_it() {
    let (mut suite, ..) = roomy(&[]);
    let run = suite.run;
    let setup = || Setup { storage: Storage::SharedAuth, ..Setup::default() };
    let pages = ["login", "pay"].map(|name| adds(&mut suite.held, run, name, setup()));
    assert_eq!(webview::Apart::there(), 1);
    takes(&mut suite, pages[1]);
    closes(&mut suite, "the person stopped the run");
    let _ = suite.turn(0);
    nothing_is_left(&mut suite, "shared");
    assert_eq!(webview::Apart::there(), 1);
    let _ = suite.held.close(&[pages[1]]);
    assert_eq!(webview::Apart::there(), 0);
}

#[test]
fn stopping_a_task_says_whether_what_it_did_had_reached_the_page() {
    let (mut suite, sessions, pages, _) = roomy(&["login", "search"]);
    let now = suite.held.now;
    // One has loaded, and is told to press a button; the other still loads.
    let state = browsing::State { url: "https://docs.nyx.test/".into(), title: "Docs".into(), ..Default::default() };
    let page: &mut Page = &mut suite.held.web(pages[0]).page;
    let mut effects = page.changed(state, now);
    effects.extend(page.committed(now));
    effects.extend(page.finished(now));
    suite.held.answers(effects);
    for &session in &sessions {
        suite.ends(session, Outcome::Cancelled);
    }
    let overview = suite.held.swarm.overview(&[], |_| None, suite.held.now);
    for worker in &overview[0].workers {
        assert!(worker.doing.contains("cut off at open docs.nyx.test, which had"), "{}", worker.doing);
    }
}

/// A question to the person holds up the page that asks it, and no other task,
/// slot or timer.
#[test]
fn a_worker_that_waits_for_the_person_holds_nobody_up() {
    let mut suite = Suite::new();
    let terminal = suite.held.terminal();
    suite.run = suite.held.swarm.start(terminal, "shop", Plan { jobs: 2, ..Plan::default() }, suite.held.now).unwrap().0;
    let [asks, runs, waits, last] = ["asks", "runs", "waits", "last"].map(|name| suite.adds(name, &[]));
    let tickets = [asks, runs, waits, last].map(|session| suite.opens(session, 50_000));
    let page = suite.held.swarm.page(asks).unwrap();
    let now = suite.held.now;
    suite.held.web(page).page.permission(9, "docs.nyx.test".into(), webview::browser::Permission::Camera, now);
    assert!(suite.held.web(page).asks());
    // The others come and go through the one slot that is left.
    for (ends, next) in [(runs, vec![waits]), (waits, vec![last]), (last, vec![])] {
        let page = suite.held.swarm.page(ends).unwrap();
        assert_eq!(suite.held.tickets.waiting(page), 1);
        suite.ends(ends, Outcome::Passed);
        assert_eq!(suite.turn(5), next);
    }
    assert!(suite.held.web(page).asks() && suite.held.swarm.live(asks).is_ok(), "it still asks");
    assert!(suite.said(tickets[0]).starts_with("pending"), "{}", suite.said(tickets[0]));
}

fn starts(suite: &mut Suite, jobs: usize) -> RunId {
    let terminal = suite.held.terminal();
    suite.held.swarm.start(terminal, "more", Plan { jobs, ..Plan::default() }, suite.held.now).unwrap().0
}

#[test]
fn eight_pages_run_in_all_runs_together_and_the_next_waits_its_turn() {
    let mut suite = Suite::new();
    let runs = [starts(&mut suite, 6), starts(&mut suite, 6)];
    let mut opened = Vec::new();
    for run in runs {
        suite.run = run;
        for n in 0..6 {
            let session = suite.adds(&format!("task-{n}"), &[]);
            opened.push((session, suite.opens(session, 5000)));
        }
    }
    assert!(suite.turn(0).is_empty());
    assert_eq!(suite.held.swarm.running(), 8);
    let paged = |suite: &Suite| suite.held.panes.values().filter(|p| p.web.is_some()).count();
    assert_eq!(paged(&suite), 8);
    let (waits, ticket) = opened[8];
    assert_eq!(suite.said(ticket), format!("queued {ticket}"));
    let why = suite.held.swarm.waits_for(waits).unwrap();
    assert!(why.contains("8 of 8 at a time are running in all runs of this NyX"), "{why}");
    // Whichever run gives one back.
    suite.ends(opened[0].0, Outcome::Passed);
    assert_eq!(suite.turn(0), [waits]);
    assert_eq!((suite.held.swarm.running(), paged(&suite)), (8, 8));
    // A page that the person keeps of a run that is over takes no slot.
    let page = suite.held.swarm.page(opened[1].0).unwrap();
    takes(&mut suite, page);
    suite.ends(opened[1].0, Outcome::Cancelled);
    assert_eq!(suite.turn(0), [opened[9].0]);
    assert_eq!((suite.held.swarm.running(), paged(&suite)), (8, 9));
}

#[test]
fn a_paused_queue_opens_no_page_until_it_goes_on() {
    let mut suite = Suite::new();
    let [a, b] = ["a", "b"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let waits = suite.opens(b, 5000);
    let run = suite.run;
    assert_eq!(suite.held.swarm.pause(run, Pauser::Person, true), Ok(true));
    suite.ends(a, Outcome::Passed);
    assert!(suite.turn(0).is_empty() && suite.turn(60).is_empty());
    assert_eq!((suite.said(waits), suite.held.swarm.page(b)), (format!("queued {waits}"), None));
    assert_eq!(suite.held.swarm.pause(run, Pauser::Person, false), Ok(true));
    assert_eq!(suite.turn(0), [b]);
    // Stopped while it is paused, all that waits is answered.
    let c = suite.adds("c", &[]);
    let waits = suite.opens(c, 5000);
    let _ = suite.held.swarm.pause(run, Pauser::Planner, true);
    closes(&mut suite, "the person stopped the run");
    assert!(suite.turn(0).is_empty());
    assert_eq!(suite.said(waits), "cancelled  before it was sent to the page: the task had no page yet");
    nothing_is_left(&mut suite, "paused");
}
